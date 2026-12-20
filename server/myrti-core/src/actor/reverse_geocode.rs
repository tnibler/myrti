use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use eyre::{Context, Result, eyre};
use futures::future::OptionFuture;
use itertools::Itertools;
use jiff::{Timestamp, tz::TimeZone};
use myrti_data::{
    db::{DbPool, InteractExt},
    model::{AssetId, GpsCoords, RevGeocodeResultId},
    repository::{self, reverse_geocode::InsertGeocodeResult, timeline::GeoBbox},
};
use reqwest::ClientBuilder;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use url::Url;

use crate::config::Config;

#[derive(Debug)]
pub enum MsgFromRevGeocode {}

#[derive(Debug, Clone)]
enum MsgToRevGeocode {
    Pause,
    Resume,
    Shutdown,
    NewAssetsIndexed,
}

#[derive(Clone)]
pub struct RevGeocodeActorHandle {
    send: mpsc::UnboundedSender<MsgToRevGeocode>,
}

impl RevGeocodeActorHandle {
    pub fn new(
        pool: DbPool,
        config: Arc<Mutex<Config>>,
        api_key: String,
        send_from_us: mpsc::UnboundedSender<MsgFromRevGeocode>,
    ) -> Result<Self> {
        let (send, recv) = mpsc::unbounded_channel();
        let client = GeocodingDotInfoClient::new(api_key)?;
        let geocoder = RevGeocoder::new(pool.clone(), client);
        let actor = RevGeocodeActor {
            is_running: true,
            pool,
            _config: config,
            _send_from_us: send_from_us,
            geocoder,
        };
        tokio::spawn(run_actor(recv, actor));
        Ok(Self { send })
    }

    pub fn msg_pause_all(&self) -> Result<()> {
        self.send.send(MsgToRevGeocode::Pause)?;
        Ok(())
    }

    pub fn msg_resume_all(&self) -> Result<()> {
        self.send.send(MsgToRevGeocode::Resume)?;
        Ok(())
    }

    pub fn msg_shutdown(&self) -> Result<()> {
        self.send.send(MsgToRevGeocode::Shutdown)?;
        Ok(())
    }

    pub fn msg_new_assets(&self) -> Result<()> {
        self.send.send(MsgToRevGeocode::NewAssetsIndexed)?;
        Ok(())
    }
}

struct RevGeocodeActor {
    is_running: bool,
    pool: DbPool,
    _config: Arc<Mutex<Config>>,
    _send_from_us: mpsc::UnboundedSender<MsgFromRevGeocode>,
    geocoder: RevGeocoder,
}

async fn run_actor(mut recv: mpsc::UnboundedReceiver<MsgToRevGeocode>, mut actor: RevGeocodeActor) {
    let mut timeout_until = None;
    loop {
        if !actor.is_running {
            return;
        }
        while timeout_until.is_some() && actor.is_running {
            if let Some(until) = timeout_until
                && tokio::time::Instant::now() >= until
            {
                timeout_until = None;
            }
            let api_timeout: OptionFuture<_> = timeout_until.map(tokio::time::sleep_until).into();
            tokio::select! {
                _ = api_timeout => {
                    timeout_until = None;
                    break;
                }
                msg = recv.recv() => {
                    match msg {
                        Some(msg) => actor.handle_message(msg).await,
                        None => return,
                    }
                }
            }
        }

        while actor.is_running {
            let result = try_do_task(&mut actor).await;
            match result {
                Ok(None) => break,
                Ok(Some((_, wait_until))) => {
                    timeout_until = Some(tokio::time::Instant::from_std(wait_until));
                }
                Err(err) => match err.downcast_ref::<RevGeocodingError>() {
                    Some(RevGeocodingError::ThrottledUntil(until)) => {
                        timeout_until = Some(tokio::time::Instant::from_std(*until));
                        break;
                    }
                    Some(other) => {
                        tracing::error!(err=?other, "Error running reverse geocode lookup, quitting");
                        return;
                    }
                    None => {
                        tracing::warn!(?err, "Error running reverse geocode lookup");
                    }
                },
            }
            match recv.try_recv() {
                Err(mpsc::error::TryRecvError::Empty) => {}
                Err(mpsc::error::TryRecvError::Disconnected) => return,
                Ok(msg) => actor.handle_message(msg).await,
            }
        }
    }
}

impl RevGeocodeActor {
    async fn handle_message(&mut self, msg: MsgToRevGeocode) {
        match msg {
            MsgToRevGeocode::Pause => todo!(),
            MsgToRevGeocode::Resume => todo!(),
            MsgToRevGeocode::Shutdown => {
                self.is_running = false;
            }
            MsgToRevGeocode::NewAssetsIndexed => {}
        }
    }
}

async fn try_do_task(actor: &mut RevGeocodeActor) -> Result<Option<(AssetId, Instant)>> {
    let conn = actor.pool.get().await?;
    let assets = conn
        .interact_sync(|conn| repository::reverse_geocode::get_assets_without_rev_geocode(conn, 1))
        .await??;
    if let Some((asset_id, coords)) = assets.first().cloned() {
        drop(conn);
        let (result_id, wait_until) = actor.geocoder.geocode_lookup(coords).await?;
        let conn = actor.pool.get().await?;
        conn.interact_sync(move |conn| {
            repository::reverse_geocode::insert_asset_rev_geocode(conn, asset_id, result_id)
        })
        .await??;
        Ok(Some((asset_id, wait_until)))
    } else {
        Ok(None)
    }
}

struct RevGeocoder {
    pool: DbPool,
    client: GeocodingDotInfoClient,
}

impl RevGeocoder {
    pub fn new(pool: DbPool, client: GeocodingDotInfoClient) -> Self {
        Self { pool, client }
    }

    #[tracing::instrument(level = "debug", skip(self))]
    pub async fn geocode_lookup(
        &mut self,
        coords: GpsCoords,
    ) -> Result<(RevGeocodeResultId, Instant), RevGeocodingError> {
        let conn = self.pool.get().await?;
        let existing_result = conn
            .interact_sync(move |conn| {
                repository::reverse_geocode::get_requests_around_point(conn, coords)
            })
            .await
            .wrap_err("database interaction failed")??;
        if let Some(result) = existing_result {
            tracing::trace!("already have reverse geocode result for this location");
            Ok((result.id, Instant::now()))
        } else {
            drop(conn);
            let (response, wait_until) =
                self.client.request(coords).await.map_err(|err| match err {
                    GeocodingDotInfoError::ThrottledUntil(instant) => {
                        RevGeocodingError::ThrottledUntil(instant)
                    }
                    GeocodingDotInfoError::ErrorWaitUntil(err, until) => {
                        tracing::warn!(?err, "error running geocoding.info lookup");
                        RevGeocodingError::ThrottledUntil(until)
                    }
                    GeocodingDotInfoError::ErrorPermanent => RevGeocodingError::StillErrorPermanent,
                    GeocodingDotInfoError::ApiError(msg) => {
                        tracing::warn!(?msg, "error running geocoding.info lookup");
                        RevGeocodingError::ErrorPermanent(eyre!("API error: {msg}"))
                    }
                    GeocodingDotInfoError::HTTPSetupError(err) => {
                        tracing::warn!(?err, "error running creating HTTP client");
                        RevGeocodingError::ErrorPermanent(eyre::Report::new(err))
                    }
                    GeocodingDotInfoError::HTTPError(err, until) => {
                        tracing::warn!(?err, "HTTP error during geocoding.info lookup");
                        RevGeocodingError::ThrottledUntil(until)
                    }
                    GeocodingDotInfoError::Unknown(err) => {
                        tracing::warn!(?err, "error running geocoding.info lookup");
                        RevGeocodingError::ErrorPermanent(err)
                    }
                })?;
            let parsed = parse_geocodejson(&response)
                .inspect(|_| tracing::trace!(response))
                .inspect_err(|_| tracing::debug!(response))?;
            tracing::debug!(result = ?parsed);
            let result_bbox = match parsed {
                Ok(parsed) => {
                    let geometry = &parsed
                        .features
                        .first()
                        .as_ref()
                        .ok_or(eyre!("got empty FeatureCollection from geocoding provider"))?
                        .geometry
                        .as_ref()
                        .ok_or(eyre!("missing geometry in GeocodeJson object"))?;
                    Some(geom_bbox(geometry)?)
                }
                Err(msg) => {
                    tracing::info!(?msg, "failed to geocode");
                    None
                }
            };
            let insert = InsertGeocodeResult {
                provider: "geocoding.info".to_owned(),
                request_coords: coords,
                request_data: None,
                response,
                result_bbox,
            };
            let conn = self.pool.get().await?;
            let result_id = conn
                .interact_sync(move |conn| {
                    repository::reverse_geocode::insert_result(conn, &insert)
                })
                .await
                .wrap_err("database interaction failed")??;
            Ok((result_id, wait_until))
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RevGeocodingError {
    #[error("Try again at {0:?}")]
    ThrottledUntil(Instant),
    #[error(transparent)]
    ErrorPermanent(#[from] eyre::Report),
    #[error("Can not continue after previous error")]
    StillErrorPermanent,
}

#[derive(Debug, thiserror::Error)]
pub enum GeocodingDotInfoError {
    #[error("Too many requests: try again at {0:?}")]
    ThrottledUntil(Instant),
    #[error("Error: try again at {1:?}")]
    ErrorWaitUntil(#[source] eyre::Report, Instant),
    #[error("Configuration error")]
    ErrorPermanent,
    #[error("API returned error: {0}")]
    ApiError(String),
    #[error("HTTP error: {0}")]
    HTTPError(#[source] reqwest::Error, Instant),
    #[error(transparent)]
    HTTPSetupError(reqwest::Error),
    #[error(transparent)]
    Unknown(#[from] eyre::Report),
}

#[derive(Debug, Clone, PartialEq)]
enum State {
    Okay,
    TimeoutUntil(Instant),
    ErrorUntil(Instant),
    ErrorPermanent,
}

struct GeocodingDotInfoClient {
    api_key: String,
    last_request_time: Option<Instant>,
    state: State,
    n_retries: Option<u32>,
}

#[derive(Serialize)]
struct Query<'a> {
    lat: f64,
    lon: f64,
    #[serde(rename = "accept-language")]
    accept_language: &'a str,
    format: &'a str,
    key: &'a str,
    layer: Option<&'a str>,
    polygon_geojson: i32,
}

#[derive(Debug, Clone, Deserialize)]
struct ErrorResponse {
    error: ErrorBody,
}

#[derive(Debug, Clone, Deserialize)]
struct ErrorBody {
    code: String,
    message: Option<String>,
}

impl GeocodingDotInfoClient {
    pub fn new(api_key: String) -> Result<Self> {
        Ok(Self {
            api_key,
            last_request_time: None,
            state: State::Okay,
            n_retries: None,
        })
    }

    #[tracing::instrument(skip(self))]
    pub async fn request(
        &mut self,
        coords: GpsCoords,
    ) -> Result<(String, Instant), GeocodingDotInfoError> {
        match self.state {
            State::Okay => {}
            State::TimeoutUntil(until) => {
                let now = Instant::now();
                if now < until {
                    return Err(GeocodingDotInfoError::ThrottledUntil(until));
                }
                self.state = State::Okay;
            }
            State::ErrorUntil(until) => {
                let now = Instant::now();
                if now < until {
                    return Err(GeocodingDotInfoError::ThrottledUntil(until));
                }
                self.state = State::Okay;
            }
            State::ErrorPermanent => return Err(GeocodingDotInfoError::ErrorPermanent),
        }

        let client = ClientBuilder::new()
            .use_rustls_tls()
            .build()
            .map_err(GeocodingDotInfoError::HTTPSetupError)?;
        let lat = coords.lat;
        let lon = coords.lon;

        self.last_request_time = Some(Instant::now());
        let resp_result = client
            .get(Url::parse("https://api.geocoding.info/reverse").expect("url is invalid"))
            .query(&Query {
                lat,
                lon,
                accept_language: "native",
                format: "geocodejson",
                key: &self.api_key,
                layer: Some("address,natural"),
                polygon_geojson: 1,
            })
            .timeout(Duration::from_secs(30))
            .send()
            .await;
        let response = match resp_result {
            Ok(r) => r,
            Err(err) => {
                let throttle_fac = 2u32.pow(self.n_retries.unwrap_or_default().min(12));
                *self.n_retries.get_or_insert_default() += 1;
                let retry_after = Duration::from_millis(1100) * throttle_fac;
                return Err(GeocodingDotInfoError::HTTPError(
                    err,
                    Instant::now() + retry_after,
                ));
            }
        };
        tracing::debug!(?response);
        let throttle_fac = 2u32.pow(self.n_retries.unwrap_or_default().min(12));
        let status = response.status();
        if !status.is_success() {
            *self.n_retries.get_or_insert_default() += 1;
            let retry_after = Duration::from_millis(1100) * throttle_fac;
            let body_text = response
                .text()
                .await
                .wrap_err("error getting response body")?;
            let body: ErrorResponse = match serde_json::from_str(&body_text) {
                Ok(r) => r,
                Err(_) => {
                    tracing::warn!(
                        body_text,
                        "geoding.info returned error {} with unexpected body",
                        status
                    );
                    let until = Instant::now() + retry_after;
                    self.state = State::ErrorUntil(until);
                    return Err(GeocodingDotInfoError::ErrorWaitUntil(
                        eyre!("API returned error {}: {}", status, body_text),
                        until,
                    ));
                }
            };
            match body.error.code.as_str() {
                "invalid_api_key" => {
                    self.state = State::ErrorPermanent;
                    return Err(GeocodingDotInfoError::ApiError(
                        "Invalid API key".to_owned(),
                    ));
                }
                "plan_disabled" => {
                    self.state = State::ErrorPermanent;
                    return Err(GeocodingDotInfoError::ApiError(
                        "API plan disabled".to_owned(),
                    ));
                }
                "rate_limit_exceeded" => {
                    let until = Instant::now() + retry_after;
                    self.state = State::TimeoutUntil(until);
                    return Err(GeocodingDotInfoError::ThrottledUntil(until));
                }
                "daily_quota_exceeded" | "global_limit_exceeded" => {
                    let now = Timestamp::now();
                    let tmrw = now
                        .to_zoned_datetime(TimeZone::UTC)
                        .tomorrow()
                        .expect("tomorrow exists hopefully")
                        .start_of_day()
                        .expect("unrepresentable date");
                    let until = Instant::now()
                        + Duration::from_secs(
                            10u64
                                + u64::try_from(
                                    now.duration_until(tmrw.timestamp()).as_secs().max(0i64),
                                )
                                .unwrap(),
                        );
                    self.state = State::TimeoutUntil(until);
                    return Err(GeocodingDotInfoError::ThrottledUntil(until));
                }
                "monthly_quota_exceeded" => {
                    let now = Timestamp::now();
                    let next_month = now
                        .to_zoned_datetime(TimeZone::UTC)
                        .with()
                        .month((now.to_zoned_datetime(TimeZone::UTC).month() % 12) + 1)
                        .build()
                        .expect("invalid month")
                        .first_of_month()
                        .expect("unrepresentable date")
                        .start_of_day()
                        .expect("unrepresentable date");
                    let until = Instant::now()
                        + Duration::from_secs(
                            10u64
                                + u64::try_from(
                                    now.duration_until(next_month.timestamp())
                                        .as_secs()
                                        .max(0i64),
                                )
                                .unwrap(),
                        );
                    self.state = State::TimeoutUntil(until);
                    return Err(GeocodingDotInfoError::ThrottledUntil(until));
                }
                other => {
                    let until = Instant::now() + retry_after;
                    self.state = State::ErrorUntil(until);
                    return Err(GeocodingDotInfoError::ErrorWaitUntil(
                        eyre!(
                            "API returned error {other}: {}",
                            body.error.message.unwrap_or_default()
                        ),
                        until,
                    ));
                }
            }
        }
        match response.text().await {
            Ok(text) => {
                self.n_retries = None;
                self.state = State::TimeoutUntil(Instant::now() + Duration::from_millis(1100));
                Ok((text, Instant::now() + Duration::from_millis(1100)))
            }
            Err(err) => {
                *self.n_retries.get_or_insert_default() += 1;
                let retry_after = Duration::from_millis(1100) * throttle_fac;
                Err(GeocodingDotInfoError::HTTPError(
                    err,
                    Instant::now() + retry_after,
                ))
            }
        }
    }
}

#[test]
fn geocoding_info_assembled_url() {
    let client = reqwest::Client::new();
    let req = client
        .get(Url::parse("https://api.geocoding.info/reverse").expect("url is invalid"))
        .query(&Query {
            lat: 1.234,
            lon: -4.567,
            accept_language: "native",
            format: "geocodejson",
            key: "AAA",
            layer: Some("address,natural"),
            polygon_geojson: 1,
        })
        .build()
        .unwrap();
    assert_eq!(
        req.url().as_str(),
        "https://api.geocoding.info/reverse?lat=1.234&lon=-4.567&accept-language=native&format=geocodejson&key=AAA&layer=address%2Cnatural&polygon_geojson=1"
    );
}

#[test]
fn parse_geocodejson_responses() {
    use claims::assert_ok;
    const RESPONSES: &[&str] = &[
        r#"
{
  "type": "FeatureCollection",
  "geocoding": {
    "version": "0.1.0",
    "attribution": "Data © OpenStreetMap contributors, ODbL 1.0. http://osm.org/copyright",
    "licence": "ODbL",
    "query": ""
  },
  "features": [
    {
      "type": "Feature",
      "properties": {
        "geocoding": {
          "place_id": 100688711,
          "osm_type": "way",
          "osm_id": 466959521,
          "osm_key": "leisure",
          "osm_value": "sports_centre",
          "type": "house",
          "accuracy": 0,
          "label": "Boulevard du Général Kœnig, Neuilly-sur-Seine, Nanterre, Hauts-de-Seine, Île-de-France, France métropolitaine, 92200, France",
          "postcode": "92200",
          "street": "Boulevard du Général Kœnig",
          "city": "Neuilly-sur-Seine",
          "county": "Hauts-de-Seine",
          "state": "Île-de-France",
          "country": "France",
          "country_code": "fr",
          "admin": {
            "level8": "Neuilly-sur-Seine",
            "level7": "Nanterre",
            "level6": "Hauts-de-Seine",
            "level4": "Île-de-France",
            "level3": "France métropolitaine"
          }
        }
      },
      "geometry": {
        "type": "Polygon",
        "coordinates": [
          [
            [
              2.2464238,
              48.8797025
            ],
            [
              2.2472565,
              48.8792894
            ],
            [
              2.2474234,
              48.8792066
            ],
            [
              2.2475812,
              48.8791283
            ],
            [
              2.2478278,
              48.8793307
            ],
            [
              2.248081,
              48.8795406
            ],
            [
              2.2481505,
              48.8795961
            ],
            [
              2.2492549,
              48.8805024
            ],
            [
              2.2492925,
              48.8804901
            ],
            [
              2.2501655,
              48.881245
            ],
            [
              2.2503895,
              48.8814404
            ],
            [
              2.2505772,
              48.8816348
            ],
            [
              2.250836,
              48.881854
            ],
            [
              2.2508562,
              48.8818712
            ],
            [
              2.2498754,
              48.8823997
            ],
            [
              2.2496237,
              48.8825353
            ],
            [
              2.2484838,
              48.881641
            ],
            [
              2.2473894,
              48.8805368
            ],
            [
              2.2464238,
              48.8797025
            ]
          ]
        ]
      }
    }
  ]
}
"#,
        r#"
       {
  "type": "FeatureCollection",
  "geocoding": {
    "version": "0.1.0",
    "attribution": "Data © OpenStreetMap contributors, ODbL 1.0. http://osm.org/copyright",
    "licence": "ODbL",
    "query": ""
  },
  "features": [
    {
      "type": "Feature",
      "properties": {
        "geocoding": {
          "place_id": 100241217,
          "osm_type": "node",
          "osm_id": 13665571861,
          "osm_key": "amenity",
          "osm_value": "fast_food",
          "type": "house",
          "accuracy": 0,
          "label": "Madame Brasserie, 5, Avenue Anatole France, Quartier du Gros-Caillou, Paris 7e Arrondissement, Paris, Île-de-France, France métropolitaine, 75007, France",
          "name": "Madame Brasserie",
          "housenumber": "5",
          "postcode": "75007",
          "street": "Avenue Anatole France",
          "locality": "Quartier du Gros-Caillou",
          "district": "Paris",
          "city": "Paris",
          "state": "Île-de-France",
          "country": "France",
          "country_code": "fr",
          "admin": {
            "level10": "Quartier du Gros-Caillou",
            "level9": "Paris 7e Arrondissement",
            "level8": "Paris",
            "level7": "Paris",
            "level6": "Paris",
            "level4": "Île-de-France",
            "level3": "France métropolitaine"
          }
        }
      },
      "geometry": {
        "type": "Point",
        "coordinates": [
          2.2945757,
          48.8584481
        ]
      }
    }
  ]
}
"#,
    ];
    for resp in RESPONSES {
        _ = assert_ok!(parse_geocodejson(resp));
    }
}

fn parse_geocodejson(gj: &str) -> Result<Result<GeocodeJson, String>> {
    #[derive(Debug, Clone, Deserialize)]
    struct ParseGeocodeJson {
        pub geocoding: GeocodeJsonMeta,
        #[serde(flatten)]
        pub features: geojson::FeatureCollection,
    }

    let parsed: ParseGeocodeJson = match serde_json::from_str(gj).wrap_err("error parsing GeoJson")
    {
        Ok(v) => v,
        Err(_) => {
            let json_val: serde_json::Value =
                serde_json::from_str(gj).wrap_err("error parsing json")?;
            return match json_val.get("error") {
                Some(serde_json::Value::String(error)) => Ok(Err(error.clone())),
                _ => Err(eyre!("error parsing geocoding error response")),
            };
        }
    };
    let features: Vec<GeocodeJsonFeature> = parsed
        .features
        .into_iter()
        .map(|mut feat| {
            let props = feat
                .remove_property("geocoding")
                .ok_or(eyre!("missing property geocoding in GeoJson feature"))?;
            let props: GeocodeJsonProperties =
                serde_json::from_value(props).wrap_err("error parsing GeocodeJson properties")?;
            Ok::<_, eyre::Error>(GeocodeJsonFeature {
                bbox: feat.bbox,
                geometry: feat.geometry,
                properties: props,
            })
        })
        .try_collect()?;
    Ok(Ok(GeocodeJson {
        meta: parsed.geocoding,
        features,
    }))
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
struct GeocodeJson {
    pub meta: GeocodeJsonMeta,
    pub features: Vec<GeocodeJsonFeature>,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
struct GeocodeJsonMeta {
    pub version: String,
    pub licence: Option<String>,
    pub attribution: Option<String>,
    pub query: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
struct GeocodeJsonProperties {
    #[serde(rename = "type")]
    pub kind: String,
    pub osm_type: Option<String>,
    pub osm_id: Option<i64>,
    pub osm_key: Option<String>,
    pub osm_value: Option<String>,
    pub accuracy: Option<f64>,
    pub label: Option<String>,
    pub name: Option<String>,
    pub housenumber: Option<String>,
    pub street: Option<String>,
    pub locality: Option<String>,
    pub postcode: Option<String>,
    pub city: Option<String>,
    pub district: Option<String>,
    pub county: Option<String>,
    pub state: Option<String>,
    pub country: Option<String>,
    pub country_code: Option<String>,
    pub admin: Option<geojson::JsonObject>,
    pub geohash: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
struct GeocodeJsonFeature {
    pub bbox: Option<geojson::Bbox>,
    pub geometry: Option<geojson::Geometry>,
    pub properties: GeocodeJsonProperties,
}

fn coord_bbox<'a>(
    points: impl IntoIterator<Item = &'a geojson::Position> + Clone,
) -> Result<GeoBbox> {
    let lon = points
        .clone()
        .into_iter()
        .map(|pos| pos[0])
        .minmax_by(|a, b| a.total_cmp(b))
        .into_option();
    let lat = points
        .into_iter()
        .map(|pos| pos[1])
        .minmax_by(|a, b| a.total_cmp(b))
        .into_option();
    match (lon, lat) {
        (Some((lon_min, lon_max)), Some((lat_min, lat_max))) => Ok(GeoBbox {
            lat_min,
            lon_min,
            lat_max,
            lon_max,
        }),
        _ => Err(eyre!("invalid GeoJson polygon")),
    }
}
fn geom_bbox(geometry: &geojson::Geometry) -> Result<GeoBbox> {
    match &geometry.value {
        geojson::GeometryValue::Point { coordinates } => Ok(GeoBbox {
            lat_min: coordinates[1],
            lon_min: coordinates[0],
            lat_max: coordinates[1],
            lon_max: coordinates[0],
        }),
        geojson::GeometryValue::MultiPoint { coordinates } => coord_bbox(coordinates.iter()),
        geojson::GeometryValue::LineString { coordinates } => coord_bbox(coordinates.iter()),
        geojson::GeometryValue::MultiLineString { coordinates } => {
            coord_bbox(coordinates.iter().flatten())
        }
        geojson::GeometryValue::Polygon { coordinates } => {
            // first ring must be the outer one
            coord_bbox(&coordinates[0])
        }
        geojson::GeometryValue::MultiPolygon { coordinates } => {
            coord_bbox(coordinates.iter().filter_map(|it| it.first()).flatten())
        }
        geojson::GeometryValue::GeometryCollection { geometries } => {
            let boxes: Vec<GeoBbox> = geometries.iter().map(geom_bbox).try_collect()?;
            boxes
                .into_iter()
                .reduce(|a, b| a.union(&b))
                .ok_or(eyre!("empty GeometryCollection in GeoJson"))
        }
    }
}
