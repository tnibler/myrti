use camino::{Utf8Path as Path, Utf8PathBuf as PathBuf};
use chrono::{DateTime, Local, Utc};
use eyre::{Context, Result, eyre};

use myrti_data::db::{DbPool, InteractExt, PooledDbConn};
use myrti_data::model::*;
use myrti_data::repository::duplicate_asset::NewDuplicateFile;
use myrti_data::{interact, repository};

use crate::processing::media_metadata::{ExiftoolResult, exiftool};
use crate::processing::video::ffprobe_get_streams;
use crate::{
    config,
    processing::{self},
};

use super::media_metadata::{TimestampGuess, figure_out_utc_timestamp, read_media_metadata};

pub async fn try_index_file(
    path: &Path,
    asset_root: &AssetRootDir,
    canon_root_path: &Path,
    pool: &DbPool,
    bin_paths: &config::BinPaths,
) -> Result<Option<AssetId>> {
    let path_in_asset_root = path.strip_prefix(canon_root_path).wrap_err_with(|| {
        format!(
            "file to index {} is not in provided asset root {}",
            path, canon_root_path
        )
    })?;
    let path_in_asset_root2 = path_in_asset_root.to_owned();
    let asset_root_id = asset_root.id;
    let rerun_exiftool = false;
    if rerun_exiftool {
        let conn = pool.get().await?;
        let existing_result = conn
            .interact_sync(move |conn| {
                repository::asset::get_asset_or_duplicate_with_path(
                    conn,
                    asset_root_id,
                    &path_in_asset_root2,
                )
            })
            .await??;
        drop(conn);
        if let Some(existing) = existing_result {
            let file = match existing {
                repository::asset::ExistingFileResult::FileExists(asset_file) => asset_file,
                repository::asset::ExistingFileResult::DuplicateExists {
                    duplicate_id: _,
                    original_file,
                } => original_file,
            };
            tracing::trace!(file_id=%file.id, path=%file.file_path(), "rerun exiftool");
            let result = read_media_metadata(path, bin_paths.exiftool_path()).await?;
            let conn = pool.get().await?;
            conn.interact_sync(move |conn| {
                repository::asset::set_exiftool_output(
                    conn,
                    file.id,
                    &result.json_group_family_0,
                    &result.json_group_family_1,
                )
            })
            .await??;
            return Ok(None);
        }
    } else {
        let conn = pool.get().await?;
        let existing = conn
            .interact_sync(move |conn| {
                repository::asset::asset_or_duplicate_with_path_exists(
                    conn,
                    asset_root_id,
                    &path_in_asset_root2,
                )
            })
            .await??;
        if existing {
            return Ok(None);
        }
    }
    index_file(path, path_in_asset_root, asset_root, pool, bin_paths).await
}

/// Returns Some(AssetId) if a new, non duplicate asset was indexed and added to the database
#[tracing::instrument(skip_all, fields(path), err, level = "trace")]
async fn index_file(
    path: &Path,
    path_in_asset_root: &Path,
    asset_root: &AssetRootDir,
    pool: &DbPool,
    bin_paths: &config::BinPaths,
) -> Result<Option<AssetId>> {
    let fs_metadata = tokio::fs::metadata(path)
        .await
        .wrap_err("error reading file metadata")?;
    if fs_metadata.len() == 0 {
        return Ok(None);
    }
    let exiftool_path = bin_paths.exiftool_path();
    let ffprobe_path = bin_paths.ffprobe_path();
    let ExiftoolResult {
        json_group_family_0,
        json_group_family_1,
        parsed: metadata,
    } = read_media_metadata(path, exiftool_path)
        .await
        .wrap_err("could not read file metadata")?;
    let file_type = match &metadata.file.file_type {
        Some(ft) => ft.to_ascii_lowercase(),
        None => {
            tracing::trace!(%path, "Ignoring file: No file type in exiftool output");
            return Ok(None);
        }
    };
    // mime type is a very rough guess that is often wrong. If vips can't open it, we say it's not an
    // image, same with ffprobe and video
    let (create_asset_spe, size): (CreateAssetSpe, Size) = match metadata.file.mime_type.as_ref() {
        Some(mime) if mime.starts_with("video") => {
            let (ffprobe_output, streams) = match ffprobe_get_streams(path, ffprobe_path).await {
                Ok(r) => r,
                Err(err) => {
                    tracing::debug!(%path, %err, "Could not get stream info with ffprobe, ignoring file");
                    return Ok(None);
                }
            };

            let (is_original_streamable, max_iframe_interval) = if file_type == "mp4" {
                let max_iframe_interval = processing::video::ffprobe_get_max_iframe_interval(
                    path,
                    bin_paths.ffprobe_path(),
                )
                .await?;
                if let Some(interval_seconds) = max_iframe_interval {
                    (
                        interval_seconds < 20.0,
                        Some((interval_seconds * 1000.0).round() as i32),
                    )
                } else {
                    (false, None)
                }
            } else {
                (false, None)
            };
            let video = streams.video;
            let create_video = CreateAssetVideo {
                video_codec_name: video.codec_name.to_ascii_lowercase(),
                video_bitrate: video.bitrate,
                video_duration_ms: video.duration_ms,
                audio_codec_name: streams
                    .audio
                    .map(|audio| audio.codec_name.to_ascii_lowercase()),
                ffprobe_output: ffprobe_output.into(),
                max_iframe_interval,
                frame_rate: video.avg_frame_rate,
            };

            let swap = match video.rotation {
                Some(n) if n % 180 == 0 => false,
                Some(n) if n % 90 == 0 => true,
                _ => false,
            };
            let size = if swap {
                Size {
                    height: video.width,
                    width: video.height,
                }
            } else {
                Size {
                    width: video.width,
                    height: video.height,
                }
            };
            (CreateAssetSpe::Video(create_video), size)
        }
        // TODO: Should probably use libmagic or something faster and more accurate at some point
        Some(mime) if mime.starts_with("image") && !mime.eq_ignore_ascii_case("image/vnd.fpx") => {
            let p = path.to_owned();
            let size = if cfg!(any(test, feature = "__private-test")) {
                if let Some(exiftool::Composite {
                    width: Some(width),
                    height: Some(height),
                    ..
                }) = metadata.composite.as_ref()
                {
                    Size {
                        width: *width,
                        height: *height,
                    }
                } else if let exiftool::File {
                    width: Some(width),
                    height: Some(height),
                    ..
                } = &metadata.file
                {
                    Size {
                        width: *width,
                        height: *height,
                    }
                } else if let Some(exiftool::Exif {
                    width: Some(width),
                    height: Some(height),
                    ..
                }) = metadata.exif.as_ref()
                {
                    Size {
                        width: *width,
                        height: *height,
                    }
                } else {
                    tracing::error!("no image dimensions found in exiftool output");
                    panic!("no image dimensions found in exiftool output")
                }
            } else {
                // Size information from EXIF can be different from the actual image size, so read
                // that by actually decoding the image.
                let vips_result = tokio::task::spawn_blocking(move || {
                    processing::image::get_image_size(&p).wrap_err("could not read image size")
                })
                .await?;
                match vips_result {
                    Ok(s) => Size {
                        width: s.width,
                        height: s.height,
                    },
                    Err(_) => {
                        tracing::info!(%path, "Could not read image size, ignoring file");
                        return Ok(None);
                    }
                }
            };
            let format = metadata
                .file
                .file_type
                .as_ref()
                .ok_or(eyre!("no file type in exiftool output"))?
                .to_ascii_lowercase();
            let create_image = CreateAssetImage {
                image_format_name: format,
            };
            (CreateAssetSpe::Image(create_image), size)
        }
        None | Some(_) => {
            tracing::trace!(%path, "Ignoring file with no or unknown MIME type");
            return Ok(None);
        }
    };
    let file = tokio::fs::File::open(&path)
        .await
        .wrap_err("could not open asset file")?;
    let hash = if cfg!(feature = "__private-test") && std::env::var("MYRTI_TEST_REAL_DATA").is_err()
    {
        use tokio::io::AsyncReadExt;
        tokio::io::BufReader::new(file)
            .read_u64()
            .await
            .expect("error reading 8 bytes of hash from file")
    } else {
        processing::hash::hash_file(std::io::BufReader::new(file.try_into_std().unwrap())).await?
    };

    let mut conn = pool.get().await?;
    match was_file_moved(&mut conn, asset_root, path_in_asset_root, hash).await? {
        DupeCheckResult::InsertedNewDupe(_) => return Ok(None),
        DupeCheckResult::UpdatedExistingFile(_) => return Ok(None),
        DupeCheckResult::NoDuplicates => {}
    }

    let timestamp_guess = figure_out_utc_timestamp(&metadata);
    let (timestamp, timestamp_info): (DateTime<Utc>, TimestampInfo) = match timestamp_guess {
        TimestampGuess::None => (Utc::now(), TimestampInfo::NoTimestamp),
        TimestampGuess::Utc(utc) => (utc, TimestampInfo::UtcCertain),
        TimestampGuess::WithTimezone(dt) => (
            dt.with_timezone(&Utc),
            TimestampInfo::TzCertain(*dt.offset()),
        ),
        TimestampGuess::Local(dt) => (
            dt.and_local_timezone(chrono::offset::Local)
                .unwrap()
                .fixed_offset()
                .to_utc(),
            TimestampInfo::TzGuessedLocal(*Local::now().offset()),
        ),
    };
    let coordinates =
        metadata
            .composite
            .and_then(|comp| match (comp.gps_latitude, comp.gps_longitude) {
                (Some(lat), Some(lon)) => Some(GpsCoordsFixed {
                    lat: (lat * 1e9) as i64,
                    lon: (lon * 1e9) as i64,
                }),
                _ => None,
            });
    let gps_source = if let Some(GpsCoordsFixed { lat: 0, lon: 0 }) = coordinates {
        GpsSource::ExifLooksInvalid
    } else {
        GpsSource::Exif
    };
    let create_asset_base = CreateAssetBase {
        root_dir_id: asset_root.id,
        file_type: file_type.clone(),
        file_path: path_in_asset_root.to_owned(),
        taken_date: timestamp,
        timestamp_info,
        size,
        is_hidden: false,
        rotation_correction: Default::default(),
        exiftool_output_g0: json_group_family_0,
        exiftool_output_g1: json_group_family_1,
        hash: Some(hash),
        gps_coordinates: coordinates,
        gps_source,
    };
    let create_asset = CreateAsset {
        base: create_asset_base,
        spe: create_asset_spe,
    };
    let id = interact!(conn, move |conn| {
        repository::asset::create_asset(conn, create_asset)
    })
    .await??;
    Ok(Some(id))
}

#[derive(Debug, Clone)]
#[allow(unused)]
enum DupeCheckResult {
    InsertedNewDupe(DuplicateFileId),
    UpdatedExistingFile(FileId),
    NoDuplicates,
}

async fn was_file_moved(
    conn: &mut PooledDbConn,
    asset_root: &AssetRootDir,
    path_in_root: &Path,
    hash: u64,
) -> Result<DupeCheckResult> {
    let (file_id, dupe_ids) =
        match interact!(conn, move |conn| repository::asset::get_files_with_hash(
            conn, hash
        ))
        .await??
        {
            Some((file_id, dupe_ids)) => (file_id, dupe_ids),
            None => return Ok(DupeCheckResult::NoDuplicates),
        };
    let main_path: PathBuf = interact!(
        conn,
        move |conn| repository::asset::get_asset_path_on_disk(conn, file_id)
    )
    .await??
    .path_on_disk();

    let main_file_exists = tokio::fs::try_exists(&main_path).await?;
    for dupe_id in dupe_ids {
        let dupe_path = interact!(conn, move |conn| {
            repository::duplicate_asset::get_duplicate_path_on_disk(conn, dupe_id)
        })
        .await??;
        if !tokio::fs::try_exists(&dupe_path).await? {
            tracing::info!(
                ?dupe_id,
                ?dupe_path,
                "Duplicate file no longer exists on disk, deleting it."
            );
            interact!(conn, move |conn| {
                repository::duplicate_asset::delete_duplicate_file(conn, dupe_id)
            })
            .await??;
        }
    }
    let abs_path = asset_root.path.join(path_in_root);
    let path_in_root = path_in_root.to_owned();
    let root_dir_id = asset_root.id;
    if !main_file_exists {
        tracing::info!(?file_id, old_path = ?main_path, new_path = ?path_in_root, "Asset file moved");
        interact!(conn, move |conn| repository::asset::update_file_path(
            conn,
            file_id,
            root_dir_id,
            &path_in_root
        ))
        .await??;
        Ok(DupeCheckResult::UpdatedExistingFile(file_id))
    } else {
        tracing::info!(?main_path, duplicate = ?abs_path, "New duplicate");
        let new_dupe_id = interact!(conn, move |conn| {
            repository::duplicate_asset::insert_duplicate_file(
                conn,
                NewDuplicateFile {
                    existing_file_id: file_id,
                    asset_root_dir_id: root_dir_id,
                    path_in_asset_root: &path_in_root,
                },
            )
        })
        .await??;
        Ok(DupeCheckResult::InsertedNewDupe(new_dupe_id))
    }
}
