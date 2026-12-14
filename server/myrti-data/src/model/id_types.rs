use serde::Serialize;
use std::fmt::Display;

macro_rules! impl_id {
    ($ident:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Copy, Hash, Serialize)]
        pub struct $ident(pub i64);

        impl From<i64> for $ident {
            fn from(value: i64) -> Self {
                $ident(value)
            }
        }

        impl Display for $ident {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_fmt(format_args!("{}", self.0))
            }
        }
    };
}

impl_id!(AssetId);
impl_id!(AssetRootDirId);
impl_id!(AssetThumbnailId);
impl_id!(AlbumId);
impl_id!(AlbumItemId);
impl_id!(DataDirId);
impl_id!(DuplicateFileId);
impl_id!(AlbumThumbnailId);
impl_id!(FileId);
impl_id!(VideoRepresentationId);
impl_id!(AudioRepresentationId);
impl_id!(ImageRepresentationId);
impl_id!(TimelineGroupItemId);
impl_id!(TimelineGroupId);
impl_id!(TimelineSectionId);
impl_id!(AssetSeriesId);
impl_id!(RevGeocodeResultId);

impl_id!(DisableVideoTranscodingGlobId);
