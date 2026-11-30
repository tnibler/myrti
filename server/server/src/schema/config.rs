use myrti_data::model;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::schema::DisableVideoTranscodingGlobId;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum DisableVideoTranscoding {
    QualityLadder,
    AllTranscoding,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DisableVideoTranscodingGlob {
    pub id: DisableVideoTranscodingGlobId,
    pub pattern: String,
    pub is_include: bool,
    pub kind: DisableVideoTranscoding,
}

impl From<model::config::DisableVideoTranscoding> for DisableVideoTranscoding {
    fn from(value: model::config::DisableVideoTranscoding) -> Self {
        match value {
            model::config::DisableVideoTranscoding::QualityLadder => {
                DisableVideoTranscoding::QualityLadder
            }
            model::config::DisableVideoTranscoding::AllTranscoding => {
                DisableVideoTranscoding::AllTranscoding
            }
        }
    }
}

impl From<DisableVideoTranscoding> for model::config::DisableVideoTranscoding {
    fn from(value: DisableVideoTranscoding) -> Self {
        match value {
            DisableVideoTranscoding::QualityLadder => {
                model::config::DisableVideoTranscoding::QualityLadder
            }
            DisableVideoTranscoding::AllTranscoding => {
                model::config::DisableVideoTranscoding::AllTranscoding
            }
        }
    }
}
