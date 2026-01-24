# Print Cloud Client

Tauri-based desktop application for cloud-to-local hardware integration.

## Tech Stack

- **Framework:** Tauri 2.x
- **Backend:** Rust
- **Frontend:** React + TypeScript + Vite

## Project Structure

```
print-cloud-client/
├── src/                    # Frontend (React + TypeScript + Vite)
│   ├── src/
│   │   ├── main.tsx        # React entry point
│   │   ├── App.tsx         # Main app component
│   │   └── components/     # React components
│   ├── package.json
│   └── vite.config.ts
├── src-tauri/              # Rust backend
│   ├── src/
│   │   └── main.rs         # Tauri application
│   ├── Cargo.toml
│   └── tauri.conf.json
├── scripts/                # Build and setup scripts
│   ├── install-deps-linux.sh
│   ├── install-deps-macos.sh
│   ├── build-linux.sh
│   └── build-macos.sh
├── docker/                 # Docker configuration (Linux only)
│   └── Dockerfile
└── docker-compose.yml
```

---

## Quick Start

### 1. Install Dependencies

**macOS:**
```bash
./scripts/install-deps-macos.sh
```

**Linux (Ubuntu/Debian/Fedora/Arch):**
```bash
./scripts/install-deps-linux.sh
```

**Windows:**
- Install [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with "Desktop development with C++"
- Install [Node.js](https://nodejs.org/)
- Install [Rust](https://rustup.rs/)
- Install Tauri CLI: `cargo install tauri-cli`

### 2. Build & Run

**Full build:**
```bash
./scripts/build-macos.sh   # macOS
./scripts/build-linux.sh   # Linux
```

**Development mode:**
```bash
# Install frontend dependencies first
cd src && npm install && cd ..

# Run in dev mode (hot reload)
cd src-tauri && cargo tauri dev
```

---

## Manual Development Setup

### Prerequisites

| Tool | Version | Installation |
|------|---------|--------------|
| Rust | Latest stable | `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \| sh` |
| Node.js | 18+ | [nodejs.org](https://nodejs.org/) or package manager |
| npm | 8+ | Comes with Node.js |
| Tauri CLI | Latest | `cargo install tauri-cli` |

### Platform-Specific Dependencies

**macOS:**
```bash
xcode-select --install
```

**Linux (Ubuntu/Debian):**
```bash
sudo apt update
sudo apt install -y \
    build-essential \
    libwebkit2gtk-4.1-dev \
    libappindicator3-dev \
    librsvg2-dev \
    patchelf
```

**Linux (Fedora):**
```bash
sudo dnf install -y \
    gcc gcc-c++ make \
    webkit2gtk4.1-devel \
    libappindicator-gtk3-devel \
    librsvg2-devel \
    patchelf
```

**Linux (Arch):**
```bash
sudo pacman -S base-devel webkit2gtk-4.1 libappindicator-gtk3 librsvg patchelf
```

---

## Individual Build Commands

### Frontend (React + Vite)

```bash
# Navigate to frontend directory
cd src

# Install dependencies
npm install

# Build for production (output: src/dist/)
npm run build

# Run development server (hot reload on port 1420)
npm run dev

# Lint code
npm run lint
```

### Backend (Rust + Tauri)

```bash
# Navigate to Tauri directory
cd src-tauri

# Check/compile Rust code
cargo check
cargo build

# Build release binary
cargo build --release

# Run Tauri in development mode (requires frontend built first)
cargo tauri dev

# Build full application bundle
cargo tauri build
```

### Full Application

```bash
# From project root - complete build process:

# 1. Build frontend
cd src && npm install && npm run build && cd ..

# 2. Build Tauri application
cd src-tauri && cargo tauri build
```

---

## Running the Application

### Development Mode (recommended for development)

```bash
# Ensure frontend dependencies are installed
cd src && npm install && cd ..

# Run with hot reload
cd src-tauri && cargo tauri dev
```

This starts:
- Vite dev server for frontend (with hot reload)
- Tauri application window
- Changes to frontend code will hot reload
- Changes to Rust code will trigger recompilation

### Production Build

After running the build scripts, find the artifacts:

**macOS:**
- App Bundle: `src-tauri/target/release/bundle/macos/Print Cloud Client.app`
- DMG Installer: `src-tauri/target/release/bundle/dmg/`
- Also copied to: `release/Print Cloud Client.app`

**Linux:**
- Binary: `src-tauri/target/release/print-cloud-client`
- AppImage: `src-tauri/target/release/bundle/appimage/`
- Debian package: `src-tauri/target/release/bundle/deb/`
- Also copied to: `release/print-cloud-client`

**Windows:**
- Executable: `src-tauri\target\release\print-cloud-client.exe`
- MSI Installer: `src-tauri\target\release\bundle\msi\`

---

## Docker Build (Linux Only)

Docker can be used to build Linux binaries without installing system dependencies locally.

```bash
# Build using Docker
docker compose up

# Run the built binary
./release/print-cloud-client
```

**Note:** Docker builds produce **Linux binaries only**. macOS and Windows builds require native environments.

---

## Troubleshooting

### Common Issues

**"cargo-tauri not found"**
```bash
cargo install tauri-cli
```

**"webkit2gtk not found" (Linux)**
```bash
./scripts/install-deps-linux.sh
# or manually:
sudo apt install libwebkit2gtk-4.1-dev
```

**Frontend not loading in Tauri**
```bash
# Ensure frontend is built first
cd src && npm run build
```

**Permission denied on scripts**
```bash
chmod +x scripts/*.sh
```
