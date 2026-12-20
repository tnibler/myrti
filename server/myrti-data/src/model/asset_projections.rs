use camino::Utf8PathBuf as PathBuf;
use serde::Serialize;

use crate::model::FileId;

use super::AssetId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AssetThumbnails {
    pub id: AssetId,
    pub has_thumb_large_orig: bool,
    pub has_thumb_small_square: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AssetPathOnDisk {
    pub file_id: FileId,
    pub asset_root_path: PathBuf,
    pub path_in_asset_root: PathBuf,
    pub filename: String,
}

impl AssetPathOnDisk {
    pub fn path_on_disk(&self) -> PathBuf {
        self.asset_root_path
            .join(&self.path_in_asset_root.join(&self.filename))
    }
}
