use myrti_data::{
    db::{DbPool, InteractExt, open_tile_db_pool},
    interact, repository,
};

use eyre::{Context, Result, eyre};
use pmtiles::{AsyncPmTilesReader, TileCoord, TileId};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct MapTiles {
    pool: DbPool,
    db_url: String,
}

impl MapTiles {
    pub async fn new(db_url: &str) -> Result<Self> {
        Ok(Self {
            pool: open_tile_db_pool(db_url)
                .await
                .wrap_err("error opening database pool")?,
            db_url: db_url.to_owned(),
        })
    }

    pub async fn get_tilejson(&self) -> Result<String> {
        self.pool
            .get()
            .await?
            .interact_sync(myrti_data::map_tiles::get_tilejson)
            .await?
    }

    pub async fn get_tile(&self, z: u32, x: u32, y: u32) -> Result<Option<Vec<u8>>> {
        self.pool
            .get()
            .await?
            .interact_sync(move |conn| myrti_data::map_tiles::get_tile_data(conn, z, x, y))
            .await?
    }

    /// Download tiles if they're not already present.
    /// Returns number of downloaded tiles.
    #[tracing::instrument(level = "trace", skip(self, xys))]
    pub async fn fetch_tiles(
        &self,
        zoom: u8,
        xys: &[(u32, u32)],
        cancel: &CancellationToken,
    ) -> Result<usize> {
        let reader = open_pmtiles_reader("https://latest.protomaps.com/v4.pmtiles").await?;

        let mut n_downloaded = 0;
        let metadata = reader
            .get_metadata()
            .await
            .wrap_err("error reading pmtiles metadata")?;
        self.pool
            .get()
            .await?
            .interact_sync(move |conn| myrti_data::map_tiles::insert_metadata(conn, &metadata))
            .await??;
        let all_up_to = 3;
        for z in 0..=all_up_to {
            let end = 2u32.pow(z.into());
            for x in 0..end {
                for y in 0..end {
                    if cancel.is_cancelled() {
                        return Err(eyre!("cancelled"));
                    }
                    n_downloaded += self
                        .fetch_tile(&reader, z, x, y)
                        .await?
                        .map(|_| 1)
                        .unwrap_or(0);
                }
            }
        }
        let margin = 1;

        let end = 2u32.pow(zoom.into()) - 1;
        for (mx, my) in xys {
            for x in (mx.max(&margin) - margin)..=(mx + margin).min(end) {
                for y in (my.max(&margin) - margin)..=(my + margin).min(end) {
                    if cancel.is_cancelled() {
                        return Err(eyre!("cancelled"));
                    }
                    n_downloaded += self
                        .fetch_tile(&reader, zoom, x, y)
                        .await?
                        .map(|_| 1)
                        .unwrap_or(0);
                }
            }
        }
        Ok(n_downloaded)
    }

    async fn fetch_tile(
        &self,
        reader: &PmtReader,
        zoom: u8,
        x: u32,
        y: u32,
    ) -> Result<Option<usize>> {
        let coord = TileCoord::new(zoom, x, y)?;
        let have_tile = self
            .pool
            .get()
            .await?
            .interact_sync(move |conn| {
                myrti_data::map_tiles::have_tile(conn, coord.z(), coord.x(), coord.y())
            })
            .await??;
        if have_tile {
            return Ok(None);
        }
        tracing::debug!(?zoom, ?x, ?y, "fetch tile");
        match reader
            .get_tile_decompressed(TileId::from(coord))
            .await
            .wrap_err("error downloading tile")?
        {
            Some(tile) => {
                let size = tile.len();
                self.pool
                    .get()
                    .await?
                    .interact_sync(move |conn| {
                        myrti_data::map_tiles::insert_tile(
                            conn,
                            coord.z(),
                            coord.x(),
                            coord.y(),
                            &tile,
                        )
                    })
                    .await??;
                Ok(Some(size))
            }
            None => {
                tracing::warn!(?zoom, ?x, ?y, "Got empty tile");
                Ok(None)
            }
        }
    }
}

pub struct MapTilesDownloader {
    pool: DbPool,
    map_tiles: MapTiles,
    cancel_token: CancellationToken,
    pub join_set: JoinSet<Result<usize>>,
}

impl MapTilesDownloader {
    pub fn new(pool: DbPool, map_tiles: MapTiles) -> Self {
        Self {
            pool,
            map_tiles,
            cancel_token: Default::default(),
            join_set: Default::default(),
        }
    }

    pub fn cancel(&self) {
        self.cancel_token.cancel();
    }

    #[tracing::instrument(level = "trace", skip_all)]
    pub fn start_download_tiles_task(&mut self) -> bool {
        if !self.join_set.is_empty() {
            tracing::trace!("Not starting second map tile download task");
            return false;
        }
        if self.cancel_token.is_cancelled() {
            tracing::trace!("Has already been cancelled, not starting new task");
            return false;
        }
        let pool = self.pool.clone();
        let map_tiles = self.map_tiles.clone();
        let cancel = self.cancel_token.clone();
        self.join_set
            .spawn(async move { download_tiles(pool, map_tiles, cancel).await });
        true
    }
}

#[tracing::instrument(level = "debug", skip_all, err)]
async fn download_tiles(
    pool: DbPool,
    map_tiles: MapTiles,
    cancel: CancellationToken,
) -> Result<usize> {
    let conn = pool.get().await?;
    let mut n_downloaded = 0;
    for zoom in 0u8..15 {
        if cancel.is_cancelled() {
            return Err(eyre!("cancelled"));
        }
        let attach_url = map_tiles.db_url.clone();
        tracing::trace!("check missing tiles at zoom {zoom}");
        let tiles = interact!(conn, move |conn| {
            let schema_name = "map_tile";
            conn.attach_database(&attach_url, schema_name)
                .wrap_err("error attaching map tiles database")?;
            let result = repository::asset::get_asset_webmercator_tiles(conn, zoom);
            conn.detach_database(schema_name)
                .wrap_err("error detaching map tiles database")?;
            result
        })
        .await??;
        if !tiles.is_empty() {
            tracing::debug!(?zoom, n_tiles = tiles.len(), "Download tiles");
            n_downloaded += map_tiles.fetch_tiles(zoom, &tiles, &cancel).await?;
        }
    }
    Ok(n_downloaded)
}

type PmtReader = AsyncPmTilesReader<pmtiles::HttpBackend, pmtiles::HashMapCache>;

async fn open_pmtiles_reader(url: &str) -> Result<PmtReader> {
    let cache = pmtiles::HashMapCache::default();
    let client = pmtiles::reqwest::Client::builder()
        .tls_backend_rustls()
        .build()?;
    let reader = AsyncPmTilesReader::new_with_url_and_cache(client, url, cache)
        .await
        .wrap_err("error opening pmtiles")?;
    Ok(reader)
}
