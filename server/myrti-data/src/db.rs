use deadpool_diesel::sqlite::{Hook, Manager, Object};
use deadpool_diesel::{InteractError, Pool};
use diesel::connection::SimpleConnection;
use diesel::sqlite::register_auto_extension;
use diesel::{SqliteConnection, declare_sql_function};
use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};
use eyre::{Context, Result, eyre};

pub(super) const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");
pub(super) const MIGRATIONS_MAP_TILES: EmbeddedMigrations =
    embed_migrations!("migrations-map-tiles");

#[declare_sql_function]
extern "SQL" {
    fn hash_digest(x: diesel::sql_types::Text) -> diesel::sql_types::BigInt;
}

pub fn open_db_pool(sqlite_url: &str) -> Result<DbPool> {
    register_auto_extension(|conn| unsafe { connection_setup(conn.inner_mut()) })
        .wrap_err("error registering auto extension")?;
    let manager = Manager::new(sqlite_url, deadpool_diesel::Runtime::Tokio1);
    let pool = Pool::builder(manager)
        .max_size(if sqlite_url == ":memory:" { 1 } else { 8 })
        .build()
        .wrap_err("error creating database pool")?;
    Ok(DbPool::new(pool))
}

pub async fn open_tile_db_pool(sqlite_url: &str) -> Result<DbPool> {
    register_auto_extension(|conn| unsafe { connection_setup(conn.inner_mut()) })
        .wrap_err("error registering auto extension")?;
    let manager = Manager::new(sqlite_url, deadpool_diesel::Runtime::Tokio1);
    let pool = DbPool::new(
        Pool::builder(manager)
            .max_size(if sqlite_url == ":memory:" { 1 } else { 4 })
            .build()
            .wrap_err("error creating database pool")?,
    );
    let conn = pool.get().await?;
    conn.interact_sync(migrate_tiles)
        .await?
        .map_err(|e| eyre!("error running migrations: {:?}", e))?;
    Ok(pool)
}

#[cfg(test)]
pub fn open_in_memory_and_migrate() -> diesel::sqlite::SqliteConnection {
    use diesel::Connection;
    let mut conn = diesel::sqlite::SqliteConnection::establish(":memory:")
        .expect("error opening in memory db");
    connection_setup(&mut conn).expect("error configuring in memory db connection");
    migrate(&mut conn).expect("error running migrations on in memory connection");
    conn
}

pub fn migrate(conn: &mut diesel::SqliteConnection) -> Result<()> {
    match conn.run_pending_migrations(MIGRATIONS) {
        Ok(_) => {}
        Err(e) => return Err(eyre::eyre!("error running migrations: {:?}", e)),
    }
    Ok(())
}

pub fn migrate_tiles(conn: &mut diesel::SqliteConnection) -> Result<()> {
    match conn.run_pending_migrations(MIGRATIONS_MAP_TILES) {
        Ok(_) => {}
        Err(e) => return Err(eyre::eyre!("error running migrations: {:?}", e)),
    }
    Ok(())
}

fn connection_setup(conn: &mut diesel::SqliteConnection) -> Result<(), diesel::result::Error> {
    hash_digest_utils::register_impl(conn, |x: *const str| {
        let digest = unsafe { fasthash::sea::hash64((*x).as_bytes()) };
        digest.cast_signed()
    })?;
    conn.set_attach_create_enabled(false)?;
    conn.set_attach_write_enabled(false)?;
    conn.batch_execute(
        r#"
PRAGMA journal_mode = wal;
PRAGMA foreign_keys = on;
PRAGMA busy_timeout = 30000;
    "#,
    )?;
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
    pub(self) fn new(pool: SqlitePool) -> Self {
        DbPool { pool }
    }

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
        self.interact(f).await.map_err(|error| match error {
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
