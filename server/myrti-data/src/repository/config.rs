use diesel::prelude::*;
use eyre::{Context, Result};
use tracing::instrument;

use super::schema_config;
use crate::{
    db::DbConn,
    model::{AssetRootDirId, DisableVideoTranscodingGlobId, config::DisableVideoTranscodingGlob},
    repository::db_entity::DbDisableVideoTranscodingGlob,
};

#[instrument(skip(conn), level = "debug")]
pub fn insert_acceptable_video_codec(conn: &mut DbConn, codec_name: &str) -> Result<()> {
    use schema_config::AcceptableVideoCodec;
    diesel::insert_into(AcceptableVideoCodec::table)
        .values(AcceptableVideoCodec::codec_name.eq(codec_name))
        .execute(conn)?;
    Ok(())
}

#[instrument(skip(conn), level = "debug")]
pub fn insert_acceptable_audio_codec(conn: &mut DbConn, codec_name: &str) -> Result<()> {
    use schema_config::AcceptableAudioCodec;
    diesel::insert_into(AcceptableAudioCodec::table)
        .values(AcceptableAudioCodec::codec_name.eq(codec_name))
        .execute(conn)?;
    Ok(())
}

pub fn set_acceptable_video_codecs(
    conn: &mut DbConn,
    codec_names: impl IntoIterator<Item = impl AsRef<str>>,
) -> Result<()> {
    use schema_config::AcceptableVideoCodec;
    conn.transaction(|conn| {
        diesel::delete(AcceptableVideoCodec::table).execute(conn)?;
        for codec_name in codec_names {
            diesel::insert_into(AcceptableVideoCodec::table)
                .values(AcceptableVideoCodec::codec_name.eq(codec_name.as_ref()))
                .execute(conn)?;
        }
        Ok::<_, eyre::Report>(())
    })
    .wrap_err("Error clearing and setting table AcceptableVideoCodec")?;
    Ok(())
}

pub fn set_acceptable_audio_codecs(
    conn: &mut DbConn,
    codec_names: impl IntoIterator<Item = impl AsRef<str>>,
) -> Result<()> {
    use schema_config::AcceptableAudioCodec;
    conn.transaction(|conn| {
        diesel::delete(AcceptableAudioCodec::table).execute(conn)?;
        for codec_name in codec_names {
            diesel::insert_into(AcceptableAudioCodec::table)
                .values(AcceptableAudioCodec::codec_name.eq(codec_name.as_ref()))
                .execute(conn)?;
        }
        Ok::<_, eyre::Report>(())
    })?;
    Ok(())
}

pub fn get_acceptable_video_codecs(conn: &mut DbConn) -> Result<Vec<String>> {
    use schema_config::AcceptableVideoCodec;
    AcceptableVideoCodec::table
        .select(AcceptableVideoCodec::codec_name)
        .load(conn)
        .wrap_err("error querying table AcceptableVideoCodec")
}

pub fn get_acceptable_audio_codecs(conn: &mut DbConn) -> Result<Vec<String>> {
    use schema_config::AcceptableAudioCodec;
    AcceptableAudioCodec::table
        .select(AcceptableAudioCodec::codec_name)
        .load(conn)
        .wrap_err("error querying table AcceptableAudioCodec")
}

impl From<DbDisableVideoTranscodingGlob> for DisableVideoTranscodingGlob {
    fn from(value: DbDisableVideoTranscodingGlob) -> Self {
        DisableVideoTranscodingGlob {
            id: value.glob_id.into(),
            root_dir_id: value.root_dir_id.map(AssetRootDirId::from),
            pattern: value.pattern,
            is_include: value.is_include != 0,
            kind: value.kind,
        }
    }
}

pub fn get_disable_video_ladder_glob(
    conn: &mut DbConn,
    id: DisableVideoTranscodingGlobId,
) -> Result<DisableVideoTranscodingGlob> {
    let row: DbDisableVideoTranscodingGlob = schema_config::DisableVideoTranscodingGlob::table
        .find(id.0)
        .get_result(conn)
        .wrap_err("error querying table DisableVideoTranscodingGlob")?;
    Ok(row.into())
}

pub fn get_disable_video_ladder_globs(
    conn: &mut DbConn,
) -> Result<Vec<DisableVideoTranscodingGlob>> {
    let rows: Vec<DbDisableVideoTranscodingGlob> =
        schema_config::DisableVideoTranscodingGlob::table
            .order_by(schema_config::DisableVideoTranscodingGlob::glob_id)
            .load(conn)
            .wrap_err("error querying table DisableVideoTranscodingGlob")?;
    Ok(rows
        .into_iter()
        .map(DisableVideoTranscodingGlob::from)
        .collect())
}

pub fn create_disable_video_ladder_glob(
    conn: &mut DbConn,
    glob: &DisableVideoTranscodingGlob,
) -> Result<DisableVideoTranscodingGlobId> {
    assert_eq!(glob.id.0, 0);
    use schema_config::DisableVideoTranscodingGlob as Table;
    let id: i64 = diesel::insert_into(Table::table)
        .values((
            Table::root_dir_id.eq(glob.root_dir_id.map(|id| id.0)),
            Table::pattern.eq(&glob.pattern),
            Table::is_include.eq(if glob.is_include { 1 } else { 0 }),
            Table::kind.eq(glob.kind),
        ))
        .returning(schema_config::DisableVideoTranscodingGlob::glob_id)
        .get_result(conn)
        .wrap_err("error inserting table DisableVideoTranscodingGlob")?;
    Ok(id.into())
}

pub fn update_disable_video_ladder_glob(
    conn: &mut DbConn,
    glob: &DisableVideoTranscodingGlob,
) -> Result<DisableVideoTranscodingGlob> {
    use schema_config::DisableVideoTranscodingGlob as Table;
    conn.immediate_transaction(|conn| {
        diesel::update(Table::table.find(glob.id.0))
            .set((
                Table::root_dir_id.eq(glob.root_dir_id.map(|id| id.0)),
                Table::pattern.eq(&glob.pattern),
                Table::is_include.eq(if glob.is_include { 1 } else { 0 }),
                Table::kind.eq(glob.kind),
            ))
            .execute(conn)
            .wrap_err("error updating row in table DisableVideoTranscodingGlob")?;

        let row: DbDisableVideoTranscodingGlob = Table::table
            .find(glob.id.0)
            .get_result(conn)
            .wrap_err("error querying table DisableVideoTranscodingGlob")?;
        Ok(row.into())
    })
}

pub fn delete_disable_video_ladder_glob(
    conn: &mut DbConn,
    id: DisableVideoTranscodingGlobId,
) -> Result<()> {
    diesel::delete(schema_config::DisableVideoTranscodingGlob::table.find(id.0))
        .execute(conn)
        .wrap_err("error deleting row in table DisableVideoTranscodingGlob")?;
    Ok(())
}
