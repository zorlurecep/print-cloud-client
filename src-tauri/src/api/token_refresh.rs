//! Token Refresh
//!
//! Calls the auth service's refresh-token endpoint to obtain a fresh JWT
//! when the current one has expired or is close to expiry.
//!
//! On success the new token is stored in AppState and PCS session is
//! automatically updated (the auth service re-registers with PCS as part of
//! the refresh flow).  The caller is responsible for re-authenticating the
//! WebSocket connection after a successful refresh.
//!
//! On failure (revoked user, network error, etc.) the stored token is cleared
//! and an "auth-required" event is emitted so the frontend can prompt re-login.

use tauri::{AppHandle, Emitter, Manager};
use tracing::{error, info, warn};

use crate::state::AppState;

/// Attempt to refresh the stored JWT via `POST {auth_base_url}/api/v1/auth/refresh-token`.
///
/// Returns `true` if a new token was obtained and stored, `false` otherwise.
pub async fn refresh_token(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();

    let (old_token, machine_id, refresh_url) = {
        let token = state.get_auth_token().await;
        let machine_id = crate::connection::commands::get_machine_id(app);
        let base = state.get_auth_base_url().await;
        let url = format!("{}/api/v1/auth/refresh-token", base.trim_end_matches('/'));
        (token, machine_id, url)
    };

    let old_token = match old_token {
        Some(t) => t,
        None => {
            warn!("[TOKEN-REFRESH] No token stored — cannot refresh");
            return false;
        }
    };

    info!("[TOKEN-REFRESH] Requesting new token | url={}", refresh_url);

    let client = match reqwest::Client::builder().timeout(std::time::Duration::from_secs(10)).build() {
        Ok(c) => c,
        Err(e) => {
            error!("[TOKEN-REFRESH] Failed to build HTTP client: {}", e);
            return false;
        }
    };

    let response = client
        .post(&refresh_url)
        .json(&serde_json::json!({
            "token": old_token,
            "machineId": machine_id,
        }))
        .send()
        .await;

    match response {
        Ok(resp) if resp.status().is_success() => {
            match resp.json::<serde_json::Value>().await {
                Ok(body) => {
                    if let Some(new_token) = body.get("token").and_then(|t| t.as_str()) {
                        state.set_auth_token(Some(new_token.to_string())).await;
                        info!("[TOKEN-REFRESH] Token refreshed successfully");
                        true
                    } else {
                        error!("[TOKEN-REFRESH] Refresh response missing 'token' field");
                        handle_refresh_failure(app).await;
                        false
                    }
                }
                Err(e) => {
                    error!("[TOKEN-REFRESH] Failed to parse refresh response: {}", e);
                    handle_refresh_failure(app).await;
                    false
                }
            }
        }
        Ok(resp) => {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            warn!("[TOKEN-REFRESH] Refresh denied | status={} body={}", status, body);
            // 401/403 means the user is no longer authorized — clear token and prompt re-login
            if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
                handle_refresh_failure(app).await;
            }
            false
        }
        Err(e) => {
            warn!("[TOKEN-REFRESH] Network error during refresh: {}", e);
            // Network failure — don't clear token, will retry on next heartbeat
            false
        }
    }
}

/// Clear the stored token, disconnect the WebSocket, and notify the frontend that re-login is required.
async fn handle_refresh_failure(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.set_auth_token(None).await;
    warn!("[TOKEN-REFRESH] Token refresh failed — clearing token, prompting re-login");
    let _ = app.emit("auth-required", "Token expired and could not be refreshed. Please log in again.");
    if let Err(e) = state.connection.disconnect(app).await {
        warn!("[TOKEN-REFRESH] Failed to disconnect after refresh failure: {}", e);
    }
}
