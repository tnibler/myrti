use axum::{
    Json, Router,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use myrti_data::{interact, repository};
use serde::Serialize;
use utoipa::ToSchema;

use crate::{app_state::SharedState, http_error::ApiResult, routes::timeline::GeoBbox};

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/", get(get_map_info))
        .route("/assetPoints", get(get_all_assets_geojson))
        .route("/tiles/{z}/{x}/{y}", get(get_tile_data))
        .route("/tiles", get(get_tilejson))
}

#[derive(Debug, Clone, Serialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct MapInfo {
    pub map_available: bool,
    pub asset_bounds: Option<GeoBbox>,
}

async fn get_tilejson(State(app_state): State<SharedState>) -> ApiResult<Response> {
    let tilejson = app_state.map_tiles.get_tilejson().await?;
    let headers = [
        (header::CONTENT_TYPE, "application/json"),
        (header::CACHE_CONTROL, "public, max-age=31536000"),
    ];
    Ok((headers, tilejson).into_response())
}

async fn get_tile_data(
    Path((z, x, y)): Path<(u32, u32, u32)>,
    State(app_state): State<SharedState>,
) -> Response {
    let data = app_state.map_tiles.get_tile(z, x, y).await.unwrap();
    let headers = [(header::CACHE_CONTROL, "public, max-age=31536000")];
    match data {
        None => StatusCode::NOT_FOUND.into_response(),
        Some(data) => (headers, data).into_response(),
    }
}

#[utoipa::path(get, path = "/api/map", responses((status=200, body=MapInfo)))]
async fn get_map_info(State(app_state): State<SharedState>) -> ApiResult<Json<MapInfo>> {
    let map_available = true;
    let conn = app_state.pool.get().await?;
    let asset_bounds = interact!(conn, repository::asset::get_assets_bounding_box).await??;
    Ok(Json(MapInfo {
        map_available,
        asset_bounds: asset_bounds.map(|bbox| bbox.into()),
    }))
}

#[utoipa::path(get, path = "/api/map/assetPoints", responses((status=200, body=String)))]
async fn get_all_assets_geojson(State(app_state): State<SharedState>) -> ApiResult<Response> {
    let conn = app_state.pool.get().await?;
    let geojson = interact!(conn, repository::asset::get_all_assets_geojson).await??;
    let headers = [(header::CONTENT_TYPE, "application/geo+json")];
    Ok((headers, geojson).into_response())
}
