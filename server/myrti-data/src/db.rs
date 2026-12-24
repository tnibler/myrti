use std::borrow::Cow;

use deadpool_diesel::sqlite::{Hook, HookError, Manager, Object};
use deadpool_diesel::{InteractError, Pool};
use diesel::connection::SimpleConnection;
use diesel::{SqliteConnection, declare_sql_function};
use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};
use eyre::{Context, Result, eyre};
use tracing::Instrument;

const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");
const MIGRATIONS_MAP_TILES: EmbeddedMigrations = embed_migrations!("migrations-map-tiles");

#[declare_sql_function]
extern "SQL" {
    fn hash_digest(x: diesel::sql_types::Text) -> diesel::sql_types::BigInt;
}

pub struct DbPools {
    pub media_db: DbPool,
    pub map_tile_db: DbPool,
}

#[tracing::instrument(level = "debug")]
pub async fn open_db_pools(media_db_url: String, tile_db_url: String) -> Result<DbPools> {
    tracing::debug!("open databases");
    let map_tile_db = {
        let manager = Manager::new(&tile_db_url, deadpool_diesel::Runtime::Tokio1);
        let pool = Pool::builder(manager)
            .max_size(if tile_db_url == ":memory:" { 1 } else { 4 })
            .post_create(Hook::sync_fn(|conn, _| {
                connection_setup(&mut conn.lock().unwrap()).map_err(HookError::Message)?;
                Ok::<_, HookError>(())
            }))
            .build()
            .wrap_err("error creating map tile database pool")?;
        let conn: Object = pool.get().await?;
        conn.interact_sync(
            |conn| match conn.run_pending_migrations(MIGRATIONS_MAP_TILES) {
                Ok(_) => Ok(()),
                Err(e) => Err(eyre::eyre!("error running migrations: {:?}", e)),
            },
        )
        .await??;
        DbPool { pool }
    };
    let media_db = {
        let manager = Manager::new(&media_db_url, deadpool_diesel::Runtime::Tokio1);
        let pool = Pool::builder(manager)
            .max_size(if media_db_url == ":memory:" { 1 } else { 8 })
            .post_create(Hook::sync_fn(move |conn, _| {
                let mut conn = conn.lock().unwrap();
                connection_setup(&mut conn).map_err(HookError::Message)?;
                conn.attach_database(&tile_db_url, "map_tile_db")
                    .map_err(|err| {
                        HookError::Message(
                            format!("error attaching map tile database: {:?}", err).into(),
                        )
                    })?;
                Ok::<_, HookError>(())
            }))
            .build()
            .wrap_err("error creating media database pool")?;
        let conn: Object = pool.get().await?;
        conn.lock()
            .unwrap()
            .run_pending_migrations(MIGRATIONS)
            .map_err(|err| eyre!("error running migrations: {:?}", err))?;
        DbPool { pool }
    };
    Ok(DbPools {
        media_db,
        map_tile_db,
    })
}

fn connection_setup(conn: &mut diesel::SqliteConnection) -> Result<(), Cow<'static, str>> {
    hash_digest_utils::register_impl(conn, |x: *const str| {
        let digest = unsafe { fasthash::sea::hash64((*x).as_bytes()) };
        digest.cast_signed()
    })
    .map_err(|_| "error registering hash_digest impl")?;
    conn.set_attach_create_enabled(false)
        .map_err(|_| "error in set_attach_create_enabled")?;
    conn.set_attach_write_enabled(false)
        .map_err(|_| "error in set_attach_write_enabled")?;
    conn.batch_execute(
        r#"
PRAGMA journal_mode = wal;
PRAGMA foreign_keys = on;
PRAGMA foreign_key_check;
PRAGMA busy_timeout = 30000;
    "#,
    )
    .map_err(|err| format!("error executing pragma statements: {:?}", err))?;
    Ok(())
}

type SqlitePool = Pool<Manager>;

pub type PooledDbConn = deadpool_diesel::Connection<diesel::SqliteConnection>;
pub type DbConn = diesel::SqliteConnection;

#[derive(Clone)]
pub struct DbPool {
    pool: SqlitePool,
}

impl DbPool {
    pub async fn get(&self) -> Result<Object> {
        self.pool
            .get()
            .await
            .wrap_err("could not acquire db connection")
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum InteractErrorString {
    #[error("Callback was cancelled")]
    Cancelled,
    #[error("Callback panicked: {0}")]
    Panic(String),
}

pub trait InteractExt {
    fn interact_sync<F, R>(
        &self,
        f: F,
    ) -> impl Future<Output = Result<R, InteractErrorString>> + Send
    where
        F: FnOnce(&mut SqliteConnection) -> R + Send + 'static,
        R: Send + 'static;
}

impl InteractExt for Object {
    async fn interact_sync<F, R>(&self, f: F) -> Result<R, InteractErrorString>
    where
        F: FnOnce(&mut SqliteConnection) -> R + Send + 'static,
        R: Send + 'static,
    {
        self.interact(f)
            .in_current_span()
            .await
            .map_err(|error| match error {
                InteractError::Panic(payload) => {
                    let message = if let Some(s) = payload.downcast_ref::<String>() {
                        s.clone()
                    } else if let Some(s) = payload.downcast_ref::<&'static str>() {
                        (*s).to_string()
                    } else {
                        "Unknown panic payload".to_string()
                    };

                    InteractErrorString::Panic(message)
                }
                InteractError::Cancelled => InteractErrorString::Cancelled,
            })
    }
}
