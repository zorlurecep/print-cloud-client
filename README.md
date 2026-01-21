# Print Cloud Client

Tauri-based desktop application for cloud-to-local hardware integration.

## Tech Stack

- **Framework:** Tauri 2.x
- **Backend:** Rust
- **Frontend:** Vanilla HTML/CSS/JS

## Prerequisites

1. **Install Rust:**
   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

2. **Platform-specific dependencies:**

   **macOS:**
   ```bash
   xcode-select --install
   ```

   **Windows:**
   - Install [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
   - Select "Desktop development with C++"

   **Linux (Ubuntu/Debian):**
   ```bash
   sudo apt update
   sudo apt install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf
   ```

## Development

```bash
cd src-tauri
cargo tauri dev
```

## Project Structure

```
print-cloud-client/
├── src/                    # Frontend (HTML/CSS/JS)
│   ├── index.html
│   ├── main.js
│   └── styles.css
└── src-tauri/              # Rust backend
    ├── src/
    │   └── main.rs
    ├── Cargo.toml
    └── tauri.conf.json
```

## Docker Build & Run (Linux)

You can use Docker to build the application without installing system dependencies.

1. **Build the App**:
   ```bash
   docker compose up
   ```
   This will compile the application inside the container.

2. **Run the Binary**:
   After the build completes, find the executable in the `release/` directory:
   ```bash
   ./release/print-cloud-client
   ```

**Note:** This produces a **Linux** binary. To build for macOS or Windows, you must run the build on those operating systems directly.
