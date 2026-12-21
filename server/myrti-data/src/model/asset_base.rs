use std::{fmt::Display, str::FromStr};

use camino::Utf8PathBuf as PathBuf;
use chrono::{DateTime, FixedOffset, Utc};
use eyre::eyre;
use serde::Serialize;

use crate::{
    model::{AssetSeriesId, FileId, MirrorCorrection, RotationCorrection},
    repository::db_entity::GeotagLinkType,
};

use super::{AssetId, AssetRootDirId, AssetType};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AssetFile {
    pub id: FileId,
    pub ty: AssetType,
    pub root_dir_id: AssetRootDirId,
    pub file_type: String,
    pub directory: PathBuf,
    pub filename: String,
    pub added_at: DateTime<Utc>,
    pub verified_at: DateTime<Utc>,
    pub deleted_on_disk: bool,
    pub size: Size,
    pub rotation_correction: RotationCorrection,
    pub mirror_correction: MirrorCorrection,
    /// Seahash of the file, if already computed
    pub hash: Option<u64>,
    pub thumbhash: Option<String>,
}

impl AssetFile {
    pub fn file_path(&self) -> PathBuf {
        self.directory.join(&self.filename)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AssetBase {
    pub id: AssetId,
    pub rep_file_id: FileId,
    pub ty: AssetType,
    pub is_hidden: bool,
    pub taken_date: DateTime<Utc>,
    pub timestamp_info: TimestampInfo,
    pub geotag_source_id: Option<AssetId>,
    pub geotag_link_type: Option<GeotagLinkType>,
    pub in_series: Option<InSeries>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct InSeries {
    pub series_id: AssetSeriesId,
    pub is_selection: bool,
}

/// Origin and reliability of the timezone for an asset's original creation date
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TimestampInfo {
    /// Asset metadata contained timezone information
    TzCertain(FixedOffset),
    /// Asset metadata contained UTC timestamp with no timezone information
    UtcCertain,
    /// Timezone was specified by the user
    TzSetByUser(FixedOffset),
    /// Timezone was inferred from location tags
    TzInferredLocation(FixedOffset),
    /// Asset metadata contained local date and time with no timezone info,
    /// so it was assumed to be the local timezone of this system
    TzGuessedLocal(FixedOffset),
    /// No timestamp in asset metadata, the timestamp is made up
    NoTimestamp,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Hash)]
pub struct Size {
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThumbnailFormat {
    Webp,
    Avif,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GpsCoordsFixed {
    /// multiplied by 1e9
    pub lat: i64,
    /// multiplied by 1e9
    pub lon: i64,
}

impl GpsCoordsFixed {
    pub const fn to_f64(&self) -> GpsCoords {
        GpsCoords {
            lat: self.lat as f64 * 1e-9,
            lon: self.lon as f64 * 1e-9,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpsCoords {
    pub lat: f64,
    pub lon: f64,
}

impl GpsCoords {
    pub const fn to_fixed(&self) -> GpsCoordsFixed {
        GpsCoordsFixed {
            lat: (self.lat * 1e9) as i64,
            lon: (self.lon * 1e9) as i64,
        }
    }
}

impl AssetBase {
    pub fn taken_date_local(&self) -> DateTime<FixedOffset> {
        match self.timestamp_info {
            TimestampInfo::NoTimestamp => self.taken_date.into(),
            TimestampInfo::UtcCertain => self.taken_date.into(),
            TimestampInfo::TzCertain(tz)
            | TimestampInfo::TzSetByUser(tz)
            | TimestampInfo::TzInferredLocation(tz)
            | TimestampInfo::TzGuessedLocal(tz) => self.taken_date.with_timezone(&tz),
        }
    }
}

impl FromStr for ThumbnailFormat {
    type Err = eyre::Report;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "webp" => Ok(ThumbnailFormat::Webp),
            "avif" => Ok(ThumbnailFormat::Avif),
            other => Err(eyre!("Can't parse unkown thumbnail format: {}", other)),
        }
    }
}

impl Display for ThumbnailFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                ThumbnailFormat::Avif => "avif",
                ThumbnailFormat::Webp => "webp",
            }
        )
    }
}
