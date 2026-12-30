use crate::auth::{ActionLimiter, PinRateLimiter};
use crate::config::Config;
use crate::db::Db;
use crate::realtime::RoomManager;
use std::sync::Arc;
use tokio::sync::{watch, Semaphore};

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub rooms: Arc<RoomManager>,
    pub config: Arc<Config>,
    pub secret: [u8; 32],
    pub pin_limiter: Arc<PinRateLimiter>,
    pub rate_limiter: Arc<ActionLimiter>,
    pub image_semaphore: Arc<Semaphore>,
    pub zip_semaphore: Arc<Semaphore>,
    pub shutdown: Arc<watch::Sender<bool>>,
}
