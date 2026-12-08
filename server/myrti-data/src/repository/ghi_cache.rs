use diesel::prelude::*;
use eyre::{Context, Result, eyre};

use super::schema;
use crate::db::DbConn;
use crate::model::FileId;

#[derive(Insertable)]
#[diesel(table_name = schema::DashSegmentCache)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
struct InsertSegmentRow<'a> {
    file_id: i64,
    file_name: &'a str,
    status: i32,
}

#[tracing::instrument(level = "trace", skip(conn))]
pub fn insert_pending_segment(conn: &mut DbConn, file_id: FileId, file_name: &str) -> Result<()> {
    use schema::DashSegmentCache;
    conn.immediate_transaction(|conn| {
        diesel::insert_or_ignore_into(DashSegmentCache::table)
            .values(InsertSegmentRow {
                file_id: file_id.0,
                file_name,
                status: 0,
            })
            .execute(conn)
            .wrap_err("error inserting into table DashSegmentCache")?;
        diesel::update(DashSegmentCache::table)
            .filter(
                DashSegmentCache::file_id
                    .eq(file_id.0)
                    .and(DashSegmentCache::file_name.eq(file_name)),
            )
            .set((
                DashSegmentCache::status.eq(0),
                DashSegmentCache::size.eq(None::<i64>),
            ))
            .execute(conn)
            .wrap_err("error updating able DashSegmentCache")?;
        Ok(())
    })
}

#[tracing::instrument(level = "trace", skip(conn))]
pub fn finalize_segment(
    conn: &mut DbConn,
    file_id: FileId,
    file_name: &str,
    size: i64,
) -> Result<()> {
    use schema::DashSegmentCache;
    conn.immediate_transaction(|conn| {
        let n_affected = diesel::update(DashSegmentCache::table)
            .filter(
                DashSegmentCache::file_id
                    .eq(file_id.0)
                    .and(DashSegmentCache::file_name.eq(file_name)),
            )
            .set((
                DashSegmentCache::status.eq(1),
                DashSegmentCache::size.eq(size),
            ))
            .execute(conn)?;
        if n_affected != 1 {
            return Err(eyre!(
                "error finalizing DashSegmentCache row: expected 1 modified row but got {}",
                n_affected
            ));
        }
        Ok(())
    })
}

/// returns true if a row for this cache file existed
pub fn update_accessed_time(conn: &mut DbConn, file_id: FileId, file_name: &str) -> Result<bool> {
    use schema::DashSegmentCache;
    conn.immediate_transaction(|conn| {
        let n_affected = diesel::update(DashSegmentCache::table)
            .filter(
                DashSegmentCache::file_id
                    .eq(file_id.0)
                    .and(DashSegmentCache::file_name.eq(file_name)),
            )
            // trigger will set it to the current timestamp
            .set((DashSegmentCache::accessed_at.eq(1),))
            .execute(conn)?;
        Ok(n_affected == 1)
    })
}

pub fn have_finalized_segment(conn: &mut DbConn, file_id: FileId, file_name: &str) -> Result<bool> {
    use schema::DashSegmentCache;
    Ok(DashSegmentCache::table
        .filter(
            DashSegmentCache::file_id
                .eq(file_id.0)
                .and(DashSegmentCache::file_name.eq(file_name))
                .and(DashSegmentCache::status.eq(1)),
        )
        .select(DashSegmentCache::file_id)
        .first::<i64>(conn)
        .optional()
        .wrap_err("error querying table DashSegmentCache")?
        .is_some())
}
