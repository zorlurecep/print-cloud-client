#!/bin/bash
set -e

echo "=== Print Cloud Client - macOS Build Script ==="
echo ""

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

# Parse command line arguments
BUILD_TYPE="release"
NO_BUNDLE=true
RUN_TESTS=false
while [[ $# -gt 0 ]]; do
    case $1 in
        -d|--debug)
            BUILD_TYPE="debug"
            shift
            ;;
        -r|--release)
            BUILD_TYPE="release"
            shift
            ;;
        -b|--bundle)
            NO_BUNDLE=false
            shift
            ;;
        -t|--test)
            RUN_TESTS=true
            shift
            ;;
        -h|--help)
            echo "Usage: $0 [OPTIONS]"
            echo ""
            echo "Options:"
            echo "  -d, --debug      Build in debug mode"
            echo "  -r, --release    Build in release mode (default)"
            echo "  -b, --bundle     Create app bundle/installers (default: disabled)"
            echo "  -t, --test       Run tests before building"
            echo "  -h, --help       Show this help message"
            echo ""
            echo "Examples:"
            echo "  $0              # Release build without bundle"
            echo "  $0 -d           # Debug build without bundle"
            echo "  $0 -t           # Run tests then release build"
            echo "  $0 -d -t        # Run tests then debug build"
            echo "  $0 -b           # Release build with bundle"
            echo "  $0 -d -b        # Debug build with bundle"
            exit 0
            ;;
        *)
            echo -e "${RED}Unknown option: $1${NC}"
            echo "Usage: $0 [-d|--debug] [-r|--release] [-b|--bundle] [-t|--test] [-h|--help]"
            exit 1
            ;;
    esac
done

echo "Build Type: $BUILD_TYPE"
if [ "$NO_BUNDLE" = true ]; then
    echo "Bundling: disabled (default)"
else
    echo "Bundling: enabled"
fi
if [ "$RUN_TESTS" = true ]; then
    echo "Tests: enabled"
fi
echo ""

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

# Run tests if requested
if [ "$RUN_TESTS" = true ]; then
    echo ""
    echo "=== Running tests ==="
    cd src-tauri
    cargo test
    echo -e "${GREEN}✓ All tests passed${NC}"
    cd ..
fi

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
# cargo tauri build must run from src-tauri/ (where Cargo.toml lives).
# Tauri's cargo plugin automatically runs beforeBuildCommand from the project root
# (one level up from src-tauri/), so "cd src && npm run build" in tauri.conf.json
# is correct even though we cd into src-tauri/ here.
cd src-tauri

BUILD_ARGS=""
if [ "$BUILD_TYPE" = "debug" ]; then
    BUILD_ARGS="$BUILD_ARGS --debug"
fi

if [ "$NO_BUNDLE" = false ]; then
    cargo tauri build $BUILD_ARGS --bundles dmg
else
    cargo tauri build $BUILD_ARGS --no-bundle
fi

echo ""
echo -e "${GREEN}=== Build Complete ===${NC}"
echo ""

if [ "$NO_BUNDLE" = true ]; then
    echo "Binary location:"
    if [ "$BUILD_TYPE" = "debug" ]; then
        echo "  $PROJECT_ROOT/src-tauri/target/debug/Print Cloud Client"
    else
        echo "  $PROJECT_ROOT/src-tauri/target/release/Print Cloud Client"
    fi
else
    echo "Build artifacts:"
    if [ "$BUILD_TYPE" = "debug" ]; then
        echo "  App Bundle: $PROJECT_ROOT/src-tauri/target/debug/bundle/macos/"
    else
        echo "  App Bundle: $PROJECT_ROOT/src-tauri/target/release/bundle/macos/"
        echo "  DMG:        $PROJECT_ROOT/src-tauri/target/release/bundle/dmg/"
    fi
fi
