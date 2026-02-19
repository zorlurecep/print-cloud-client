//! Auth Bridge Server
//!
//! A local HTTPS server that receives the authentication token from the browser
//! and makes it available to the Tauri application.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{Html, IntoResponse},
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
}

impl AppState {
    fn new() -> Self {
        Self {
            token: Arc::new(Mutex::new(None)),
        }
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

    info!("Token stored successfully via redirect");

    // Return a success page
    Html(r#"
<!DOCTYPE html>
<html>
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Authentication Success</title>
    <style>
        body {
            font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Oxygen, Ubuntu, Cantarell, sans-serif;
            display: flex;
            justify-content: center;
            align-items: center;
            min-height: 100vh;
            margin: 0;
            background: linear-gradient(135deg, #667eea 0%, #764ba2 100%);
        }
        .container {
            background: white;
            padding: 3rem;
            border-radius: 1rem;
            box-shadow: 0 20px 60px rgba(0,0,0,0.3);
            text-align: center;
            max-width: 400px;
        }
        .checkmark {
            width: 80px;
            height: 80px;
            border-radius: 50%;
            display: block;
            stroke-width: 3;
            stroke: #4bb543;
            stroke-miterlimit: 10;
            margin: 0 auto 1.5rem;
            box-shadow: inset 0px 0px 0px #4bb543;
            animation: fill .4s ease-in-out .4s forwards, scale .3s ease-in-out .9s both;
        }
        .checkmark__circle {
            stroke-dasharray: 166;
            stroke-dashoffset: 166;
            stroke-width: 3;
            stroke-miterlimit: 10;
            stroke: #4bb543;
            fill: none;
            animation: stroke 0.6s cubic-bezier(0.65, 0, 0.45, 1) forwards;
        }
        .checkmark__check {
            transform-origin: 50% 50%;
            stroke-dasharray: 48;
            stroke-dashoffset: 48;
            animation: stroke 0.3s cubic-bezier(0.65, 0, 0.45, 1) 0.8s forwards;
        }
        @keyframes stroke {
            100% { stroke-dashoffset: 0; }
        }
        @keyframes scale {
            0%, 100% { transform: none; }
            50% { transform: scale3d(1.1, 1.1, 1); }
        }
        @keyframes fill {
            100% { box-shadow: inset 0px 0px 0px 30px #4bb543; }
        }
        h1 {
            color: #333;
            margin: 0 0 0.5rem;
            font-size: 1.75rem;
        }
        p {
            color: #666;
            margin: 0;
            font-size: 1rem;
        }
        .close-hint {
            margin-top: 1.5rem;
            padding: 0.75rem;
            background: #f0f0f0;
            border-radius: 0.5rem;
            color: #666;
            font-size: 0.9rem;
        }
    </style>
</head>
<body>
    <div class="container">
        <svg class="checkmark" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 52 52">
            <circle class="checkmark__circle" cx="26" cy="26" r="25" fill="none"/>
            <path class="checkmark__check" fill="none" d="M14.1 27.2l7.1 7.2 16.7-16.8"/>
        </svg>
        <h1>Authentication Successful!</h1>
        <p>Your desktop client has been authenticated.</p>
        <div class="close-hint">
            You can close this window and return to the desktop app.
        </div>
    </div>
</body>
</html>
    "#)
}
