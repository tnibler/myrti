use diesel::{
    dsl::{exists, not},
    insert_into,
    prelude::*,
    sql_types::Bool,
    sqlite::Sqlite,
};
use eyre::{Context, Result};

use crate::{
    db::DbConn, model::{AssetId, GpsCoords, GpsCoordsFixed, GpsSource, RevGeocodeResultId}, repository::{
        asset::join_asset_geotag, schema::{self, RevGeocodeIndex}, timeline::GeoBbox,
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedGeocodeResult {
    pub id: RevGeocodeResultId,
    pub provider: String,
    pub is_error: bool,
    pub json_data: String,
}

pub fn get_requests_around_point(
    conn: &mut DbConn,
    coords: GpsCoords,
) -> Result<Option<CachedGeocodeResult>> {
    let request_bbox = bbox_around_point(coords, REQUEST_BBOX_MARGIN);
    get_requests_overlapping_bbox(conn, &request_bbox)
}

#[tracing::instrument(level = "trace", skip(conn))]
pub fn get_requests_overlapping_bbox(
    conn: &mut DbConn,
    bbox: &GeoBbox,
) -> Result<Option<CachedGeocodeResult>> {
    use schema::{RevGeocodeIndex, RevGeocodeResult};
    #[derive(Debug, Clone, Selectable, Queryable)]
    #[diesel(table_name = schema::RevGeocodeResult)]
    #[diesel(check_for_backend(Sqlite))]
    struct Row {
        pub result_id: i64,
        pub provider: String,
        pub response: String,
        pub is_error: i32,
    }
    let row = RevGeocodeIndex::table
        .filter(bbox_overlap(bbox))
        .inner_join(RevGeocodeResult::table)
        .select(Row::as_select())
        .get_result(conn)
        .optional()
        .wrap_err("error querying table RevGeocodeIndex")?;
    Ok(row.map(|row| CachedGeocodeResult {
        id: row.result_id.into(),
        provider: row.provider,
        json_data: row.response,
        is_error: row.is_error != 0,
    }))
}

pub struct InsertGeocodeResult {
    pub provider: String,
    pub request_coords: GpsCoords,
    pub request_data: Option<Vec<u8>>,
    pub response: String,
    pub result_bbox: Option<GeoBbox>,
}

const REQUEST_BBOX_MARGIN: f64 = 30.0;

#[tracing::instrument(level = "debug", skip_all)]
pub fn insert_result(
    conn: &mut DbConn,
    insert: &InsertGeocodeResult,
) -> Result<RevGeocodeResultId> {
    use schema::{RevGeocodeIndex, RevGeocodeResult};
    let request_bbox = bbox_around_point(insert.request_coords, REQUEST_BBOX_MARGIN);
    conn.immediate_transaction(|conn| {
        let id: i64 = diesel::dsl::insert_into(RevGeocodeResult::table)
            .values((
                RevGeocodeResult::provider.eq(&insert.provider),
                RevGeocodeResult::request_lat.eq(insert.request_coords.lat),
                RevGeocodeResult::request_lon.eq(insert.request_coords.lon),
                RevGeocodeResult::response.eq(&insert.response),
                RevGeocodeResult::lat_min.eq(insert.result_bbox.as_ref().map(|bbox| bbox.lat_min)),
                RevGeocodeResult::lon_min.eq(insert.result_bbox.as_ref().map(|bbox| bbox.lon_min)),
                RevGeocodeResult::lat_max.eq(insert.result_bbox.as_ref().map(|bbox| bbox.lat_max)),
                RevGeocodeResult::lon_max.eq(insert.result_bbox.as_ref().map(|bbox| bbox.lon_max)),
                RevGeocodeResult::is_error.eq(insert.result_bbox.as_ref().map(|_| 0).unwrap_or(1)),
            ))
            .returning(RevGeocodeResult::result_id)
            .get_result(conn)
            .wrap_err("error inserting into table RevGeocodeResult")?;
        diesel::dsl::insert_into(RevGeocodeIndex::table)
            .values((
                RevGeocodeIndex::result_id.eq(id),
                RevGeocodeIndex::request_lat_min.eq(request_bbox.lat_min),
                RevGeocodeIndex::request_lon_min.eq(request_bbox.lon_min),
                RevGeocodeIndex::request_lat_max.eq(request_bbox.lat_max),
                RevGeocodeIndex::request_lon_max.eq(request_bbox.lon_max),
            ))
            .execute(conn)
            .wrap_err("error inserting into table RevGeocodeIndex")?;
        Ok(RevGeocodeResultId(id))
    })
}

pub fn get_assets_without_rev_geocode(
    conn: &mut DbConn,
    limit: i64,
) -> Result<Vec<(AssetId, GpsCoords)>> {
    use schema::{Asset, AssetGeocode, AssetGeotag};
    let rows: Vec<(i64, i64, i64)> = Asset::table
        .inner_join(join_asset_geotag())
        .filter(AssetGeotag::gps_source.ne(GpsSource::ExifLooksInvalid))
        .filter(
            AssetGeotag::gps_latitude
                .is_not_null()
                .and(AssetGeotag::gps_longitude.is_not_null())
                .and(not(exists(
                    AssetGeocode::table.filter(AssetGeocode::asset_id.eq(Asset::asset_id)),
                ))),
        )
        .select((
            Asset::asset_id,
            AssetGeotag::gps_latitude.assume_not_null(),
            AssetGeotag::gps_longitude.assume_not_null(),
        ))
        .limit(limit)
        .load(conn)
        .wrap_err("error querying table Asset")?;
    Ok(rows
        .into_iter()
        .map(|(id, lat, lon)| (id.into(), GpsCoordsFixed { lat, lon }.as_f64()))
        .collect())
}

pub fn insert_asset_rev_geocode(
    conn: &mut DbConn,
    asset_id: AssetId,
    result_id: RevGeocodeResultId,
) -> Result<()> {
    use schema::AssetGeocode;
    insert_into(AssetGeocode::table)
        .values((
            AssetGeocode::asset_id.eq(asset_id.0),
            AssetGeocode::geocode_result_id.eq(result_id.0),
        ))
        .execute(conn)
        .wrap_err("error inserting into table AssetGeocode")?;
    Ok(())
}

fn bbox_overlap<QS>(bbox: &GeoBbox) -> Box<dyn BoxableExpression<QS, Sqlite, SqlType = Bool>>
where
    QS: QuerySource,
    schema::RevGeocodeIndex::columns::request_lat_min: SelectableExpression<QS>,
    schema::RevGeocodeIndex::columns::request_lat_max: SelectableExpression<QS>,
    schema::RevGeocodeIndex::columns::request_lon_min: SelectableExpression<QS>,
    schema::RevGeocodeIndex::columns::request_lon_max: SelectableExpression<QS>,
{
    let lat_overlap = RevGeocodeIndex::request_lat_min
        .le::<f64>(bbox.lat_max)
        .and(RevGeocodeIndex::request_lat_max.ge::<f64>(bbox.lat_min));
    if bbox.lon_min <= bbox.lon_max {
        Box::new(
            RevGeocodeIndex::request_lon_min
                .le(RevGeocodeIndex::request_lon_max)
                .and(
                    RevGeocodeIndex::request_lon_min
                        .le::<f64>(bbox.lon_max)
                        .and(RevGeocodeIndex::request_lon_max.ge::<f64>(bbox.lon_min)),
                )
                .or(RevGeocodeIndex::request_lon_min
                    .gt(RevGeocodeIndex::request_lon_max)
                    .and(
                        RevGeocodeIndex::request_lon_min
                            .le::<f64>(bbox.lon_min)
                            .or(RevGeocodeIndex::request_lon_max.ge::<f64>(bbox.lon_max)),
                    ))
                .and(lat_overlap),
        )
    } else {
        // query box crosses antimeridian
        Box::new(
            RevGeocodeIndex::request_lon_min
                .le(RevGeocodeIndex::request_lon_max)
                .and(
                    // regular overlap
                    RevGeocodeIndex::request_lon_min
                        .le::<f64>(bbox.lon_max)
                        .or(RevGeocodeIndex::request_lon_max.ge::<f64>(bbox.lon_min)),
                )
                .or(
                    // both boxes wrap and both contain at least the antimeridian
                    RevGeocodeIndex::request_lon_min.gt(RevGeocodeIndex::request_lon_max),
                )
                .and(lat_overlap),
        )
    }
}

pub fn bbox_around_point(GpsCoords { lat, lon }: GpsCoords, meters: f64) -> GeoBbox {
    const EARTH_RADIUS_M: f64 = 6_371_000.0;
    let lat_delta = (meters / EARTH_RADIUS_M).to_degrees();
    let lon_delta = (meters / (EARTH_RADIUS_M * lat.to_radians().cos())).to_degrees();

    GeoBbox {
        lat_min: (lat - lat_delta).max(-90.0),
        lat_max: (lat + lat_delta).min(90.0),
        lon_min: (lon - lon_delta + 180.0).rem_euclid(360.0) - 180.0,
        lon_max: (lon + lon_delta + 180.0).rem_euclid(360.0) - 180.0,
    }
}
