use std::collections::HashMap;
use std::sync::Arc;
use tokio::process::Child;
use tokio::sync::Mutex;

#[derive(Default, Clone)]
pub struct AppState {
    pub running_procs: Arc<Mutex<HashMap<String, Child>>>,
}
