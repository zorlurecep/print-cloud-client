#!/bin/bash
set -e

echo "=== Print Cloud Client - macOS Dependencies Installer ==="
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

echo "This script will install the following dependencies:"
echo "  - Xcode Command Line Tools"
echo "  - Homebrew (if not installed)"
echo "  - Node.js (via Homebrew)"
echo "  - Rust (via rustup)"
echo "  - Tauri CLI"
echo ""

# Install Xcode Command Line Tools
if ! xcode-select -p &> /dev/null; then
    echo -e "${YELLOW}Installing Xcode Command Line Tools...${NC}"
    xcode-select --install
    echo "Please complete the Xcode installation dialog, then run this script again."
    exit 0
else
    echo -e "${GREEN}✓ Xcode Command Line Tools installed${NC}"
fi

# Install Homebrew if not present
if ! command -v brew &> /dev/null; then
    echo -e "${YELLOW}Installing Homebrew...${NC}"
    /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"

    # Add brew to path for Apple Silicon
    if [[ "$(uname -m)" == "arm64" ]]; then
        echo 'eval "$(/opt/homebrew/bin/brew shellenv)"' >> ~/.zprofile
        eval "$(/opt/homebrew/bin/brew shellenv)"
    fi
fi
echo -e "${GREEN}✓ Homebrew installed${NC}"

# Install Node.js
if ! command -v node &> /dev/null; then
    echo -e "${YELLOW}Installing Node.js...${NC}"
    brew install node
fi
echo -e "${GREEN}✓ Node.js: $(node --version)${NC}"
echo -e "${GREEN}✓ npm: $(npm --version)${NC}"

# Install Rust
if ! command -v cargo &> /dev/null; then
    echo -e "${YELLOW}Installing Rust...${NC}"
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
    source "$HOME/.cargo/env"
fi
echo -e "${GREEN}✓ Rust: $(rustc --version)${NC}"

# Install Tauri CLI
if ! command -v cargo-tauri &> /dev/null; then
    echo -e "${YELLOW}Installing Tauri CLI...${NC}"
    cargo install tauri-cli
fi
echo -e "${GREEN}✓ Tauri CLI installed${NC}"

echo ""
echo -e "${GREEN}=== All dependencies installed successfully ===${NC}"
echo ""
echo "You can now build the application:"
echo "  ./scripts/build-macos.sh"
echo ""
echo "Or run in development mode:"
echo "  cd src && npm install && npm run build && cd .."
echo "  cd src-tauri && cargo tauri dev"
