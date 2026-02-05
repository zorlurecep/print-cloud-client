//! Auth Bridge Server
//!
//! A local HTTP server that receives the authentication token from the browser
//! and makes it available to the Tauri application.

use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use log::{debug, info};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::Mutex;
use tower_http::cors::{Any, CorsLayer};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenPayload {
    pub token: String,
}

#[derive(Clone)]
struct AppState {
    token: Arc<Mutex<Option<String>>>,
}

impl AppState {
    fn new() -> Self {
        Self {
            token: Arc::new(Mutex::new(None)),
        }
    }
}

/// Start the auth bridge server
pub async fn start_auth_bridge_server(
    token_store: Arc<Mutex<Option<String>>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let state = AppState {
        token: token_store,
    };

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/", get(health_check))
        .route("/auth/token", post(receive_token))
        .layer(cors)
        .with_state(state);

    let addr = SocketAddr::from(([127, 0, 0, 1], 34521)); // Random high port
    info!("Auth bridge server starting on {}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}

async fn health_check() -> impl IntoResponse {
    "OK"
}

async fn receive_token(
    State(state): State<AppState>,
    Json(payload): Json<TokenPayload>,
) -> impl IntoResponse {
    debug!("Received token from browser");

    let mut token = state.token.lock().await;
    *token = Some(payload.token);

    info!("Token stored successfully");
    (StatusCode::OK, Json(serde_json::json!({ "success": true })))
}
