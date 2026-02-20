//! Auth Bridge Server
//!
//! A local HTTPS server that receives the authentication token from the browser
//! and makes it available to the Tauri application.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use tracing::{debug, info};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::Mutex;
use tower_http::cors::{Any, CorsLayer};
use axum_server::tls_rustls::RustlsConfig;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenPayload {
    pub token: String,
}

#[derive(Debug, Deserialize)]
pub struct TokenQuery {
    pub token: String,
}

#[derive(Clone)]
struct AppState {
    token: Arc<Mutex<Option<String>>>,
    redirect_url: String,
}

impl AppState {
    fn new(token: Arc<Mutex<Option<String>>>, redirect_url: String) -> Self {
        Self { token, redirect_url }
    }
}

/// Load TLS configuration from bundled certificates
async fn load_tls_config() -> Result<RustlsConfig, Box<dyn std::error::Error>> {
    use std::path::PathBuf;

    // Try to find certificates in multiple locations
    let mut cert_path: Option<PathBuf> = None;
    let mut key_path: Option<PathBuf> = None;

    // Try development path first
    let dev_cert = PathBuf::from("resources/certs/cert.pem");
    let dev_key = PathBuf::from("resources/certs/key.pem");

    if dev_cert.exists() && dev_key.exists() {
        cert_path = Some(dev_cert);
        key_path = Some(dev_key);
        info!("Using development certificates");
    } else if let Ok(exe_path) = std::env::current_exe() {
        // Try production macOS app bundle path
        if let Some(exe_dir) = exe_path.parent() {
            let prod_cert = exe_dir.join("../Resources/certs/cert.pem");
            let prod_key = exe_dir.join("../Resources/certs/key.pem");

            if prod_cert.exists() && prod_key.exists() {
                cert_path = Some(prod_cert);
                key_path = Some(prod_key);
                info!("Using production bundled certificates");
            }
        }
    }

    let cert_path = cert_path.ok_or("Certificate file not found")?;
    let key_path = key_path.ok_or("Key file not found")?;

    info!("Loading TLS cert from: {:?}", cert_path);
    info!("Loading TLS key from: {:?}", key_path);

    // Load TLS configuration using RustlsConfig
    let config = RustlsConfig::from_pem_file(cert_path, key_path).await?;

    Ok(config)
}

/// Start the auth bridge server
pub async fn start_auth_bridge_server(
    token_store: Arc<Mutex<Option<String>>>,
    redirect_url: String,
) -> Result<(), Box<dyn std::error::Error>> {
    let state = AppState::new(token_store, redirect_url);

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

    let addr = SocketAddr::from(([0, 0, 0, 0], 34521));
    info!("Auth bridge server starting on https://{}", addr);

    // Load TLS configuration
    let tls_config = load_tls_config().await?;

    // Start HTTPS server
    axum_server::bind_rustls(addr, tls_config)
        .serve(app.into_make_service())
        .await?;

    Ok(())
}

async fn health_check() -> impl IntoResponse {
    "OK"
}

async fn receive_token(
    State(state): State<AppState>,
    Json(payload): Json<TokenPayload>,
) -> impl IntoResponse {
    debug!("Received token from browser via POST");

    let mut token = state.token.lock().await;
    *token = Some(payload.token);

    info!("Token stored successfully");
    (StatusCode::OK, Json(serde_json::json!({ "success": true })))
}

async fn receive_token_redirect(
    State(state): State<AppState>,
    Query(params): Query<TokenQuery>,
) -> impl IntoResponse {
    debug!("Received token from browser via GET redirect");

    let mut token = state.token.lock().await;
    *token = Some(params.token);

    info!("Token stored successfully via redirect, redirecting back to ATS");

    axum::response::Redirect::to(&state.redirect_url)
}
