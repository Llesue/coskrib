use std::env;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

pub const MAX_UPLOAD_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_ATTACHMENT_DIMENSION: u32 = 10_000;
pub const MAX_ATTACHMENT_PIXELS: u64 = 40_000_000;
pub const DRAFT_TTL: Duration = Duration::from_secs(45);
pub const ACCESS_COOKIE_TTL_SECS: i64 = 30 * 24 * 60 * 60;
pub const OWNER_COOKIE_TTL_SECS: i64 = 365 * 24 * 60 * 60;
pub const IDENTITY_COOKIE_TTL_SECS: i64 = 365 * 24 * 60 * 60;
pub const JSON_BODY_LIMIT: usize = 64 * 1024;
pub const SNAPSHOT_BODY_LIMIT: usize = 4 * 1024 * 1024;
pub const UPLOAD_BODY_LIMIT: usize = MAX_UPLOAD_BYTES + 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Config {
    pub bind: SocketAddr,
    pub data_dir: PathBuf,
    /// Optional absolute base URL used when generating links in exports.
    pub public_base_url: Option<String>,
    pub secure_cookies: bool,
    pub trust_proxy: bool,
    pub draft_ttl: Duration,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let bind_raw = match (env::var("BIND_ADDR"), env::var("PORT")) {
            (Ok(addr), _) if !addr.trim().is_empty() => addr,
            (_, Ok(port)) if !port.trim().is_empty() => format!("0.0.0.0:{port}"),
            _ => "0.0.0.0:3000".to_string(),
        };
        let bind: SocketAddr = bind_raw
            .parse()
            .map_err(|err| format!("invalid BIND_ADDR/PORT '{bind_raw}': {err}"))?;

        let data_dir = env::var("DATA_DIR")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("./data"));

        let public_base_url = env::var("PUBLIC_BASE_URL")
            .ok()
            .map(|value| value.trim().trim_end_matches('/').to_string())
            .filter(|value| !value.is_empty());

        Ok(Self {
            bind,
            data_dir,
            public_base_url,
            secure_cookies: env_bool("SECURE_COOKIES", false),
            trust_proxy: env_bool("TRUST_PROXY", false),
            draft_ttl: DRAFT_TTL,
        })
    }

    pub fn for_tests(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            bind: "127.0.0.1:0".parse().expect("valid test bind address"),
            data_dir: data_dir.into(),
            public_base_url: None,
            secure_cookies: false,
            trust_proxy: false,
            draft_ttl: DRAFT_TTL,
        }
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("writer.db")
    }

    pub fn uploads_dir(&self) -> PathBuf {
        self.data_dir.join("uploads")
    }

    /// Generated thumbnails and lightbox previews live outside uploads/ so
    /// originals stay clean and cache-like derivatives can be managed together.
    pub fn cache_dir(&self) -> PathBuf {
        self.data_dir.join(".cache")
    }

    pub fn public_base_url(&self) -> Option<&str> {
        self.public_base_url.as_deref()
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(self.uploads_dir())?;
        std::fs::create_dir_all(self.cache_dir())
    }
}

fn env_bool(name: &str, default: bool) -> bool {
    match env::var(name) {
        Ok(value) => match value.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => default,
        },
        Err(_) => default,
    }
}
