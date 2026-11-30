use diesel::prelude::*;
use diesel::types::Enum;

use crate::repository::schema_config;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Enum)]
#[diesel(sql_type = diesel::sql_types::Integer)]
pub enum DisableVideoTranscoding {
    QualityLadder = 0,
    AllTranscoding = 1,
}

#[derive(Debug, Clone, Queryable, Selectable, Insertable)]
#[diesel(table_name = schema_config::DisableVideoTranscodingGlob)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct DbDisableVideoTranscodingGlob {
    pub glob_id: i64,
    pub root_dir_id: Option<i64>,
    pub pattern: String,
    pub is_include: i32,
    pub kind: DisableVideoTranscoding,
}
