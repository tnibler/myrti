use diesel::{dsl::{json, json_extract_string}, prelude::*, sql_types::Text};
use eyre::{Context, Result};

use crate::db::DbConn;

#[allow(non_snake_case)]
mod schema;

pub fn insert_tile(conn: &mut DbConn, z: u8, x: u32, y: u32, data: &[u8]) -> Result<()> {
    use schema::{TileData, TileRef};
    let hash = fasthash::sea::hash64(data).cast_signed();
    conn.immediate_transaction(|conn| {
        diesel::insert_or_ignore_into(TileData::table)
            .values((
                TileData::tile_data_id.eq(hash),
                TileData::tile_data.eq(data),
            ))
            .execute(conn)
            .wrap_err("error inserting into table TileData")?;
        diesel::insert_into(TileRef::table)
            .values((
                TileRef::tile_z.eq(i64::from(z)),
                TileRef::tile_x.eq(i64::from(x)),
                TileRef::tile_y.eq(i64::from(y)),
                TileRef::tile_data_id.eq(hash),
            ))
            .execute(conn)
            .wrap_err("error inserting into table TileRef")?;
        Ok(())
    })
}

pub fn have_tile(conn: &mut DbConn, z: u8, x: u32, y: u32) -> Result<bool> {
    use schema::TileRef;
    let result: Option<i64> = TileRef::table
        .filter(
            TileRef::tile_z
                .eq(i64::from(z))
                .and(TileRef::tile_x.eq(i64::from(x)))
                .and(TileRef::tile_y.eq(i64::from(y))),
        )
        .select(TileRef::tile_data_id)
        .get_result(conn)
        .optional()
        .wrap_err("error querying table TileRef")?;
    Ok(result.is_some())
}

pub fn get_tile_data(conn: &mut DbConn, z: u32, x: u32, y: u32) -> Result<Option<Vec<u8>>> {
    use schema::Tile;
    let result: Option<Vec<u8>> = Tile::table
        .filter(
            Tile::tile_z
                .eq(i64::from(z))
                .and(Tile::tile_x.eq(i64::from(x)))
                .and(Tile::tile_y.eq(i64::from(y))),
        )
        .select(Tile::tile_data)
        .get_result(conn)
        .optional()
        .wrap_err("error querying table Tile")?;
    Ok(result)
}

pub fn insert_metadata(conn: &mut DbConn, tile_json: &str) -> Result<()> {
    use schema::Metadata;
    diesel::dsl::insert_or_ignore_into(Metadata::table)
        .values((
            Metadata::key.eq("vector_layers"),
            Metadata::value.eq(json_extract_string(
                json::<Text, _>(tile_json),
                "$.vector_layers",
            )),
        ))
        .execute(conn)
        .wrap_err("error inserting json metadata")?;
    Ok(())
}

pub fn get_tilejson(conn: &mut DbConn) -> Result<String> {
    let query = diesel::sql_query(
        r#"
        SELECT json_insert(
            json_group_object(key, json(value))
            , '$.tilejson', '3.0.0'
            , '$.tiles', json_array('/api/map/tiles/{z}/{x}/{y}')
        )
        AS tilejson
        FROM Metadata;
        "#,
    );
    #[derive(QueryableByName)]
    struct Row {
        #[diesel(sql_type = diesel::sql_types::Text)]
        pub tilejson: String,
    }
    let result: Row = query
        .get_result(conn)
        .wrap_err("error querying for tilejson")?;
    Ok(result.tilejson)
}

