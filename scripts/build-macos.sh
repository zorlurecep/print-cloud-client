#!/bin/bash
set -e

echo "=== Print Cloud Client - macOS Build Script ==="
echo ""

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

# Check if running on macOS
if [[ "$(uname)" != "Darwin" ]]; then
    echo -e "${RED}Error: This script must be run on macOS${NC}"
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
    echo "Please install Node.js from https://nodejs.org/ or via Homebrew:"
    echo "  brew install node"
    exit 1
fi
echo -e "${GREEN}✓ Node.js: $(node --version)${NC}"

# Check for npm
if ! command -v npm &> /dev/null; then
    echo -e "${RED}Error: npm is not installed.${NC}"
    exit 1
fi
echo -e "${GREEN}✓ npm: $(npm --version)${NC}"

# Install Tauri CLI if not present
if ! command -v cargo-tauri &> /dev/null; then
    echo -e "${YELLOW}Installing Tauri CLI...${NC}"
    cargo install tauri-cli
fi
echo -e "${GREEN}✓ Tauri CLI installed${NC}"

# Get script directory and project root
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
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
echo "  - App Bundle: src-tauri/target/release/bundle/macos/"
echo "  - DMG Installer: src-tauri/target/release/bundle/dmg/"
echo ""

# Copy to release folder for consistency
mkdir -p release
if [ -d "src-tauri/target/release/bundle/macos/Print Cloud Client.app" ]; then
    cp -R "src-tauri/target/release/bundle/macos/Print Cloud Client.app" release/
    echo -e "${GREEN}App bundle copied to: release/Print Cloud Client.app${NC}"
fi
