use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::config::Config;
use crate::session::SessionEntry;
use crate::worker::Worker;

pub struct AppStateInner {
    pub sessions: HashMap<String, SessionEntry>,
    pub workers: Vec<Worker>,
    pub config: Config,
}

pub type AppState = Arc<RwLock<AppStateInner>>;

pub fn new_state(workers: Vec<Worker>, config: Config) -> AppState {
    Arc::new(RwLock::new(AppStateInner {
        sessions: HashMap::new(),
        workers,
        config,
    }))
}
