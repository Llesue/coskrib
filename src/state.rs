use crate::auth::PinRateLimiter;
use crate::config::Config;
use crate::db::Db;
use crate::realtime::RoomManager;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub rooms: Arc<RoomManager>,
    pub config: Arc<Config>,
    pub secret: [u8; 32],
    pub pin_limiter: Arc<PinRateLimiter>,
}
