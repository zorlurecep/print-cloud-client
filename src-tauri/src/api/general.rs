use chrono::Local;
use tracing::info;

#[tauri::command]
pub fn greet(name: &str) -> String {
    let timestamp = Local::now().format("%H:%M:%S").to_string();
    info!("Greet command invoked with name: {}", name);
    format!("Hello, {}! [Client -> Service at {}]", name, timestamp)
}
