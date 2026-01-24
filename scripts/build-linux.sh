#!/bin/bash
set -e

echo "=== Print Cloud Client - Linux Build Script ==="
echo ""

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

# Check if running on Linux
if [[ "$(uname)" != "Linux" ]]; then
    echo -e "${RED}Error: This script must be run on Linux${NC}"
    exit 1
fi

# Check for Rust
if ! command -v cargo &> /dev/null; then
    echo -e "${YELLOW}Rust not found. Installing via rustup...${NC}"
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
    source "$HOME/.cargo/env"
fi
echo -e "${GREEN}✓ Rust: $(rustc --version)${NC}"

# Check for Node.js
if ! command -v node &> /dev/null; then
    echo -e "${RED}Error: Node.js is not installed.${NC}"
    echo "Please install Node.js. For Ubuntu/Debian:"
    echo "  curl -fsSL https://deb.nodesource.com/setup_20.x | sudo -E bash -"
    echo "  sudo apt-get install -y nodejs"
    exit 1
fi
echo -e "${GREEN}✓ Node.js: $(node --version)${NC}"

# Check for npm
if ! command -v npm &> /dev/null; then
    echo -e "${RED}Error: npm is not installed.${NC}"
    exit 1
fi
echo -e "${GREEN}✓ npm: $(npm --version)${NC}"

# Check for required system libraries
MISSING_DEPS=""
if ! pkg-config --exists webkit2gtk-4.1 2>/dev/null; then
    MISSING_DEPS="$MISSING_DEPS libwebkit2gtk-4.1-dev"
fi
if ! pkg-config --exists librsvg-2.0 2>/dev/null; then
    MISSING_DEPS="$MISSING_DEPS librsvg2-dev"
fi
if ! command -v patchelf &> /dev/null; then
    MISSING_DEPS="$MISSING_DEPS patchelf"
fi

if [ -n "$MISSING_DEPS" ]; then
    echo -e "${RED}Error: Missing system dependencies:${NC}"
    echo "  $MISSING_DEPS"
    echo ""
    echo "Run the install script first:"
    echo "  ./scripts/install-deps-linux.sh"
    exit 1
fi
echo -e "${GREEN}✓ System dependencies installed${NC}"

# Install Tauri CLI if not present
if ! command -v cargo-tauri &> /dev/null; then
    echo -e "${YELLOW}Installing Tauri CLI...${NC}"
    cargo install tauri-cli
fi
echo -e "${GREEN}✓ Tauri CLI installed${NC}"

# Get script directory and project root
SCRIPT_DIR=$(cd "$(dirname "$0")" && pwd)
PROJECT_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$PROJECT_ROOT"

echo ""
echo "=== Installing frontend dependencies ==="
cd src
npm install

echo ""
echo "=== Building frontend ==="
npm run build
cd ..

echo ""
echo "=== Building Tauri application ==="
cd src-tauri
cargo tauri build

echo ""
echo -e "${GREEN}=== Build Complete ===${NC}"
echo ""
echo "Build artifacts location:"
echo "  - AppImage: src-tauri/target/release/bundle/appimage/"
echo "  - Debian package: src-tauri/target/release/bundle/deb/"
echo ""

# Copy to release folder for consistency
cd "$PROJECT_ROOT"
mkdir -p release
if [ -f "src-tauri/target/release/print-cloud-client" ]; then
    cp "src-tauri/target/release/print-cloud-client" release/
    echo -e "${GREEN}Binary copied to: release/print-cloud-client${NC}"
fi
