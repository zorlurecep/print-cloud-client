use std::sync::Arc;

use crate::connection::Connection;

pub struct AppState {
    pub connection: Arc<dyn Connection>,
}
