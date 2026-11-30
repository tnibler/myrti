use crate::model::{AssetRootDirId, DisableVideoTranscodingGlobId};

pub use crate::repository::db_entity::DisableVideoTranscoding;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisableVideoTranscodingGlob {
    pub id: DisableVideoTranscodingGlobId,
    pub root_dir_id: Option<AssetRootDirId>,
    pub pattern: String,
    pub is_include: bool,
    pub kind: DisableVideoTranscoding
}
