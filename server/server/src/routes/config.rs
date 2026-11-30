use axum::{
    Json, Router,
    extract::{Path, State},
    routing::{delete, get, patch, post},
};
use itertools::Itertools;
use myrti_data::{interact, model, repository};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{
    app_state::SharedState,
    http_error::ApiResult,
    schema::{
        DisableVideoTranscodingGlobId,
        config::{DisableVideoTranscoding, DisableVideoTranscodingGlob},
    },
};

pub fn router() -> Router<SharedState> {
    Router::new()
        .route("/disableVideoTranscoding", get(get_disable_video_transcoding_globs))
        .route(
            "/disableVideoTranscoding",
            post(create_disable_video_transcoding_glob),
        )
        .route(
            "/disableVideoTranscoding/{id}",
            delete(delete_disable_video_transcoding_glob),
        )
        .route(
            "/disableVideoTranscoding/{id}",
            patch(update_disable_video_transcoding_glob),
        )
}

#[utoipa::path(get, path = "/api/config/disableVideoTranscoding",
    responses(
        (status = 200, body = Vec<DisableVideoTranscodingGlob>),
    ),
)]
#[tracing::instrument(level = "debug", skip(app_state))]
async fn get_disable_video_transcoding_globs(
    State(app_state): State<SharedState>,
) -> ApiResult<Json<Vec<DisableVideoTranscodingGlob>>> {
    let conn = app_state.pool.get().await?;
    let globs = interact!(conn, move |conn| {
        repository::config::get_disable_video_ladder_globs(conn)
    })
    .await??
    .into_iter()
    .map(|glob| DisableVideoTranscodingGlob {
        id: glob.id.into(),
        pattern: glob.pattern,
        is_include: glob.is_include,
        kind: glob.kind.into(),
    })
    .collect_vec();
    Ok(Json(globs))
}

#[derive(Debug, Clone, ToSchema, Deserialize)]
pub struct CreateDisableVideoTranscodingRequest {
    pub pattern: String,
    pub is_include: bool,
    pub kind: DisableVideoTranscoding,
}

#[utoipa::path(post, path = "/api/config/disableVideoTranscoding",
    request_body = CreateDisableVideoTranscodingRequest,
    responses((status = 200, body = DisableVideoTranscodingGlobId)),
)]
#[tracing::instrument(skip(app_state))]
async fn create_disable_video_transcoding_glob(
    State(app_state): State<SharedState>,
    Json(request): Json<CreateDisableVideoTranscodingRequest>,
) -> ApiResult<Json<DisableVideoTranscodingGlobId>> {
    let conn = app_state.pool.get().await?;
    let glob_id = interact!(conn, move |conn| {
        repository::config::create_disable_video_ladder_glob(
            conn,
            &model::config::DisableVideoTranscodingGlob {
                id: 0.into(),
                is_include: request.is_include,
                pattern: request.pattern, // TODO: validate
                root_dir_id: None,
                kind: request.kind.into(),
            },
        )
    })
    .await??;
    Ok(Json(glob_id.into()))
}

#[utoipa::path(delete, path = "/api/config/disableVideoTranscoding/{id}",
    params(("id" = String, Path,)),
    responses((status = 200,)),
)]
#[tracing::instrument(skip(app_state))]
async fn delete_disable_video_transcoding_glob(
    State(app_state): State<SharedState>,
    Path(id): Path<DisableVideoTranscodingGlobId>,
) -> ApiResult<()> {
    let conn = app_state.pool.get().await?;
    let glob_id: model::DisableVideoTranscodingGlobId = id.try_into()?;
    interact!(conn, move |conn| {
        repository::config::delete_disable_video_ladder_glob(conn, glob_id)
    })
    .await??;
    Ok(())
}

#[derive(Debug, Clone, ToSchema, Deserialize)]
pub struct UpdateDisableVideoTranscodingRequest {
    pub pattern: String,
}

#[utoipa::path(patch, path = "/api/config/disableVideoTranscoding/{id}",
    params(("id" = String, Path,)),
    request_body = UpdateDisableVideoTranscodingRequest,
    responses((status = 200, body = DisableVideoTranscodingGlob)),
)]
#[tracing::instrument(skip(app_state))]
async fn update_disable_video_transcoding_glob(
    State(app_state): State<SharedState>,
    Path(id): Path<DisableVideoTranscodingGlobId>,
    Json(request): Json<UpdateDisableVideoTranscodingRequest>,
) -> ApiResult<Json<DisableVideoTranscodingGlob>> {
    let conn = app_state.pool.get().await?;
    let glob_id: model::DisableVideoTranscodingGlobId = id.try_into()?;
    let glob = interact!(conn, move |conn| {
        let glob = repository::config::get_disable_video_ladder_glob(conn, glob_id)?;
        repository::config::update_disable_video_ladder_glob(
            conn,
            &model::config::DisableVideoTranscodingGlob {
                pattern: request.pattern,
                ..glob
            },
        )
    })
    .await??;
    Ok(Json(DisableVideoTranscodingGlob {
        id: glob.id.into(),
        pattern: glob.pattern,
        is_include: glob.is_include,
        kind: glob.kind.into(),
    }))
}
