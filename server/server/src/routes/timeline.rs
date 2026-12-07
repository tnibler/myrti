use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use eyre::{Context, Result, eyre};
use serde::{Deserialize, Serialize};
use tracing::instrument;
use utoipa::{IntoParams, ToSchema};

use myrti_data::{
    db::PooledDbConn,
    repository::timeline::{AssetsInTimeline, TimelineSegmentType},
};
use myrti_data::{interact, model, repository};

use crate::{
    app_state::SharedState,
    asset_queries::make_api_asset,
    http_error::{ApiResult, HttpErrorExt},
    schema::{AssetId, AssetSeriesId, TimelineGroupId, TimelineSectionId, asset::AssetWithSpe},
};

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/rebuild", post(rebuild_timeline))
        .route("/sections", get(get_timeline_sections))
        .route("/sections/{id}", get(get_timeline_segments))
        .nest(
            "/mapBbox",
            Router::new()
                .route("/sections", get(get_sections_in_geo_bbox))
                .route("/sections/{id}", get(get_segments_in_geo_bbox)),
        )
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelineSegmentsWithId {
    pub section_id: TimelineSectionId,
    pub segments: Vec<TimelineSegment>,
}

#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelineSectionsResponse {
    pub sections: Vec<TimelineSection>,
    pub months_summary: Vec<Vec<TimelineMonthSlice>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initial_asset_section: Option<TimelineSegmentsWithId>,
}

#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelineSection {
    pub id: TimelineSectionId,
    pub num_assets: i32,
    pub total_normalized_width: f64,
    pub digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelineMonthSlice {
    pub year: i32,
    pub month: i32,
    pub num_assets: i64,
    pub total_normalized_width: f64,
}

#[utoipa::path(
    post,
    path = "/api/timeline/rebuild",
    responses(
        (status = 200)
    )
)]
#[instrument(skip(app_state))]
pub async fn rebuild_timeline(State(app_state): State<SharedState>) -> ApiResult<()> {
    let conn = app_state.pool.get().await?;
    interact!(conn, move |conn| {
        repository::timeline::rebuild_timeline_full(conn)
    })
    .await??;
    Ok(())
}

#[derive(Debug, Clone, Deserialize, ToSchema, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct GetSectionsQuery {
    pub initial_asset_id: Option<AssetId>,
}

#[utoipa::path(
    get,
    path = "/api/timeline/sections",
    params(
        ("initialAssetId" = Option<AssetId>, Query,),
    ),
    responses(
        (status = 200, body=TimelineSectionsResponse)
    ),
)]
#[instrument(level = "debug", skip(app_state))]
pub async fn get_timeline_sections(
    Query(query): Query<GetSectionsQuery>,
    State(app_state): State<SharedState>,
) -> ApiResult<Json<TimelineSectionsResponse>> {
    let conn = app_state.pool.get().await?;
    let sections: Vec<TimelineSection> = interact!(conn, move |conn| {
        repository::timeline::get_sections(conn)
    })
    .await??
    .into_iter()
    .map(|section| TimelineSection {
        id: TimelineSectionId(section.id.0.to_string()),
        num_assets: section.num_assets,
        total_normalized_width: section.total_normalized_width,
        digest: format!("{:x}", section.digest),
    })
    .collect();
    let section_months: Vec<Vec<TimelineMonthSlice>> =
        interact!(conn, move |conn| { repository::timeline::get_months(conn) })
            .await??
            .into_iter()
            .map(|month| {
                (
                    month.section_idx,
                    TimelineMonthSlice {
                        year: month.year,
                        month: month.month,
                        num_assets: month.num_assets,
                        total_normalized_width: month.total_normalized_width,
                    },
                )
            })
            .fold(
                (-1, Vec::new()),
                |(last_section_idx, mut acc): (i64, Vec<Vec<TimelineMonthSlice>>),
                 (section_idx, month_slice): (i64, TimelineMonthSlice)| {
                    if let Some(last) = acc.last_mut()
                        && last_section_idx == section_idx
                    {
                        last.push(month_slice);
                    } else {
                        acc.push(Vec::from([month_slice]));
                    }
                    (section_idx, acc)
                },
            )
            .1;
    let initial_asset_section = if let Some(asset_id) = query.initial_asset_id {
        let asset_id: model::AssetId = asset_id.try_into().wrap_err("invalid initialAssetId")?;
        let section_id = interact!(conn, move |conn| {
            repository::timeline::get_section_containing_asset(conn, asset_id)
        })
        .await??;
        if let Some(section_id) = section_id {
            let segments = build_segments_in_section(&conn, section_id).await?;
            Some(TimelineSegmentsWithId {
                section_id: section_id.into(),
                segments,
            })
        } else {
            tracing::debug!("no timeline section containing requested asset found");
            None
        }
    } else {
        None
    };
    Ok(Json(TimelineSectionsResponse {
        sections,
        months_summary: section_months,
        initial_asset_section,
    }))
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum SegmentType {
    DateRange {
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    },
    UserGroup {
        id: TimelineGroupId,
        name: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelineSegment {
    #[serde(rename = "segment")]
    #[serde(flatten)]
    pub segment: SegmentType,
    pub sort_date: DateTime<Utc>,
    pub items: Vec<TimelineItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", tag = "itemType")]
pub enum TimelineItem {
    Asset(AssetWithSpe),
    #[serde(rename_all = "camelCase")]
    AssetSeries {
        series_id: AssetSeriesId,
        /// assets[0] is most recent, last is oldest asset
        assets: Vec<AssetWithSpe>,
        selection_indices: Vec<usize>,
    },
}

#[derive(Debug, Clone, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct TimelineSegmentsRequest {
    pub section_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TimelineSegmentsResponse {
    pub segments: Vec<TimelineSegment>,
}

#[utoipa::path(
    get,
    path = "/api/timeline/sections/{id}",
    responses(
        (status = 200, body=TimelineSegmentsResponse)
    ),
    params(
        ("id"=String, description="Section id")
    )
)]
#[tracing::instrument(level = "debug", fields(request = true), skip(app_state))]
pub async fn get_timeline_segments(
    Path(section_id): Path<TimelineSectionId>,
    State(app_state): State<SharedState>,
) -> ApiResult<Json<TimelineSegmentsResponse>> {
    let section_id: model::TimelineSectionId =
        section_id.try_into().wrap_err("invalid sectionId")?;
    let conn = app_state.pool.get().await?;
    let segments = build_segments_in_section(&conn, section_id).await?;
    Ok(Json(TimelineSegmentsResponse { segments }))
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct GeoBbox {
    pub lat_min: f64,
    pub lat_max: f64,
    pub lon_min: f64,
    pub lon_max: f64,
}

impl From<GeoBbox> for repository::timeline::GeoBbox {
    fn from(value: GeoBbox) -> Self {
        Self {
            lat_min: value.lat_min,
            lat_max: value.lat_max,
            lon_min: value.lon_min,
            lon_max: value.lon_max,
        }
    }
}

impl From<repository::timeline::GeoBbox> for GeoBbox {
    fn from(value: repository::timeline::GeoBbox) -> Self {
        Self {
            lat_min: value.lat_min,
            lat_max: value.lat_max,
            lon_min: value.lon_min,
            lon_max: value.lon_max,
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/timeline/mapBbox/sections",
    responses(
        (status = 200, body=TimelineSectionsResponse)
    ),
    params(
        ("bbox" = GeoBbox, Query,),
    ),
)]
#[tracing::instrument(level = "debug", fields(request = true), skip(app_state))]
pub async fn get_sections_in_geo_bbox(
    Query(query): Query<GeoBbox>,
    State(app_state): State<SharedState>,
) -> ApiResult<Json<TimelineSectionsResponse>> {
    let conn = app_state.pool.get().await?;
    let bbox = repository::timeline::GeoBbox::from(query);
    let bbox2 = bbox.clone();
    let sections: Vec<TimelineSection> = interact!(conn, move |conn| {
        repository::timeline::get_sections_in_geo_bbox(conn, &bbox2)
    })
    .await??
    .into_iter()
    .map(|section| TimelineSection {
        id: TimelineSectionId(section.id.0.to_string()),
        num_assets: section.num_assets,
        total_normalized_width: section.total_normalized_width,
        digest: format!("{:x}", section.digest),
    })
    .collect();
    // FIXME: factor out copy paste with regular sections endpoint
    let months = interact!(conn, move |conn| {
        repository::timeline::get_months_in_geo_bbox(conn, &bbox)
    })
    .await??
    .into_iter()
    .map(|month| {
        (
            month.section_idx,
            TimelineMonthSlice {
                year: month.year,
                month: month.month,
                num_assets: month.num_assets,
                total_normalized_width: month.total_normalized_width,
            },
        )
    })
    .fold(
        (-1, Vec::new()),
        |(last_section_idx, mut acc): (i64, Vec<Vec<TimelineMonthSlice>>),
         (section_idx, month_slice): (i64, TimelineMonthSlice)| {
            if let Some(last) = acc.last_mut()
                && last_section_idx == section_idx
            {
                last.push(month_slice);
            } else {
                acc.push(Vec::from([month_slice]));
            }
            (section_idx, acc)
        },
    )
    .1;
    Ok(Json(TimelineSectionsResponse {
        sections,
        months_summary: months,
        initial_asset_section: None,
    }))
}

#[derive(Debug, Clone, Deserialize, ToSchema, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct GetSegmentsInBboxQuery {
    pub lat_min: f64,
    pub lat_max: f64,
    pub lon_min: f64,
    pub lon_max: f64,
}

#[utoipa::path(
    get,
    path = "/api/timeline/mapBbox/sections/{id}",
    responses(
        (status = 200, body=TimelineSegmentsResponse)
    ),
    params(
        ("id" = String, Path,),
        ("bbox" = GetSegmentsInBboxQuery, Query,),
    ),
)]
#[tracing::instrument(level = "debug", fields(request = true), skip(app_state))]
pub async fn get_segments_in_geo_bbox(
    Path(section_id): Path<String>,
    Query(query): Query<GetSegmentsInBboxQuery>,
    State(app_state): State<SharedState>,
) -> ApiResult<Json<TimelineSegmentsResponse>> {
    let conn = app_state.pool.get().await?;
    let bbox = repository::timeline::GeoBbox {
        lat_min: query.lat_min,
        lat_max: query.lat_max,
        lon_min: query.lon_min,
        lon_max: query.lon_max,
    };
    let (section_start, section_end) = match section_id.split_once("-") {
        Some((start, end)) => match (start.parse::<i64>(), end.parse::<i64>()) {
            (Ok(start), Ok(end)) => (start, end),
            _ => return Err(eyre!("invalid section id").into_400()),
        },
        None => match section_id.parse::<i64>() {
            Ok(id) => (id, id),
            _ => return Err(eyre!("invalid section id").into_400()),
        },
    };
    let segments = {
        let segments = interact!(conn, move |conn| {
            repository::timeline::get_segments_in_geo_bbox(
                conn,
                (section_start.into(), section_end.into()),
                &bbox,
            )
        })
        .await??;
        build_segments_response(segments).await?
    };
    Ok(Json(TimelineSegmentsResponse { segments }))
}

async fn build_segments_in_section(
    conn: &PooledDbConn,
    section_id: model::TimelineSectionId,
) -> Result<Vec<TimelineSegment>> {
    let segments = interact!(conn, move |conn| {
        repository::timeline::get_segments_in_section(conn, section_id)
    })
    .await??;
    build_segments_response(segments).await
}

async fn build_segments_response(
    segments: Vec<repository::timeline::TimelineSegment>,
) -> Result<Vec<TimelineSegment>> {
    let mut result: Vec<TimelineSegment> = Vec::default();
    for segment in segments {
        let mut timeline_items = Vec::default();
        for item in segment.items {
            match item {
                AssetsInTimeline::Asset(asset, extra) => {
                    let asset_with_reprs = make_api_asset(asset, extra);
                    timeline_items.push(TimelineItem::Asset(asset_with_reprs));
                }
                AssetsInTimeline::AssetSeries {
                    assets,
                    series_id,
                    series_date: _,
                    selection_indices,
                } => {
                    let mut assets_with_reprs: Vec<AssetWithSpe> = Vec::default();
                    for (asset, extra) in assets {
                        assets_with_reprs.push(make_api_asset(asset, extra));
                    }
                    timeline_items.push(TimelineItem::AssetSeries {
                        series_id: series_id.into(),
                        assets: assets_with_reprs,
                        selection_indices,
                    });
                }
            }
        }
        result.push(TimelineSegment {
            items: timeline_items,
            sort_date: segment.sort_date,
            segment: match segment.ty {
                TimelineSegmentType::Group(
                    repository::timeline::TimelineGroupType::UserCreated(group),
                ) => SegmentType::UserGroup {
                    id: TimelineGroupId(group.id.0.to_string()),
                    name: group.name,
                },
                TimelineSegmentType::DateRange { start, end } => {
                    SegmentType::DateRange { start, end }
                }
            },
        });
    }
    Ok(result)
}
