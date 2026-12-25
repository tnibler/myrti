use camino::Utf8PathBuf as PathBuf;
use chrono::{DateTime, Utc};

use crate::model::DuplicateFileId;

use super::{AssetBase, AssetFile, AssetRootDirId, FileId, GpsCoordsFixed, Size, TimestampInfo};

pub use crate::repository::db_entity::{
    AssetType, GpsSource, IsOriginalStreamable, MirrorCorrection, RotationCorrection, ThumbnailType,
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Image {
    pub file_id: FileId,
    pub image_format_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Video {
    pub file_id: FileId,
    pub video_codec_name: String,
    pub video_bitrate: Option<i64>,
    pub audio_codec_name: Option<String>,
    pub original_streaming: Option<OriginalStreaming>,
    pub ghi_disabled: bool,
    pub max_iframe_interval: Option<i32>,
    pub frame_rate: Option<(i32, i32)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AssetSpe {
    Image(Image),
    Video(Video),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Asset {
    pub base: AssetBase,
    pub rep_file: AssetFile,
    pub sp: AssetSpe,
    pub geotag: Option<AssetGeotag>,
    pub geocode: Option<AssetLocation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AssetGeotag {
    pub gps_coords: Option<GpsCoordsFixed>,
    pub gps_source: GpsSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AssetLocation {
    pub country: String,
    pub state: Option<String>,
    pub city: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CreateAsset {
    pub base: CreateAssetBase,
    pub spe: CreateAssetSpe,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DuplicateFile {
    pub id: DuplicateFileId,
    pub file_id: FileId,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CreateAssetSpe {
    Image(CreateAssetImage),
    Video(CreateAssetVideo),
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct OriginalStreaming {
    pub is_streamable: IsOriginalStreamable,
    pub is_done: bool,
}

impl IsOriginalStreamable {
    pub const fn includes_video(&self) -> bool {
        match self {
            Self::VideoOnly | Self::VideoAudio => true,
            Self::AudioOnly | Self::None => false,
        }
    }
    pub const fn includes_audio(&self) -> bool {
        match self {
            Self::AudioOnly | Self::VideoAudio => true,
            Self::VideoOnly | Self::None => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CreateAssetBase {
    pub root_dir_id: AssetRootDirId,
    pub file_type: String,
    pub file_path: PathBuf,
    pub taken_date: DateTime<Utc>,
    pub timestamp_info: TimestampInfo,
    pub size: Size,
    pub is_hidden: bool,
    pub rotation_correction: RotationCorrection,
    /// Seahash of the file, if already computed
    pub hash: Option<u64>,
    /// JSON output of exiftool
    pub exiftool_output_g0: String,
    pub exiftool_output_g1: String,
    pub gps_coordinates: Option<GpsCoordsFixed>,
    pub gps_source: GpsSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CreateAssetImage {
    pub image_format_name: String,
}

#[derive(Clone, Eq, PartialEq, Hash, Default)]
pub struct FFProbeOutput(pub Vec<u8>);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CreateAssetVideo {
    pub ffprobe_output: FFProbeOutput,
    pub video_codec_name: String,
    pub video_bitrate: Option<i64>,
    pub video_duration_ms: Option<i64>,
    pub audio_codec_name: Option<String>,
    pub max_iframe_interval: Option<i32>,
    pub frame_rate: Option<(i32, i32)>,
}

impl From<Vec<u8>> for FFProbeOutput {
    fn from(value: Vec<u8>) -> Self {
        Self(value)
    }
}

impl std::fmt::Debug for FFProbeOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "({}B)", self.0.len())
    }
}
