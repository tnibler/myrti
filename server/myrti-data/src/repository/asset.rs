use std::borrow::Cow;

use camino::Utf8Path as Path;
use chrono::Utc;
use diesel::connection::SimpleConnection;
use diesel::dsl::{delete, json, json_array_2, json_extract_json_1, update};
use diesel::query_builder::QueryBuilder;
use diesel::sql_types::{BigInt, Integer, Json, Nullable, Text};
use diesel::sqlite::SqliteQueryBuilder;
use diesel::{insert_into, prelude::*};
use eyre::{Context, Result, eyre};
use itertools::Itertools;
use tracing::instrument;

use super::schema::{
    self, Asset as AssetTbl, AssetGeocode, AssetGeotag as AssetGeotagTbl, RevGeocodeResult,
};
use super::{
    db_entity::{DbAsset, DbAssetThumbnail, DbInsertAsset, to_db_timezone_info},
    util::datetime_to_db_repr,
};
use crate::db::DbConn;
use crate::model::{
    self, Asset, AssetFile, AssetGeotag, AssetId, AssetLocation, AssetPathOnDisk, AssetRootDirId,
    AssetSpe, AssetThumbnail, AssetThumbnailId, AssetType, CreateAsset, CreateAssetSpe,
    DuplicateFileId, FileId, GpsCoords, GpsCoordsFixed, GpsSource, Image, IsOriginalStreamable,
    MirrorCorrection, OriginalStreaming, RotationCorrection, Size, ThumbnailType, TimestampInfo,
    Video,
};
use crate::repository::db_entity::{
    DbAssetFile, DbAssetGeotag, DbImageFile, DbInsertAssetFile, DbInsertVideoFile, DbVideoFile,
    GeotagLinkType,
};
use crate::repository::timeline::{AssetInTimelineExtra, GeoBbox};

#[diesel::dsl::auto_type]
pub(super) fn geocode_field(json_path: &'static str) -> _ {
    let j: diesel::sqlite::expression::dsl::json<Text, schema::RevGeocodeResult::response> =
        json::<Text, schema::RevGeocodeResult::response>(schema::RevGeocodeResult::response);
    let s: diesel::sqlite::expression::dsl::json_extract_string<
        Json,
        diesel::sqlite::expression::dsl::json<Text, schema::RevGeocodeResult::response>,
        &'static str,
    > = diesel::dsl::json_extract_string(j, json_path);
    s.nullable()
}

pub(super) fn select_geocode_fields() -> (geocode_field, geocode_field, geocode_field, geocode_field)
{
    (
        geocode_field("$.features[0].properties.geocoding.country"),
        geocode_field("$.features[0].properties.geocoding.state"),
        geocode_field("$.features[0].properties.geocoding.city"),
        geocode_field("$.features[0].properties.geocoding.locality"),
    )
}

pub(super) fn assemble_geocode(
    (country, state, city, name): GeocodeFields,
) -> Option<AssetLocation> {
    Some(AssetLocation {
        country: country?,
        state,
        city,
        name,
    })
}

pub(super) type GeocodeFields = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

pub(super) type GeotagFields = (Option<GpsSource>, Option<i64>, Option<i64>);

#[diesel::dsl::auto_type]
pub(super) fn select_geotag_fields() -> _ {
    (
        AssetGeotagTbl::gps_source.nullable(),
        AssetGeotagTbl::gps_latitude.nullable(),
        AssetGeotagTbl::gps_longitude.nullable(),
    )
}

pub(super) fn assemble_geotag(
    (gps_source, gps_lat, gps_lon): GeotagFields,
) -> Result<Option<AssetGeotag>> {
    match (gps_source, gps_lat, gps_lon) {
        (Some(gps_source), Some(lat), Some(lon)) => Ok(Some(model::AssetGeotag {
            gps_source,
            gps_coords: Some(GpsCoordsFixed { lat, lon }),
        })),
        (Some(gps_source @ GpsSource::User), None, None) => Ok(Some(model::AssetGeotag {
            gps_source,
            gps_coords: None,
        })),
        (None, None, None) => Ok(None),
        (gps_source, lat, lon) => {
            tracing::error!(
                ?gps_source,
                ?lat,
                ?lon,
                "invalid combinations of AssetGeotag columns"
            );
            Err(eyre!(
                "invalid combination of AssetGeotag columns: {gps_source:?}, {lat:?}, {lon:?}"
            ))
        }
    }
}

#[diesel::dsl::auto_type]
pub(super) fn join_geocode_results() -> _ {
    AssetGeocode::table
        .on(coalesce(AssetTbl::geotag_source_id, AssetTbl::asset_id).eq(AssetGeocode::asset_id))
        .inner_join(
            RevGeocodeResult::table.on(AssetGeocode::geocode_result_id
                .eq(RevGeocodeResult::result_id)
                .and(RevGeocodeResult::is_error.eq(0i32))),
        )
}

#[declare_sql_function]
extern "SQL" {
    fn coalesce(a: Nullable<BigInt>, b: BigInt) -> BigInt;
    #[sql_name = "COALESCE"]
    fn coalesce_int(a: Nullable<Integer>, b: Integer) -> Integer;
}

#[diesel::dsl::auto_type]
pub(super) fn join_asset_geotag() -> _ {
    AssetGeotagTbl::table
        .on(AssetGeotagTbl::asset_id.eq(coalesce(AssetTbl::geotag_source_id, AssetTbl::asset_id)))
}

pub fn get_asset(conn: &mut DbConn, id: AssetId) -> Result<Asset> {
    use schema::{Asset, AssetFile};
    conn.transaction(|conn| {
        let (db_asset, db_file, geotag_cols, geocode_fields): (
            DbAsset,
            DbAssetFile,
            GeotagFields,
            GeocodeFields,
        ) = Asset::table
            .find(id.0)
            .inner_join(AssetFile::table.on(AssetFile::file_id.eq(Asset::rep_file_id)))
            .left_join(join_asset_geotag())
            .left_join(join_geocode_results())
            .select((
                DbAsset::as_select(),
                DbAssetFile::as_select(),
                select_geotag_fields(),
                select_geocode_fields(),
            ))
            .first(conn)?;
        let image_asset: Option<DbImageFile> = DbImageFile::belonging_to(&db_file)
            .select(DbImageFile::as_select())
            .get_result(conn)
            .optional()?;
        let geotag = assemble_geotag(geotag_cols)?;
        if let Some(image_asset) = image_asset {
            return Ok(model::Asset {
                base: db_asset.try_into()?,
                sp: AssetSpe::Image(Image {
                    file_id: FileId(db_file.file_id),
                    image_format_name: image_asset.image_format_name,
                }),
                rep_file: db_file.try_into()?,
                geotag,
                geocode: assemble_geocode(geocode_fields),
            });
        }
        let video_asset: Option<DbVideoFile> = DbVideoFile::belonging_to(&db_file)
            .select(DbVideoFile::as_select())
            .get_result(conn)
            .optional()?;
        if let Some(video_asset) = video_asset {
            return Ok(model::Asset {
                base: db_asset.try_into()?,
                rep_file: db_file.try_into()?,
                sp: AssetSpe::Video(video_asset.try_into()?),
                geotag,
                geocode: assemble_geocode(geocode_fields),
            });
        }
        panic!("asset is neither image nor video, db constraints disallow this")
    })
}

pub fn get_asset_full(
    conn: &mut DbConn,
    ids: &[AssetId],
) -> Result<Vec<(Asset, AssetInTimelineExtra)>> {
    use schema::{Asset, AssetFile};
    let rows: Vec<(
        DbAsset,
        DbAssetFile,
        Option<DbImageFile>,
        Option<String>,
        Option<DbVideoFile>,
        GeotagFields,
        GeocodeFields,
    )> = Asset::table
        .filter(Asset::asset_id.eq_any(ids))
        .inner_join(AssetFile::table.on(AssetFile::file_id.eq(Asset::rep_file_id)))
        .left_join(schema::ImageFile::table.on(AssetFile::file_id.eq(schema::ImageFile::file_id)))
        .left_join(
            schema::ImageRepresentationsJson::table
                .on(schema::ImageFile::file_id.eq(schema::ImageRepresentationsJson::file_id)),
        )
        .left_join(schema::VideoFile::table.on(AssetFile::file_id.eq(schema::VideoFile::file_id)))
        .left_join(join_asset_geotag())
        .left_join(join_geocode_results())
        .select((
            DbAsset::as_select(),
            DbAssetFile::as_select(),
            Option::<DbImageFile>::as_select(),
            schema::ImageRepresentationsJson::image_representations.nullable(),
            Option::<DbVideoFile>::as_select(),
            select_geotag_fields(),
            select_geocode_fields(),
        ))
        .load(conn)?;

    rows.into_iter()
        .map(
            |(
                db_asset,
                db_file,
                db_image,
                image_reprs_json,
                db_video,
                geotag_cols,
                geocode_fields,
            )| {
                let geotag = assemble_geotag(geotag_cols)?;
                match (db_image, image_reprs_json, db_video) {
                    (Some(db_image), image_reprs_json, None) => {
                        let extra = AssetInTimelineExtra::Image {
                            representations: image_reprs_json.unwrap_or("[]".to_owned()),
                        };
                        Ok((
                            model::Asset {
                                base: db_asset.try_into()?,
                                sp: AssetSpe::Image(Image {
                                    file_id: FileId(db_file.file_id),
                                    image_format_name: db_image.image_format_name,
                                }),
                                rep_file: db_file.try_into()?,
                                geotag,
                                geocode: assemble_geocode(geocode_fields),
                            },
                            extra,
                        ))
                    }
                    (None, None, Some(db_video)) => {
                        let extra = AssetInTimelineExtra::Video {};
                        Ok((
                            model::Asset {
                                base: db_asset.try_into()?,
                                rep_file: db_file.try_into()?,
                                sp: AssetSpe::Video(db_video.try_into()?),
                                geotag,
                                geocode: assemble_geocode(geocode_fields),
                            },
                            extra,
                        ))
                    }
                    other => {
                        panic!("invalid combination of Asset tables/columns: {other:?}");
                    }
                }
            },
        )
        .try_collect()
}

pub fn get_asset_file(conn: &mut DbConn, id: FileId) -> Result<model::AssetFile> {
    schema::AssetFile::table
        .find(id.0)
        .select(DbAssetFile::as_select())
        .get_result::<DbAssetFile>(conn)?
        .try_into()
}

pub fn get_all_asset_files(conn: &mut DbConn) -> Result<Vec<model::AssetFile>> {
    schema::AssetFile::table
        .select(DbAssetFile::as_select())
        .load::<DbAssetFile>(conn)?
        .into_iter()
        .map(AssetFile::try_from)
        .try_collect()
}

pub fn get_video_file(conn: &mut DbConn, id: FileId) -> Result<(model::Video, model::AssetFile)> {
    use schema::{AssetFile, VideoFile};
    let (db_video, db_file) = VideoFile::table
        .find(id.0)
        .inner_join(AssetFile::table)
        .select((DbVideoFile::as_select(), DbAssetFile::as_select()))
        .first::<(DbVideoFile, DbAssetFile)>(conn)?;
    Ok((db_video.try_into()?, db_file.try_into()?))
}

pub fn get_image_file(conn: &mut DbConn, id: FileId) -> Result<(model::Image, model::AssetFile)> {
    use schema::{AssetFile, ImageFile};
    let (db_image, db_file) = ImageFile::table
        .find(id.0)
        .inner_join(AssetFile::table)
        .select((DbImageFile::as_select(), DbAssetFile::as_select()))
        .first::<(DbImageFile, DbAssetFile)>(conn)?;
    Ok((db_image.try_into()?, db_file.try_into()?))
}

pub fn get_files_with_hash(
    conn: &mut DbConn,
    with_hash: u64,
) -> Result<Option<(FileId, Vec<DuplicateFileId>)>> {
    use schema::{AssetFile, DuplicateFile};
    let with_hash = with_hash.to_le_bytes();
    conn.transaction(|conn| {
        let file_id: Option<i64> = AssetFile::table
            .select(AssetFile::file_id)
            .filter(AssetFile::hash.eq(with_hash))
            .first(conn)
            .optional()
            .wrap_err("error querying table AssetFile by hash")?;
        let file_id = match file_id {
            Some(id) => FileId(id),
            None => return Ok(None),
        };
        let dupe_ids: Vec<i64> = DuplicateFile::table
            .select(DuplicateFile::dup_file_id)
            .filter(DuplicateFile::file_id.eq(file_id.0))
            .load(conn)
            .wrap_err("error querying table DuplicateFile by hash")?;
        Ok(Some((
            file_id,
            dupe_ids.into_iter().map(DuplicateFileId).collect(),
        )))
    })
}

pub fn get_asset_path_on_disk(conn: &mut DbConn, id: FileId) -> Result<AssetPathOnDisk> {
    use schema::AssetFile;
    use schema::AssetRootDir;
    let (file_id, root_path, path, filename): (i64, String, String, String) = AssetFile::table
        .inner_join(AssetRootDir::table)
        .filter(AssetFile::file_id.eq(id.0))
        .select((
            AssetFile::file_id,
            AssetRootDir::path,
            AssetFile::directory,
            AssetFile::filename,
        ))
        .first(conn)?;
    Ok(AssetPathOnDisk {
        file_id: FileId(file_id),
        asset_root_path: root_path.into(),
        path_in_asset_root: path.into(),
        filename,
    })
}

pub fn asset_or_duplicate_with_path_exists(
    conn: &mut DbConn,
    asset_root_dir_id: AssetRootDirId,
    path: &Path,
) -> Result<bool> {
    use diesel::sql_types::Integer;
    use schema::AssetFile;
    use schema::DuplicateFile;
    let directory = path.parent().map(|p| p.to_string()).unwrap_or_default();
    let filename = path
        .file_name()
        .ok_or(eyre!("path must have a file component"))?
        .to_string();
    let r: Vec<_> = AssetFile::table
        .filter(
            AssetFile::root_dir_id
                .eq(asset_root_dir_id.0)
                .and(AssetFile::directory.eq(&directory))
                .and(AssetFile::filename.eq(&filename)),
        )
        .select(1.into_sql::<Integer>())
        .limit(1)
        .union(
            DuplicateFile::table
                .filter(
                    DuplicateFile::root_dir_id
                        .eq(asset_root_dir_id.0)
                        .and(DuplicateFile::file_path.eq(path.as_str())),
                )
                .select(1.into_sql::<Integer>())
                .limit(1),
        )
        .load::<i32>(conn)?;
    Ok(!r.is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExistingFileResult {
    FileExists(AssetFile),
    DuplicateExists {
        duplicate_id: DuplicateFileId,
        original_file: AssetFile,
    },
}

#[tracing::instrument(skip(conn), level = "trace")]
pub fn get_asset_or_duplicate_with_path(
    conn: &mut DbConn,
    asset_root_dir_id: AssetRootDirId,
    path: &Path,
) -> Result<Option<ExistingFileResult>> {
    use schema::AssetFile;
    use schema::DuplicateFile;
    let directory = path.parent().map(|p| p.to_string()).unwrap_or_default();
    let filename = path
        .file_name()
        .ok_or(eyre!("path must have a file component"))?
        .to_string();
    conn.transaction(|conn| {
        let existing_file = AssetFile::table
            .filter(
                AssetFile::root_dir_id
                    .eq(asset_root_dir_id.0)
                    .and(AssetFile::directory.eq(&directory))
                    .and(AssetFile::filename.eq(&filename)),
            )
            .select(DbAssetFile::as_select())
            .get_result(conn)
            .optional()
            .wrap_err("error querying table AssetFile")?;
        if let Some(existing_file) = existing_file {
            return Ok(Some(ExistingFileResult::FileExists(
                existing_file.try_into()?,
            )));
        }
        let existing_duplicate: Option<(i64, DbAssetFile)> = DuplicateFile::table
            .inner_join(AssetFile::table)
            .filter(
                DuplicateFile::root_dir_id
                    .eq(asset_root_dir_id.0)
                    .and(DuplicateFile::file_path.eq(path.as_str())),
            )
            .select((DuplicateFile::dup_file_id, DbAssetFile::as_select()))
            .get_result(conn)
            .optional()
            .wrap_err("error querying table DuplicateFile")?;
        if let Some((duplicate_id, original_file)) = existing_duplicate {
            Ok(Some(ExistingFileResult::DuplicateExists {
                duplicate_id: DuplicateFileId(duplicate_id),
                original_file: original_file.try_into()?,
            }))
        } else {
            Ok(None)
        }
    })
}

pub fn get_assets(conn: &mut DbConn) -> Result<Vec<Asset>> {
    use schema::{Asset, AssetFile, ImageFile, VideoFile};
    let images = Asset::table
        .inner_join(AssetFile::table.on(Asset::rep_file_id.eq(AssetFile::file_id)))
        .inner_join(ImageFile::table.on(Asset::rep_file_id.eq(ImageFile::file_id)))
        .left_join(join_geocode_results())
        .left_join(join_asset_geotag())
        .select((
            DbAsset::as_select(),
            DbAssetFile::as_select(),
            DbImageFile::as_select(),
            select_geotag_fields(),
            select_geocode_fields(),
        ))
        .load(conn)?
        .into_iter()
        .map(
            |(base, file, image, geotag_fields, geocode_fields): (
                DbAsset,
                DbAssetFile,
                DbImageFile,
                GeotagFields,
                GeocodeFields,
            )| {
                Ok(model::Asset {
                    base: base.try_into()?,
                    rep_file: file.try_into()?,
                    sp: AssetSpe::Image(image.try_into()?),
                    geotag: assemble_geotag(geotag_fields)?,
                    geocode: assemble_geocode(geocode_fields),
                })
            },
        );
    let videos = Asset::table
        .inner_join(AssetFile::table.on(Asset::rep_file_id.eq(AssetFile::file_id)))
        .inner_join(VideoFile::table.on(Asset::rep_file_id.eq(VideoFile::file_id)))
        .left_join(join_geocode_results())
        .left_join(join_asset_geotag())
        .select((
            DbAsset::as_select(),
            DbAssetFile::as_select(),
            DbVideoFile::as_select(),
            select_geotag_fields(),
            select_geocode_fields(),
        ))
        .load(conn)?
        .into_iter()
        .map(
            |(base, file, video, geotag_fields, geocode_fields): (
                DbAsset,
                DbAssetFile,
                DbVideoFile,
                GeotagFields,
                GeocodeFields,
            )| {
                Ok(model::Asset {
                    base: base.try_into()?,
                    rep_file: file.try_into()?,
                    sp: AssetSpe::Video(video.try_into()?),
                    geotag: assemble_geotag(geotag_fields)?,
                    geocode: assemble_geocode(geocode_fields),
                })
            },
        );
    images.chain(videos).collect::<Result<Vec<_>>>()
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AssetHasThumbnails {
    pub file_id: FileId,
    pub thumbnails: Vec<AssetThumbnail>,
}

#[instrument(skip(conn), level = "debug")]
pub fn get_assets_with_missing_thumbnail(
    conn: &mut DbConn,
    limit: Option<i64>,
) -> Result<Vec<AssetHasThumbnails>> {
    #[derive(Debug, Clone, QueryableByName, Selectable)]
    #[diesel(table_name = super::schema::AssetFile)]
    #[diesel(check_for_backend(diesel::sqlite::Sqlite))]
    struct FileIdRow {
        pub file_id: i64,
    }
    const NUM_THUMBNAILS_PER_ASSET: i64 = 4;

    let missing_thumbnails: Vec<(FileIdRow, Option<DbAssetThumbnail>)> = diesel::sql_query(
        r#"
        SELECT AssetFile.file_id, AssetThumbnail.*
        FROM AssetFile
        LEFT JOIN AssetThumbnail ON AssetFile.file_id = AssetThumbnail.file_id
        WHERE AssetFile.file_id NOT IN (
            SELECT at.file_id FROM AssetThumbnail at
            GROUP BY at.file_id
            HAVING COUNT(at.thumbnail_id) >= $1
        )
        ORDER BY AssetFile.file_id;
            "#,
    )
    .bind::<diesel::sql_types::BigInt, _>(NUM_THUMBNAILS_PER_ASSET)
    .load(conn)
    .wrap_err("error querying for AssetFile with missing thumbnails")?;

    let result = missing_thumbnails
        .into_iter()
        .map(|(file_id, db_thumbnail)| {
            Ok((
                FileId(file_id.file_id),
                db_thumbnail
                    .map(model::AssetThumbnail::try_from)
                    .transpose()?,
            ))
        })
        .collect::<Result<Vec<(FileId, Option<model::AssetThumbnail>)>>>()?
        .into_iter()
        .fold(
            Vec::default(),
            |mut acc: Vec<AssetHasThumbnails>, (file_id, thumbnail)| {
                match acc.last_mut() {
                    None => {
                        acc.push(AssetHasThumbnails {
                            file_id,
                            thumbnails: thumbnail.into_iter().collect(),
                        });
                    }
                    Some(a) if a.file_id == file_id => a.thumbnails.push(thumbnail.expect(
                        "row with null AssetThumbnail can only occur zero or one time per file_id",
                    )),
                    Some(_a) => {
                        acc.push(AssetHasThumbnails {
                            file_id,
                            thumbnails: thumbnail.into_iter().collect(),
                        });
                    }
                };
                acc
            },
        );
    Ok(result)
}

#[instrument(skip(conn), level = "trace")]
pub fn get_thumbnails_for_asset(
    conn: &mut DbConn,
    asset_id: FileId,
) -> Result<Vec<AssetThumbnail>> {
    use schema::AssetThumbnail;
    let rows: Vec<DbAssetThumbnail> = AssetThumbnail::table
        .filter(AssetThumbnail::file_id.eq(asset_id.0))
        .select(DbAssetThumbnail::as_select())
        .get_results(conn)?;
    rows.into_iter()
        .map(|r| r.try_into())
        .collect::<Result<Vec<_>>>()
}

pub fn delete_thumbnails_for_file(conn: &mut DbConn, file_ids: Option<&[FileId]>) -> Result<usize> {
    use schema::AssetThumbnail;
    if let Some(file_ids) = file_ids {
        diesel::delete(AssetThumbnail::table)
            .filter(AssetThumbnail::file_id.eq_any(file_ids.iter().map(|id| id.0)))
            .execute(conn)
            .wrap_err("error deleting from table AssetThumbnail")
    } else {
        diesel::delete(AssetThumbnail::table)
            .execute(conn)
            .wrap_err("error deleting from table AssetThumbnail")
    }
}

#[instrument(
    skip_all,
    fields(path=create_asset.base.file_path.as_str()),
    level = "debug",
)]
pub fn create_asset(conn: &mut DbConn, create_asset: CreateAsset) -> Result<AssetId> {
    let timezone_offset: Option<_> = match create_asset.base.timestamp_info {
        TimestampInfo::TzCertain(tz)
        | TimestampInfo::TzSetByUser(tz)
        | TimestampInfo::TzInferredLocation(tz)
        | TimestampInfo::TzGuessedLocal(tz) => Some(Cow::Owned(tz.to_string())),
        TimestampInfo::UtcCertain | TimestampInfo::NoTimestamp => None,
    };
    let directory = create_asset
        .base
        .file_path
        .parent()
        .map(|p| p.to_string())
        .unwrap_or_default();
    let filename = create_asset
        .base
        .file_path
        .file_name()
        .ok_or(eyre!("path must have a file component"))?
        .to_string();
    conn.immediate_transaction(|conn| {
        let now = Utc::now();
        let insertable_file = DbInsertAssetFile {
            file_id: None,
            asset_id: Some(0),
            asset_type: match &create_asset.spe {
                CreateAssetSpe::Image(_) => AssetType::Image,
                CreateAssetSpe::Video(_) => AssetType::Video,
            },
            root_dir_id: create_asset.base.root_dir_id.0,
            file_type: create_asset.base.file_type.into(),
            directory: directory.into(),
            filename: filename.into(),
            hash: create_asset
                .base
                .hash
                .map(|h| Cow::Owned(h.to_le_bytes().to_vec())),
            added_at: datetime_to_db_repr(&now),
            verified_at: datetime_to_db_repr(&now),
            width: create_asset.base.size.width,
            height: create_asset.base.size.height,
            rotation_correction: create_asset.base.rotation_correction,
        };
        let file_id: i64 = insert_into(schema::AssetFile::table)
            .values((
                insertable_file,
                schema::AssetFile::exiftool_output.eq(make_exiftool_json_array2(
                    &create_asset.base.exiftool_output_g0,
                    &create_asset.base.exiftool_output_g1,
                )),
            ))
            .returning(schema::AssetFile::file_id)
            .get_result(conn)
            .wrap_err("error inserting AssetFile")?;

        let insertable: DbInsertAsset = DbInsertAsset {
            asset_id: None,
            asset_type: match &create_asset.spe {
                CreateAssetSpe::Image(_) => AssetType::Image,
                CreateAssetSpe::Video(_) => AssetType::Video,
            },
            rep_file_id: Some(file_id),
            is_hidden: i32::from(create_asset.base.is_hidden),
            taken_date: datetime_to_db_repr(&create_asset.base.taken_date),
            timezone_offset,
            timezone_info: to_db_timezone_info(&create_asset.base.timestamp_info),
            geotag_source_id: None,
        };
        let asset_id: i64 = insert_into(schema::Asset::table)
            .values(&insertable)
            .returning(schema::Asset::asset_id)
            .get_result(conn)
            .wrap_err("error inserting Asset")?;

        if let Some(GpsCoordsFixed { lat, lon }) = create_asset.base.gps_coordinates {
            insert_into(schema::AssetGeotag::table)
                .values(DbAssetGeotag {
                    asset_id,
                    gps_latitude: Some(lat),
                    gps_longitude: Some(lon),
                    gps_source: create_asset.base.gps_source,
                })
                .execute(conn)
                .wrap_err("error inserting AssetGeotag")?;
        }

        diesel::update(schema::AssetFile::table.find(file_id))
            .set(schema::AssetFile::asset_id.eq(asset_id))
            .execute(conn)
            .wrap_err("Error updating AssetFile.asset_id")?;

        match create_asset.spe {
            CreateAssetSpe::Image(create_asset_image) => {
                let _file_id = insert_into(schema::ImageFile::table)
                    .values((
                        schema::ImageFile::file_id.eq(file_id),
                        schema::ImageFile::image_format_name
                            .eq(&create_asset_image.image_format_name),
                    ))
                    .execute(conn)
                    .wrap_err("error inserting ImageFile")?;
            }
            CreateAssetSpe::Video(create_asset_video) => {
                let _video_file_id = insert_into(schema::VideoFile::table)
                    .values(DbInsertVideoFile {
                        file_id,
                        ffprobe_output: Cow::Borrowed(&create_asset_video.ffprobe_output.0),
                        video_codec_name: create_asset_video.video_codec_name.as_str().into(),
                        video_bitrate: create_asset_video.video_bitrate,
                        video_duration_ms: create_asset_video.video_duration_ms,
                        audio_codec_name: create_asset_video
                            .audio_codec_name
                            .as_deref()
                            .map(Cow::Borrowed),
                        original_streaming: None,
                        original_streaming_state: None,
                        dash_index_disabled: 0,
                        max_iframe_interval: create_asset_video.max_iframe_interval,
                        frame_rate_num: create_asset_video.frame_rate.map(|(num, _)| num),
                        frame_rate_denom: create_asset_video.frame_rate.map(|(_, denom)| denom),
                    })
                    .execute(conn)
                    .wrap_err("error inserting VideoAsset")?;
            }
        }

        Ok(AssetId(asset_id))
    })
}

#[instrument(skip(conn), level = "trace")]
pub fn insert_asset_thumbnail(
    conn: &mut DbConn,
    thumbnail: AssetThumbnail,
) -> Result<AssetThumbnailId> {
    use schema::AssetThumbnail;
    let id: i64 = diesel::insert_into(AssetThumbnail::table)
        .values((
            AssetThumbnail::file_id.eq(thumbnail.file_id.0),
            AssetThumbnail::ty.eq(thumbnail.ty),
            AssetThumbnail::width.eq(thumbnail.size.width),
            AssetThumbnail::height.eq(thumbnail.size.height),
            AssetThumbnail::format_name.eq(thumbnail.format.to_string()),
        ))
        .returning(AssetThumbnail::thumbnail_id)
        .get_result(conn)
        .wrap_err("error inserting into table AssetThumbnail")?;
    Ok(AssetThumbnailId(id))
}

pub fn get_exiftool_output(conn: &mut DbConn, file_id: FileId) -> Result<String> {
    use schema::AssetFile;
    let exiftool_output: String = AssetFile::table
        .filter(AssetFile::file_id.eq(file_id.0))
        .select(AssetFile::exiftool_output)
        .get_result(conn)
        .wrap_err("error querying table AssetFile")?;
    Ok(exiftool_output)
}

#[instrument(skip(conn), level = "debug")]
pub fn get_video_files_with_no_acceptable_audio_repr(
    conn: &mut DbConn,
) -> Result<Vec<(AssetFile, Video)>> {
    let query = diesel::sql_query(
        r#"
            SELECT AssetFile.*, VideoFile.* 
            FROM AssetFile INNER JOIN VideoFile ON AssetFile.file_id = VideoFile.file_id
            WHERE
            VideoFile.audio_codec_name IS NOT NULL
            AND
            NOT EXISTS
            (
                SELECT * FROM
                (
                    SELECT ar.codec_name FROM AudioRepresentation ar WHERE ar.file_id = VideoFile.file_id
                    UNION
                    SELECT VideoFile.audio_codec_name WHERE VideoFile.original_streaming = 2 OR VideoFile.original_streaming = 3
                )
                INTERSECT SELECT * FROM AcceptableAudioCodec
            );
        "#,
    );
    let db_assets: Vec<(DbAssetFile, DbVideoFile)> = query
        .load(conn)
        .wrap_err("error querying for VideoFiles with no acceptable codec representations")?;
    db_assets
        .into_iter()
        .map(|(asset_file, video_file)| {
            Ok((
                model::AssetFile::try_from(asset_file)?,
                model::Video::try_from(video_file)?,
            ))
        })
        .collect::<Result<Vec<_>>>()
}

#[instrument(skip(conn), level = "debug")]
pub fn get_video_files_with_no_acceptable_video_repr(
    conn: &mut DbConn,
) -> Result<Vec<(AssetFile, Video)>> {
    let query = diesel::sql_query(
        r#"
            SELECT AssetFile.*, VideoFile.* 
            FROM AssetFile INNER JOIN VideoFile ON AssetFile.file_id = VideoFile.file_id
            WHERE
            (
                NOT EXISTS
                (
                    SELECT 1 FROM DisableVideoTranscodingGlob
                    WHERE DisableVideoTranscodingGlob.kind = 1
                    AND COALESCE(DisableVideoTranscodingGlob.root_dir_id, AssetFile.root_dir_id) = AssetFile.root_dir_id
                    AND DisableVideoTranscodingGlob.is_include = 0
                    AND AssetFile.file_path GLOB pattern
                )
                OR EXISTS
                (
                    SELECT 1 FROM DisableVideoTranscodingGlob
                    WHERE DisableVideoTranscodingGlob.is_include = 1
                    AND COALESCE(DisableVideoTranscodingGlob.root_dir_id, AssetFile.root_dir_id) = AssetFile.root_dir_id
                    AND AssetFile.file_path GLOB pattern
                )
            )
            AND
            NOT EXISTS
            (
                SELECT * FROM
                (
                    SELECT vr.codec_name FROM VideoRepresentation vr WHERE vr.file_id = VideoFile.file_id
                    UNION
                    SELECT VideoFile.video_codec_name WHERE VideoFile.original_streaming = 1 OR VideoFile.original_streaming = 3
                )
                INTERSECT SELECT * FROM AcceptableVideoCodec
            );
        "#,
    );
    let db_assets: Vec<(DbAssetFile, DbVideoFile)> = query
        .load(conn)
        .wrap_err("error querying for VideoFiles with no acceptable codec representations")?;
    db_assets
        .into_iter()
        .map(|(asset_file, video_file)| {
            Ok((
                model::AssetFile::try_from(asset_file)?,
                model::Video::try_from(video_file)?,
            ))
        })
        .collect::<Result<Vec<_>>>()
}

#[derive(Debug, Clone, PartialEq)]
pub struct VideoQualityRung {
    pub file_id: FileId,
    pub asset_size: Size,
    pub bitrate_cap: i32,
    pub ladder_minor_dim_upper: i32,
    pub scaled_minor_dim: i32,
    pub frame_rate: Option<(i32, i32)>,
}

#[instrument(skip(conn), level = "debug")]
pub fn get_missing_video_ladders(conn: &mut DbConn) -> Result<Vec<VideoQualityRung>> {
    let query = diesel::sql_query(
        r#"
            WITH ShrinkFactor(fac) AS (SELECT 1.0 / SQRT(2.0))
            , Ladder(dim_upper, dim_lower, bitrate) AS (
                SELECT r1.size AS dim_upper, (SELECT COALESCE(MAX(r2.size), 0) FROM VideoQualityLadder r2 WHERE r2.size < r1.size) AS dim_lower, r1.bitrate
                FROM VideoQualityLadder r1
            )
            , Vidrep AS (SELECT *, MIN(VideoRepresentation.width, VideoRepresentation.height) AS minor_dim FROM VideoRepresentation)
            , FilteredAsset AS (
                SELECT *, MIN(width, height) AS minor_dim FROM AssetFile
                WHERE AssetFile.asset_type = 2 AND (NOT EXISTS (
                    SELECT 1 FROM DisableVideoTranscodingGlob
                    WHERE is_include = 0
                    AND COALESCE(DisableVideoTranscodingGlob.root_dir_id, AssetFile.root_dir_id) = AssetFile.root_dir_id
                    AND AssetFile.file_path GLOB pattern
                )
                OR EXISTS (
                    SELECT 1 FROM DisableVideoTranscodingGlob
                    WHERE is_include = 1
                    AND COALESCE(DisableVideoTranscodingGlob.root_dir_id, AssetFile.root_dir_id) = AssetFile.root_dir_id
                    AND AssetFile.file_path GLOB pattern
                ))
            )
            , ScaledDim AS (
                SELECT FilteredAsset.file_id
                , FilteredAsset.width AS asset_width
                , FilteredAsset.height AS asset_height
                , VideoFile.frame_rate_num
                , VideoFile.frame_rate_denom
                , Ladder.dim_upper AS ladder_dim_upper
                , Ladder.bitrate AS ladder_bitrate
                , CAST(
                    ROUND(
                        FilteredAsset.minor_dim * POW(
                            (SELECT fac FROM ShrinkFactor)
                            , ROUND(
                                ln(CAST(Ladder.dim_upper AS REAL) / CAST(FilteredAsset.minor_dim AS REAL))
                                   / ln((SELECT fac FROM ShrinkFactor)))
                        )
                    )
                  AS INTEGER) AS scaled_minor_dim
                FROM FilteredAsset INNER JOIN VideoFile ON FilteredAsset.file_id = VideoFile.file_id
                , Ladder
                WHERE FilteredAsset.minor_dim > Ladder.dim_upper
            )
            SELECT file_id
            , asset_width
            , asset_height
            , ladder_dim_upper
            , ladder_bitrate
            , scaled_minor_dim
            , frame_rate_num
            , frame_rate_denom
            FROM ScaledDim
            WHERE NOT EXISTS (
              SELECT 1 FROM VideoRepresentation vr
              WHERE vr.file_id = ScaledDim.file_id
              AND vr.bitrate_cap = ladder_bitrate
              AND MIN(vr.width, vr.height) = scaled_minor_dim
            )
            ORDER BY ladder_bitrate ASC, asset_width * asset_height DESC;
        "#,
    );
    #[derive(Debug, Clone, QueryableByName)]
    struct Row {
        #[diesel(sql_type = BigInt)]
        pub file_id: i64,
        #[diesel(sql_type = Integer)]
        pub asset_width: i32,
        #[diesel(sql_type = Integer)]
        pub asset_height: i32,
        #[diesel(sql_type = Integer)]
        pub ladder_bitrate: i32,
        #[diesel(sql_type = Integer)]
        pub ladder_dim_upper: i32,
        #[diesel(sql_type = Integer)]
        pub scaled_minor_dim: i32,
        #[diesel(sql_type = Nullable<Integer>)]
        pub frame_rate_num: Option<i32>,
        #[diesel(sql_type = Nullable<Integer>)]
        pub frame_rate_denom: Option<i32>,
    }
    let rows: Vec<Row> = query
        .load(conn)
        .wrap_err("error querying for VideoFiles with missing quality ladder")?;
    rows.into_iter()
        .map(|row| {
            Ok(VideoQualityRung {
                file_id: FileId(row.file_id),
                asset_size: Size {
                    width: row.asset_width,
                    height: row.asset_height,
                },
                bitrate_cap: row.ladder_bitrate,
                ladder_minor_dim_upper: row.ladder_dim_upper,
                scaled_minor_dim: row.scaled_minor_dim,
                frame_rate: row.frame_rate_num.zip(row.frame_rate_denom),
            })
        })
        .try_collect()
}

#[instrument(skip(conn))]
pub fn get_video_files_with_original_streaming_due(
    conn: &mut DbConn,
) -> Result<Vec<(AssetFile, Video)>> {
    use schema::{AssetFile, VideoFile};
    let rows: Vec<(DbAssetFile, DbVideoFile)> = VideoFile::table
        .filter(
            VideoFile::original_streaming
                .is_null()
                .or(VideoFile::original_streaming
                    .ne(0)
                    .and(VideoFile::original_streaming_state.eq(0))),
        )
        .inner_join(AssetFile::table)
        .select((DbAssetFile::as_select(), DbVideoFile::as_select()))
        .load(conn)
        .wrap_err("error querying table VideoFile")?;
    rows.into_iter()
        .map(|(file, video)| Ok((model::AssetFile::try_from(file)?, Video::try_from(video)?)))
        .try_collect()
}

#[instrument(skip(conn, acceptable_codecs), level = "debug")]
pub fn get_image_assets_with_no_acceptable_repr(
    conn: &mut DbConn,
    acceptable_codecs: &[&str],
) -> Result<Vec<FileId>> {
    use diesel::dsl::{exists, not};
    use schema::{ImageFile, ImageRepresentation};
    let file_ids: Vec<i64> = ImageFile::table
        .filter(not(ImageFile::image_format_name.eq_any(acceptable_codecs)))
        .filter(not(exists(
            ImageRepresentation::table.filter(
                ImageRepresentation::file_id
                    .eq(ImageFile::file_id)
                    .and(ImageRepresentation::format_name.eq_any(acceptable_codecs)),
            ),
        )))
        .select(ImageFile::file_id)
        .load(conn)?;
    Ok(file_ids.into_iter().map(FileId).collect())
}

pub fn get_ffprobe_output(conn: &mut DbConn, video_file_id: FileId) -> Result<Vec<u8>> {
    use schema::VideoFile;
    let ffprobe_output: Vec<u8> = VideoFile::table
        .find(video_file_id.0)
        .select(VideoFile::ffprobe_output)
        .first(conn)?;
    Ok(ffprobe_output)
}

pub fn get_files_without_thumbhash(conn: &mut DbConn) -> Result<Vec<FileId>> {
    use schema::{AssetFile, AssetThumbnail};
    let rows = AssetFile::table
        .filter(
            AssetFile::thumb_hash.is_null().and(
                AssetFile::asset_type
                    .eq(AssetType::Image)
                    // videos only if they already have usable a thumbnail in original aspect ratio
                    // to create a thumbhash from
                    .or(AssetFile::asset_type
                        .eq(AssetType::Video)
                        .and(diesel::dsl::exists(
                            AssetThumbnail::table.filter(
                                AssetThumbnail::file_id
                                    .eq(AssetFile::file_id)
                                    .and(AssetThumbnail::ty.eq(ThumbnailType::LargeOrigAspect)),
                            ),
                        ))),
            ),
        )
        .select(AssetFile::file_id)
        .limit(1000)
        .get_results(conn)
        .wrap_err("error querying table AssetFile")?;
    debug_assert_eq!(rows.iter().unique().count(), rows.len());
    Ok(rows.into_iter().map(FileId).collect())
}

pub fn set_file_thumbhash(conn: &mut DbConn, file_id: FileId, thumbhash: &str) -> Result<()> {
    use schema::AssetFile;
    let n_affected = diesel::update(AssetFile::table)
        .filter(AssetFile::file_id.eq(file_id.0))
        .set(AssetFile::thumb_hash.eq(thumbhash))
        .execute(conn)
        .wrap_err("error updating column AssetFile.thumb_hash")?;
    if n_affected == 1 {
        Ok(())
    } else {
        Err(eyre!("error updating column AssetFile.thumb_hash"))
    }
}

pub fn set_assets_hidden(conn: &mut DbConn, set_hidden: bool, asset_ids: &[AssetId]) -> Result<()> {
    use schema::Asset;
    diesel::update(Asset::table.filter(Asset::asset_id.eq_any(asset_ids.iter().map(|id| id.0))))
        .set(Asset::is_hidden.eq(i32::from(set_hidden)))
        .execute(conn)
        .wrap_err("error updating column Asset.is_hidden")?;
    Ok(())
}

use diesel::helper_types::*;

#[diesel::dsl::auto_type]
fn make_exiftool_json_array2<'a>(exiftool_json_g0: &'a str, exiftool_json_g1: &'a str) -> _ {
    let g0 = json_extract_json_1(json(exiftool_json_g0.into_sql::<Text>()), "$[0]");
    let g1 = json_extract_json_1(json(exiftool_json_g1.into_sql::<Text>()), "$[0]");
    json_array_2(g0, g1).cast::<Text>()
}

#[tracing::instrument(level = "trace", skip(conn))]
pub fn set_exiftool_output(
    conn: &mut DbConn,
    file_id: FileId,
    exiftool_json_g0: &str,
    exiftool_json_g1: &str,
) -> Result<()> {
    conn.transaction(|conn| {
        let n_affected = update(schema::AssetFile::table)
            .filter(schema::AssetFile::file_id.eq(file_id))
            .set(
                schema::AssetFile::exiftool_output.eq(make_exiftool_json_array2(
                    exiftool_json_g0,
                    exiftool_json_g1,
                )),
            )
            .execute(conn)
            .wrap_err("error updating column AssetFile.exiftool_output")?;
        if n_affected == 1 {
            Ok(())
        } else {
            Err(eyre!("update query affects {n_affected} rows, must be 1"))
        }
    })
}

/// Sets rotation for all files belonging to the same Asset
pub fn set_rotation_correction_all_asset_files(
    conn: &mut DbConn,
    file_id: FileId,
    rotation: RotationCorrection,
) -> Result<AssetId> {
    use schema::AssetFile;
    let rotation = match rotation {
        RotationCorrection::CW0 => 0,
        RotationCorrection::CW90 => 1,
        RotationCorrection::CW180 => 2,
        RotationCorrection::CW270 => 3,
    };
    let af2 = diesel::alias!(AssetFile as af2);
    diesel::update(AssetFile::table)
        .filter(
            AssetFile::asset_id.eq_any(af2.find(file_id.0).select(af2.field(AssetFile::asset_id))),
        )
        .set(AssetFile::rotation_correction.eq(rotation))
        .returning(AssetFile::asset_id)
        .get_result(conn)
        .map(AssetId)
        .wrap_err("error updating column AssetFile.rotation_correction")
}

/// Sets mirror for all files belonging to the same Asset
pub fn set_mirror_correction_all_asset_files(
    conn: &mut DbConn,
    file_id: FileId,
    mirror: MirrorCorrection,
) -> Result<AssetId> {
    use schema::AssetFile;
    let mirror = match mirror {
        MirrorCorrection::None => 0,
        MirrorCorrection::Horizontal => 1,
        MirrorCorrection::Vertical => 2,
    };
    let af2 = diesel::alias!(AssetFile as af2);
    diesel::update(AssetFile::table)
        .filter(
            AssetFile::asset_id.eq_any(af2.find(file_id.0).select(af2.field(AssetFile::asset_id))),
        )
        .set(AssetFile::mirror_correction.eq(mirror))
        .returning(AssetFile::asset_id)
        .get_result(conn)
        .map(AssetId)
        .wrap_err("error updating column AssetFile.mirror_correction")
}

#[instrument(skip(conn))]
pub fn set_asset_is_series_selection(
    conn: &mut DbConn,
    asset_id: AssetId,
    is_selection: bool,
) -> Result<()> {
    use schema::Asset;
    let n_affected = diesel::update(
        Asset::table.filter(
            Asset::asset_id
                .eq(asset_id.0)
                .and(Asset::is_series_selection.is_not_null()),
        ),
    )
    .set(Asset::is_series_selection.eq(Some(is_selection as i32)))
    .execute(conn)
    .wrap_err("error updating column Asset.is_series_selection")?;
    if n_affected == 1 {
        Ok(())
    } else {
        Err(eyre!(
            "Could not update Asset.is_series_selection: asset id {asset_id} is not part of any series"
        ))
    }
}

pub fn set_asset_max_iframe_interval(
    conn: &mut DbConn,
    asset_id: AssetId,
    interval: Option<f64>,
) -> Result<()> {
    todo!()
    // diesel::update(Asset::table.filter(Asset::asset_id.eq(asset_id.0))).set(Asset::h)
}

pub fn get_asset_has_ghi_index(
    conn: &mut DbConn,
    file_id: FileId,
) -> Result<Option<OriginalStreaming>> {
    use schema::VideoFile;
    let row = VideoFile::table
        .find(file_id.0)
        .select((
            VideoFile::original_streaming,
            VideoFile::original_streaming_state,
        ))
        .get_result::<(Option<IsOriginalStreamable>, Option<i32>)>(conn)
        .context("querying VideoFile for original_streaming")?;
    Ok(row.0.map(|streaming| OriginalStreaming {
        is_streamable: streaming,
        is_done: row.1.unwrap_or(0) != 0,
    }))
}

pub fn set_asset_ghi_disabled(
    conn: &mut DbConn,
    file_id: FileId,
    ghi_disabled: bool,
) -> Result<()> {
    use schema::VideoFile;
    conn.immediate_transaction(|conn| {
        let n_affected = diesel::update(VideoFile::table.find(file_id.0))
            .set((
                VideoFile::dash_index_disabled.eq(i32::from(ghi_disabled)),
                VideoFile::original_streaming_state.eq(diesel::dsl::case_when(
                    VideoFile::original_streaming.is_null(),
                    None::<i32>,
                )
                .otherwise(i32::from(false))),
            ))
            .execute(conn)
            .context("error updating columns VideoFile.dash_index_disabled")?;
        if n_affected == 1 {
            Ok(())
        } else {
            Err(eyre!("error updating column VideoFile.dash_index_disabled"))
        }
    })
}

pub fn set_asset_original_streamable(
    conn: &mut DbConn,
    file_id: FileId,
    state: OriginalStreaming,
) -> Result<()> {
    use schema::VideoFile;
    conn.immediate_transaction(|conn| {
        let n_affected = diesel::update(VideoFile::table.find(file_id.0))
            .set((
                VideoFile::original_streaming.eq(state.is_streamable),
                VideoFile::original_streaming_state.eq(match state.is_streamable {
                    IsOriginalStreamable::None => None,
                    _ => Some(i32::from(state.is_done)),
                }),
            ))
            .execute(conn)
            .context("error updating columns VideoFile.original_streaming")?;
        if n_affected == 1 {
            Ok(())
        } else {
            Err(eyre!("error updating column VideoFile.original_streaming"))
        }
    })
}

pub fn set_asset_original_streamable_done(
    conn: &mut DbConn,
    file_id: FileId,
    is_done: bool,
) -> Result<()> {
    use schema::VideoFile;
    conn.immediate_transaction(|conn| {
        let n_affected = diesel::update(VideoFile::table.find(file_id.0))
            .set(
                VideoFile::original_streaming_state.eq(diesel::dsl::case_when(
                    VideoFile::dash_index_disabled.eq(0),
                    Some(if is_done { 1 } else { 0 }),
                )
                .otherwise(Some(if is_done { 2 } else { 0 }))),
            )
            .execute(conn)
            .context("error updating columns VideoFile.original_streaming_state")?;
        if n_affected == 1 {
            Ok(())
        } else {
            Err(eyre!(
                "error updating column VideoFile.original_streaming_state"
            ))
        }
    })
}

#[instrument(skip(conn), level = "debug")]
pub fn refresh_metadata_device_info(conn: &mut DbConn, file_id: Option<FileId>) -> Result<()> {
    diesel::sql_query(
        r#"
        WITH Alias(canonical, alias) AS (
          VALUES ('LG Electronics', 'lge')
          , ('SONY', 'sony')
        )
        , Tags AS (
          SELECT
            file_id
            , asset_id
            , directory
            , COALESCE(
              json_extract(exiftool_output, '$[0].IFD0.Make')
              , json_extract(exiftool_output, '$[0].ExifIFD.Make')
              , json_extract(exiftool_output, '$[0].Keys.Make')
              , json_extract(exiftool_output, '$[0].XMP-exif.Make')
              , json_extract(exiftool_output, '$[0].Keys.AndroidMake')
              , json_extract(exiftool_output, '$[0].XML.DeviceManufacturer')
              , CASE
                  WHEN json_extract(exiftool_output, '$[0].Samsung.SamsungModel') IS NOT NULL
                    OR json_extract(exiftool_output, '$[0].UserData.Author') LIKE 'Samsung %'
                    OR json_extract(exiftool_output, '$[0].IFD0.Model') LIKE 'Samsung %'
                    OR json_extract(exiftool_output, '$[0].UserData.Unknown_smrd') IS 'TRUEBLUE'
                    OR json_extract(exiftool_output, '$[0].Samsung.Unknown_saut') IS NOT NULL
                  THEN 'samsung'
                  WHEN json_extract(exiftool_output, '$[0].UserData.Author') LIKE 'LG-%'
                    OR json_extract(exiftool_output, '$[0].UserData.Unknown_stvd') IS NOT NULL
                    OR json_extract(exiftool_output, '$[0].UserData.Unknown_hfdr') IS NOT NULL
                  THEN 'LG Electronics'
                  WHEN json_extract(exiftool_output, '$[0].Sony') IS NOT NULL
                  THEN 'SONY'
                  WHEN json_extract(exiftool_output, '$[0].GoPro') IS NOT NULL
                  THEN 'GoPro'
                  WHEN json_extract(exiftool_output, '$[0].Panasonic') IS NOT NULL
                  THEN 'Panasonic'
                  WHEN json_extract(exiftool_output, '$[0].Canon') IS NOT NULL
                  THEN 'Canon'
                  WHEN json_extract(exiftool_output, '$[0].Apple') IS NOT NULL
                  THEN 'Canon'
                END
            ) AS device_make
            , COALESCE(
              CASE
                WHEN json_extract(exiftool_output, '$[0].IFD0.Model') LIKE 'Samsung %'
                THEN substr(json_extract(exiftool_output, '$[0].IFD0.Model'), 9)
              END
              , json_extract(exiftool_output, '$[0].IFD0.Model')
              , json_extract(exiftool_output, '$[0].ExifIFD.Model')
              , json_extract(exiftool_output, '$[0].Keys.Model')
              , json_extract(exiftool_output, '$[0].XMP-exif.Model')
              , json_extract(exiftool_output, '$[0].Keys.AndroidModel')
              , json_extract(exiftool_output, '$[0].Samsung.SamsungModel')
              , json_extract(exiftool_output, '$[0].Canon.CanonModelID')
              , json_extract(exiftool_output, '$[0].XML.DeviceModelName')
              , json_extract(exiftool_output, '$[0].Sony.SonyModelID') IS NOT NULL
              , CASE
                  WHEN json_extract(exiftool_output, '$[0].UserData.Author') LIKE 'Samsung %'
                  THEN substr(json_extract(exiftool_output, '$[0].UserData.Author'), 9)
                  WHEN json_extract(exiftool_output, '$[0].UserData.Author') LIKE 'LG-%' -- usually ends in slash /
                  THEN json_extract(exiftool_output, '$[0].UserData.Author')
              END
            ) AS device_model
            , COALESCE(
              json_extract(exiftool_output, '$[0].ExifIFD.SerialNumber')
              , json_extract(exiftool_output, '$[0].Panasonic.InternalSerialNumber')
              , json_extract(exiftool_output, '$[0].FujiFilm.InternalSerialNumber')
              , json_extract(exiftool_output, '$[0].XML.DeviceSerialNo')
              , json_extract(exiftool_output, '$[0].GoPro.CameraSerialNumber')
            ) AS device_ident
            , COALESCE(
                json_extract(exiftool_output, '$[0].ExifIFD.LensMake')
                , json_extract(exiftool_output, '$[0].VideoKeys.LensMake')
              ) AS lens_make
            , COALESCE(
              json_extract(exiftool_output, '$[0].ExifIFD.LensModel')
              , json_extract(exiftool_output, '$[0].VideoKeys.LensModel')
              , json_extract(exiftool_output, '$[0].Sony.LensType3')
              , json_extract(exiftool_output, '$[0].Sony.LensType2')
              , json_extract(exiftool_output, '$[0].Sony.LensType')
              , json_extract(exiftool_output, '$[0].Sony.LensType')
              , json_extract(exiftool_output, '$[0].Sony.LensType')
              , json_extract(exiftool_output, '$[0].Canon.LensType')
              , json_extract(exiftool_output, '$[0].ExifIFD.LensInfo')
            ) AS lens_model
            , COALESCE(
              json_extract(exiftool_output, '$[0].ExifIFD.LensSerialNumber')
              , json_extract(exiftool_output, '$[0].Panasonic.LensSerialNumber')
              , json_extract(exiftool_output, '$[0].GoPro.GoPro_LINF')
            ) AS lens_ident
          FROM AssetFile
          WHERE COALESCE(?, AssetFile.file_id) = AssetFile.file_id
        )
        , BadNumbers(v) AS (
            VALUES (0xffffffff), (0xffff), (0xff), (1), (0)
        )
        INSERT OR REPLACE INTO AssetFileDevice(
        file_id
        , asset_id
        , directory
        , device_make
        , device_model
        , device_ident
        , lens_make
        , lens_model
        , lens_ident
        )
        SELECT Tags.file_id
        , Tags.asset_id
        , Tags.directory
        , COALESCE(Alias.canonical, Tags.device_make)
        , rtrim(Tags.device_model, ' ,/.')
        , CASE
            WHEN CAST(CAST(Tags.device_ident AS INTEGER) AS TEXT) = Tags.device_ident THEN
              CASE
                WHEN CAST(Tags.device_ident AS INTEGER) IN (SELECT v FROM BadNumbers) THEN NULL
                ELSE Tags.device_ident
              END
            WHEN typeof(Tags.device_ident) IS 'text' THEN
                CASE
                  WHEN lower(Tags.device_ident) IN (SELECT CAST(v AS TEXT) FROM BadNumbers)
                    OR lower(Tags.device_ident) IN (SELECT printf('%x', v) FROM BadNumbers)
                  THEN NULL
                  ELSE lower(Tags.device_ident)
                END
            ELSE NULL
          END
        , Tags.lens_make
        , Tags.lens_model
        , Tags.lens_ident
        FROM Tags LEFT OUTER JOIN Alias
        ON Alias.alias = lower(Tags.device_make);
    "#,
    )
    .bind::<Nullable<BigInt>, _>(file_id)
    .execute(conn)
    .wrap_err("error updating table AssetFileDevice")?;
    Ok(())
}

#[instrument(skip(conn), level = "trace")]
pub fn get_all_assets_geojson(conn: &mut DbConn) -> Result<String> {
    #[derive(Debug, Clone, QueryableByName)]
    #[diesel(check_for_backend(diesel::sqlite::Sqlite))]
    struct Row {
        #[diesel(sql_type = diesel::sql_types::Text)]
        pub point_features: String,
    }
    let geojson: Row = diesel::sql_query(
        r#"
    WITH point_features AS (
        SELECT json_object(
            'type', 'Feature',
            'geometry', json_object(
                'type', 'Point',
                'coordinates', json_array(AssetGeotag.gps_longitude * 1e-9, AssetGeotag.gps_latitude * 1e-9)
            ),
            'properties', json_object(
                'id', Asset.asset_id,
                'taken_date', Asset.taken_date
            )
        ) AS feature FROM Asset
        INNER JOIN AssetGeotag
        ON COALESCE(Asset.geotag_source_id, Asset.asset_id) = AssetGeotag.asset_id
        WHERE AssetGeotag.gps_latitude IS NOT NULL AND AssetGeotag.gps_longitude IS NOT NULL
        AND AssetGeotag.gps_source != 2
    ) 
    SELECT json_object('type', 'FeatureCollection', 'features', json_group_array(json(feature))) AS point_features FROM point_features;
        "#,
    ).get_result(conn)?;
    Ok(geojson.point_features)
}

#[instrument(skip(conn), level = "debug")]
pub fn merge_image_assets(conn: &mut DbConn) -> Result<()> {
    conn.immediate_transaction(|conn| {
        conn.batch_execute(include_str!("merge_assets.sql"))
            .wrap_err("error executing merge_assets query")
    })
}

#[instrument(skip(conn), level = "debug")]
pub fn detect_image_sequences(conn: &mut DbConn) -> Result<()> {
    conn.immediate_transaction(|conn| {
        conn.batch_execute(include_str!("detect_image_sequences.sql"))
            .wrap_err("error executing detect_image_sequence query")
    })
}

pub fn update_file_path(
    conn: &mut DbConn,
    file_id: FileId,
    asset_root_dir_id: AssetRootDirId,
    path_in_root: &Path,
) -> Result<()> {
    use schema::AssetFile;
    let directory = path_in_root
        .parent()
        .map(|p| p.to_string())
        .unwrap_or_default();
    let filename = path_in_root
        .file_name()
        .ok_or(eyre!("path must have a file component"))?
        .to_string();
    update(AssetFile::table.find(file_id.0))
        .set((
            AssetFile::root_dir_id.eq(asset_root_dir_id.0),
            AssetFile::directory.eq(directory),
            AssetFile::filename.eq(filename),
        ))
        .execute(conn)
        .wrap_err("error updating AssetFile path")?;
    Ok(())
}

pub fn get_video_mp4_rotation_metadata(conn: &mut DbConn, file_id: FileId) -> Result<Option<i32>> {
    #[derive(Copy, Clone, QueryableByName)]
    #[diesel(check_for_backend(diesel::sqlite::Sqlite))]
    struct Row {
        #[diesel(sql_type = diesel::sql_types::Integer)]
        pub rotation: i32,
    }
    let rotation: Option<Row> = diesel::sql_query(
        r#"
    WITH VideoStreams AS (
        SELECT json_each.value AS stream
        FROM AssetFile, VideoFile, json_each(json_extract(VideoFile.ffprobe_output, '$.streams'))
        WHERE AssetFile.file_id = VideoFile.file_id
            AND AssetFile.file_id = $1
            AND AssetFile.file_type = 'mp4'
            AND json_extract(stream, '$.codec_type') = 'video'
    )
    , SideData AS (
        SELECT json_each.value AS side_data FROM VideoStreams, json_each(json_extract(VideoStreams.stream, '$.side_data_list'))
    )
    SELECT json_extract(side_data, '$.rotation') AS rotation
    FROM SideData
    WHERE json_extract(side_data, '$.side_data_type') = 'Display Matrix';
        "#,
    )
    .bind::<diesel::sql_types::BigInt, _>(file_id.0)
    .get_result(conn)
    .optional()
    .wrap_err("Error querying VideoFile rotation metadata")?;
    Ok(rotation.map(|r| r.rotation))
}

pub fn get_assets_bounding_box(conn: &mut DbConn) -> Result<Option<GeoBbox>> {
    use diesel::dsl::{max, min};
    use schema::{Asset, AssetGeotag};
    let row: (Option<i64>, Option<i64>, Option<i64>, Option<i64>) = Asset::table
        .inner_join(join_asset_geotag())
        .filter(Asset::is_hidden.eq(0))
        .filter(
            AssetGeotag::gps_latitude
                .is_not_null()
                .and(AssetGeotag::gps_longitude.is_not_null())
                .and(AssetGeotag::gps_source.ne(GpsSource::ExifLooksInvalid)),
        )
        .select((
            min(AssetGeotag::gps_latitude),
            max(AssetGeotag::gps_latitude),
            min(AssetGeotag::gps_longitude),
            max(AssetGeotag::gps_longitude),
        ))
        .get_result(conn)
        .wrap_err("error querying Asset geotag bounds")?;
    match row {
        (Some(lat_min), Some(lat_max), Some(lon_min), Some(lon_max)) => Ok(Some(GeoBbox {
            lat_min: lat_min as f64 * 1e-9,
            lat_max: lat_max as f64 * 1e-9,
            lon_min: lon_min as f64 * 1e-9,
            lon_max: lon_max as f64 * 1e-9,
        })),
        (None, None, None, None) => Ok(None),
        columns => {
            tracing::error!(?columns);
            Err(eyre!(
                "illegal result row: min/max lat/lon must be all non-null or all null"
            ))
        }
    }
}

pub fn get_asset_webmercator_tiles(conn: &mut DbConn, zoom: u8) -> Result<Vec<(u32, u32)>> {
    #[derive(Copy, Clone, QueryableByName)]
    #[diesel(check_for_backend(diesel::sqlite::Sqlite))]
    struct Row {
        #[diesel(sql_type = diesel::sql_types::Integer)]
        pub grid_col: i32,
        #[diesel(sql_type = diesel::sql_types::Integer)]
        pub grid_row: i32,
    }
    let query = diesel::sql_query(
        r#"
           WITH Coords(lon, lat) AS (
               SELECT gps_lon_float, gps_lat_float
               FROM Asset INNER JOIN AssetGeotag
               ON COALESCE(Asset.geotag_source_id, Asset.asset_id) = AssetGeotag.asset_id
               WHERE gps_lon_float IS NOT NULL AND gps_lat_float IS NOT NULL
               AND AssetGeotag.gps_source != 2
               AND abs(gps_lat_float) < 85.051129
           ),
           InPoint(x, y, zoom) AS (
               SELECT
                   lon / 360.0,
                   0.5 - (ln(tan(pi() / 4.0 + lat * pi() / 360.0)) / (2.0 * pi())),
                   $1
               FROM Coords
           ),
           GridPos(grid_col, grid_row) AS (
               SELECT
                   CAST(
                       max(0.0, min(
                           floor((x + 0.5) * pow(2, zoom)),
                           pow(2, zoom) - 1
                       ))
                   AS INTEGER),
                   CAST(
                       max(0.0, min(
                           floor(y * pow(2, zoom)),
                           pow(2, zoom) - 1
                       ))
                   AS INTEGER)
               FROM InPoint
           )
           SELECT DISTINCT grid_col, grid_row
           FROM GridPos
           WHERE NOT EXISTS (
               SELECT * FROM map_tile_db.Tile t
               WHERE t.tile_z = $1 AND t.tile_x = grid_col AND t.tile_y = grid_row
           )
           ORDER BY grid_col, grid_row;
        "#,
    )
    .bind::<Integer, _>(i32::from(zoom));
    let rows: Vec<Row> = query
        .load(conn)
        .wrap_err("error querying for Asset tile coordinates")?;
    rows.into_iter()
        .map(|row| {
            Ok::<_, eyre::Error>((
                u32::try_from(row.grid_col).wrap_err("error converting to u32")?,
                u32::try_from(row.grid_row).wrap_err("error converting to u32")?,
            ))
        })
        .try_collect()
        .wrap_err("invalid tile coordinate result")
}

/// Add geotags to assets missing one by linking to assets likely taken at the same place and time.
/// Supply a non-empty list of AssetIds to consider only these (as both potential link sources and destinations).
/// Returns ids of all modified Assets
#[tracing::instrument(level = "debug", skip(conn))]
pub fn steal_missing_geotags(
    conn: &mut DbConn,
    changed_assets: &[AssetId],
) -> Result<Vec<AssetId>> {
    #[derive(Debug, Copy, Clone, QueryableByName)]
    #[diesel(check_for_backend(diesel::sqlite::Sqlite))]
    #[allow(dead_code)]
    struct Row {
        #[diesel(sql_type = diesel::sql_types::BigInt)]
        pub asset_id: i64,
        #[diesel(sql_type = diesel::sql_types::BigInt)]
        pub geotag_source_id: i64,
    }
    // prepare view containing Assets to work on
    conn.immediate_transaction(|conn| {
        if changed_assets.is_empty() {
            conn.batch_execute(
                r#"
                CREATE TEMP VIEW IncludeAllAssets(all_assets) AS VALUES (1);
                CREATE TEMP TABLE WorkingAssets(asset_id INTEGER PRIMARY KEY NOT NULL) STRICT;
            "#,
            )
            .wrap_err("error creating view")?;
        } else {
            conn.batch_execute(
                r#"
                CREATE TEMP VIEW IncludeAllAssets(all_assets) AS VALUES (0);
                CREATE TEMP TABLE WorkingAssets(asset_id INTEGER PRIMARY KEY NOT NULL) STRICT;
            "#,
            )
            .wrap_err("error creating view")?;
            let mut qb = SqliteQueryBuilder::new();
            qb.push_sql(
                r#"
                INSERT INTO WorkingAssets(asset_id) VALUES
             "#,
            );
            for _ in 0..changed_assets.len() - 1 {
                qb.push_sql("(");
                qb.push_bind_param();
                qb.push_sql("), ");
            }
            qb.push_sql("(");
            qb.push_bind_param();
            qb.push_sql(");");
            let mut query = diesel::sql_query(qb.finish()).into_boxed();
            for id in changed_assets {
                query = query.bind::<BigInt, _>(id);
            }
            query
                .execute(conn)
                .wrap_err("error inserting into temp table")?;
        };

        let changed: Vec<Row> = diesel::sql_query(include_str!("steal_geotags.sql"))
            .get_results(conn)
            .wrap_err("error running steal_missing_geotags query")?;
        tracing::trace!(?changed,);
        tracing::info!("Linked geotags for {} assets", changed.len());
        conn.batch_execute(
            r#"
            DROP TABLE WorkingAssets;
            DROP VIEW IncludeAllAssets;
        "#,
        )
        .wrap_err("error dropping temp tables")?;
        Ok::<_, eyre::Report>(
            changed
                .into_iter()
                .map(|row| AssetId(row.asset_id))
                .collect(),
        )
    })
}

#[tracing::instrument(level = "debug", skip(conn))]
pub fn set_asset_geotag(conn: &mut DbConn, asset_ids: &[AssetId], coords: GpsCoords) -> Result<()> {
    let coords = coords.to_fixed();
    let first_asset_id = asset_ids
        .first()
        .ok_or(eyre!("asset_ids must not be empty"))?;
    conn.immediate_transaction(|conn| {
        insert_into(AssetGeotagTbl::table)
            .values((
                AssetGeotagTbl::gps_latitude.eq(coords.lat),
                AssetGeotagTbl::gps_longitude.eq(coords.lon),
                AssetGeotagTbl::gps_source.eq(GpsSource::User),
                AssetGeotagTbl::asset_id.eq(first_asset_id),
            ))
            .on_conflict(AssetGeotagTbl::asset_id)
            .do_update()
            .set((
                AssetGeotagTbl::gps_latitude.eq(coords.lat),
                AssetGeotagTbl::gps_longitude.eq(coords.lon),
                AssetGeotagTbl::gps_source.eq(GpsSource::User),
                AssetGeotagTbl::asset_id.eq(first_asset_id),
            ))
            .execute(conn)
            .wrap_err("error inserting into table AssetGeotag")?;
        update(schema::Asset::table)
            .filter(schema::Asset::asset_id.eq_any(&asset_ids[1..]))
            .set((
                schema::Asset::geotag_source_id.eq(first_asset_id),
                schema::Asset::geotag_link_type.eq(GeotagLinkType::User),
            ))
            .execute(conn)
            .wrap_err("error updating table Asset")?;
        update(schema::Asset::table)
            .filter(schema::Asset::asset_id.eq(first_asset_id))
            .set((
                schema::Asset::geotag_source_id.eq::<Option<i64>>(None),
                schema::Asset::geotag_link_type.eq::<Option<GeotagLinkType>>(None),
            ))
            .execute(conn)
            .wrap_err("error updating table Asset")?;

        delete(AssetGeotagTbl::table)
            .filter(AssetGeotagTbl::asset_id.eq_any(&asset_ids[1..]))
            .execute(conn)
            .wrap_err("error deleting from table AssetGeotag")?;

        delete(AssetGeocode::table)
            .filter(AssetGeocode::asset_id.eq_any(asset_ids))
            .execute(conn)
            .wrap_err("error deleting from table AssetGeocode")?;
        Ok(())
    })
}

#[tracing::instrument(level = "debug", skip(conn))]
pub fn set_asset_geotag_link(
    conn: &mut DbConn,
    asset_ids: &[AssetId],
    link_to_id: AssetId,
) -> Result<()> {
    conn.immediate_transaction(|conn| {
        update(schema::Asset::table)
            .filter(
                schema::Asset::asset_id
                    .eq_any(asset_ids)
                    .or(schema::Asset::geotag_source_id.eq_any(asset_ids)),
            )
            .set((
                schema::Asset::geotag_source_id.eq(link_to_id),
                schema::Asset::geotag_link_type.eq(coalesce_int(
                    schema::Asset::geotag_link_type,
                    GeotagLinkType::User.as_sql::<Integer>(),
                )
                .nullable()),
            ))
            .execute(conn)
            .wrap_err("error updating table Asset")?;

        delete(AssetGeotagTbl::table)
            .filter(AssetGeotagTbl::asset_id.eq_any(asset_ids))
            .execute(conn)
            .wrap_err("error deleting from table AssetGeotag")?;

        delete(AssetGeocode::table)
            .filter(AssetGeocode::asset_id.eq_any(asset_ids))
            .execute(conn)
            .wrap_err("error deleting from table AssetGeocode")?;
        Ok(())
    })
}

#[tracing::instrument(level = "debug", skip(conn))]
pub fn delete_asset_geotag(conn: &mut DbConn, asset_ids: &[AssetId]) -> Result<()> {
    conn.immediate_transaction(|conn| {
        // TODO: get assets linking to this geotag and return them since they will be modified
        update(schema::Asset::table)
            .filter(
                schema::Asset::asset_id
                    .eq_any(asset_ids)
                    .or(schema::Asset::geotag_source_id.eq_any(asset_ids)),
            )
            .set((
                schema::Asset::geotag_link_type.eq::<Option<GeotagLinkType>>(None),
                schema::Asset::geotag_source_id.eq::<Option<AssetId>>(None),
            ))
            .execute(conn)
            .wrap_err("error updating table Asset")?;
        delete(AssetGeotagTbl::table)
            .filter(AssetGeotagTbl::asset_id.eq_any(asset_ids))
            .execute(conn)
            .wrap_err("error deleting from table AssetGeotag")?;
        delete(AssetGeocode::table)
            .filter(AssetGeocode::asset_id.eq_any(asset_ids))
            .execute(conn)
            .wrap_err("error deleting from table AssetGeocode")?;
        Ok::<_, eyre::Report>(())
    })
    .wrap_err("error deleting asset geotag")
}
