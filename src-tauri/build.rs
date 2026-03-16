use std::env;
use std::fs;
use std::path::Path;

fn main() {
    // Bake every config.json value into the binary at compile time.
    // In release builds, Default::default() reads these via option_env!() so
    // no config file is needed at runtime — the binary is fully self-contained.
    // Changing config.json requires a rebuild for the new values to take effect.
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap();
    let config_path = Path::new(&manifest_dir)
        .join("resources")
        .join("config.json");
    println!("cargo:rerun-if-changed=resources/config.json");

    if let Ok(contents) = fs::read_to_string(&config_path) {
        if let Ok(config) = serde_json::from_str::<serde_json::Value>(&contents) {
            let str_fields = [
                ("ws_base_url", "PCC_WS_BASE_URL"),
                ("auth_base_url", "PCC_AUTH_BASE_URL"),
            ];
            for (json_key, env_key) in &str_fields {
                if let Some(v) = config[json_key].as_str() {
                    println!("cargo:rustc-env={}={}", env_key, v);
                }
            }

            let u64_fields = [
                ("max_reconnect_attempts", "PCC_MAX_RECONNECT_ATTEMPTS"),
                ("reconnect_delay_secs", "PCC_RECONNECT_DELAY_SECS"),
                ("heartbeat_interval_secs", "PCC_HEARTBEAT_INTERVAL_SECS"),
                ("connection_timeout_secs", "PCC_CONNECTION_TIMEOUT_SECS"),
                (
                    "file_transfer_timeout_secs",
                    "PCC_FILE_TRANSFER_TIMEOUT_SECS",
                ),
                (
                    "printer_monitor_interval_secs",
                    "PCC_PRINTER_MONITOR_INTERVAL_SECS",
                ),
                (
                    "scale_reconnect_interval_ms",
                    "PCC_SCALE_RECONNECT_INTERVAL_MS",
                ),
                ("token_ttl_secs", "PCC_TOKEN_TTL_SECS"),
                ("transfer_retention_hours", "PCC_TRANSFER_RETENTION_HOURS"),
                (
                    "transfer_cleanup_interval_minutes",
                    "PCC_TRANSFER_CLEANUP_INTERVAL_MINUTES",
                ),
            ];
            for (json_key, env_key) in &u64_fields {
                if let Some(v) = config[json_key].as_u64() {
                    println!("cargo:rustc-env={}={}", env_key, v);
                }
            }
        }
    }

    if cfg!(target_os = "windows") {
        // Copy pdfium.dll next to the output binary so it can be found at runtime.
        // src-tauri/target/{profile}/ is where cargo places the binary.
        let src = Path::new(&manifest_dir)
            .join("resources")
            .join("pdfium.dll");
        let profile = env::var("PROFILE").unwrap();
        let dest_dir = Path::new(&manifest_dir).join("target").join(&profile);
        let dest = dest_dir.join("pdfium.dll");

        if src.exists() {
            fs::copy(&src, &dest).expect("Failed to copy pdfium.dll");
            println!("cargo:warning=Copied pdfium.dll to {}", dest.display());
        } else {
            println!("cargo:warning=pdfium.dll not found at {}", src.display());
            println!("cargo:warning=Please download pdfium.dll to src-tauri/resources/");
        }
        println!("cargo:rerun-if-changed=resources/pdfium.dll");
    }

    tauri_build::build()
}
