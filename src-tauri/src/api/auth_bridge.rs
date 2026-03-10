//! Auth Bridge Server
//!
//! A local HTTP server that receives the authentication token from the browser
//! redirect and makes it available to the Tauri application.
//!
//! Plain HTTP on localhost is safe and standard for native-app OAuth flows per
//! RFC 8252. Modern browsers treat http://localhost as a "potentially trustworthy
//! origin", so ATS (HTTPS) can redirect here without mixed-content errors.

/// The local HTTP callback URL the browser is redirected to after ATS login.
/// Defined here so it stays in sync with the bind address below.
pub const CALLBACK_URL: &str = "http://127.0.0.1:34521/auth";

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::Mutex;
use tower_http::cors::{Any, CorsLayer};
use tracing::{debug, info};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenPayload {
    pub token: String,
}

#[derive(Debug, Deserialize)]
pub struct TokenQuery {
    pub token: String,
}

#[derive(Clone)]
struct BridgeState {
    token: Arc<Mutex<Option<String>>>,
}

/// Start the auth bridge HTTP server on port 34521.
pub async fn start_auth_bridge_server(
    token_store: Arc<Mutex<Option<String>>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let state = BridgeState { token: token_store };

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/", get(health_check))
        .route("/auth/token", post(receive_token))
        .route("/auth", get(receive_token_redirect))
        .layer(cors)
        .with_state(state);

    let addr = SocketAddr::from(([127, 0, 0, 1], 34521));
    info!("Auth bridge server starting on http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}

async fn health_check() -> impl IntoResponse {
    debug!("[HTTP <-] GET / health-check");
    "OK"
}

async fn receive_token(
    State(state): State<BridgeState>,
    Json(payload): Json<TokenPayload>,
) -> impl IntoResponse {
    info!(
        "[HTTP <-] POST /auth/token | token length={} chars",
        payload.token.len()
    );
    *state.token.lock().await = Some(payload.token);
    info!("[HTTP ->] POST /auth/token | 200 OK | token stored");
    (StatusCode::OK, Json(serde_json::json!({ "success": true })))
}

async fn receive_token_redirect(
    State(state): State<BridgeState>,
    Query(params): Query<TokenQuery>,
) -> impl IntoResponse {
    info!(
        "[HTTP <-] GET /auth (redirect) | token length={} chars",
        params.token.len()
    );
    *state.token.lock().await = Some(params.token);
    info!("[HTTP ->] GET /auth | 200 HTML auto-close | token stored");
    Html("<html><body><script>window.close();</script></body></html>".to_string())
}
