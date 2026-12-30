use crate::config::Config;
use crate::error::{ApiError, ApiResult};
use rand::RngCore;
use rusqlite::Connection;
use std::sync::{Arc, Mutex};

const MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("../migrations/0001_init.sql")),
    (2, include_str!("../migrations/0002_media_derivatives.sql")),
    (3, include_str!("../migrations/0003_features.sql")),
    (
        4,
        include_str!("../migrations/0004_english_site_defaults.sql"),
    ),
    (5, include_str!("../migrations/0005_collab_hardening.sql")),
    (6, include_str!("../migrations/0006_identity_security.sql")),
];

#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

impl Db {
    pub fn open(config: &Config) -> ApiResult<Self> {
        let mut conn = Connection::open(config.db_path())?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;
        run_migrations(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Runs a blocking SQLite operation on the blocking thread pool. The single
    /// connection is serialized by a mutex, which keeps SQLite's write model
    /// simple and avoids ever blocking a Tokio worker thread.
    pub async fn call<T, F>(&self, f: F) -> ApiResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> ApiResult<T> + Send + 'static,
    {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || {
            let mut guard = match conn.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            f(&mut guard)
        })
        .await?
    }
}

fn run_migrations(conn: &mut Connection) -> ApiResult<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    for (version, sql) in MIGRATIONS {
        if *version > current {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", version)?;
            tx.commit()?;
        }
    }
    Ok(())
}

/// Loads the HMAC secret from `APP_SECRET` or the database, generating and
/// persisting a random one on first run.
pub fn load_or_create_secret(conn: &Connection) -> ApiResult<[u8; 32]> {
    if let Ok(raw) = std::env::var("APP_SECRET") {
        let raw = raw.trim();
        if !raw.is_empty() {
            let bytes =
                hex::decode(raw).map_err(|_| ApiError::internal("APP_SECRET must be valid hex"))?;
            if bytes.len() < 32 {
                return Err(ApiError::internal(
                    "APP_SECRET must be at least 32 bytes (64 hex characters)",
                ));
            }
            let mut secret = [0u8; 32];
            secret.copy_from_slice(&bytes[..32]);
            return Ok(secret);
        }
    }

    if let Ok(stored) = conn.query_row(
        "SELECT value FROM app_settings WHERE key = 'app_secret'",
        [],
        |row| row.get::<_, String>(0),
    ) {
        let bytes = hex::decode(stored)
            .map_err(|_| ApiError::internal("stored app_secret is corrupted"))?;
        if bytes.len() >= 32 {
            let mut secret = [0u8; 32];
            secret.copy_from_slice(&bytes[..32]);
            return Ok(secret);
        }
    }

    let mut secret = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut secret);
    let encoded = hex::encode(secret);
    conn.execute(
        "INSERT OR IGNORE INTO app_settings (key, value) VALUES ('app_secret', ?1)",
        [&encoded],
    )?;
    // Re-read so concurrent starts agree on a single secret.
    let stored: String = conn.query_row(
        "SELECT value FROM app_settings WHERE key = 'app_secret'",
        [],
        |row| row.get(0),
    )?;
    let bytes =
        hex::decode(stored).map_err(|_| ApiError::internal("stored app_secret is corrupted"))?;
    let mut result = [0u8; 32];
    result.copy_from_slice(&bytes[..32]);
    Ok(result)
}
