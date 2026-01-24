#!/bin/bash
set -e

echo "=== Print Cloud Client - Linux Dependencies Installer ==="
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

# Detect package manager
if command -v apt-get &> /dev/null; then
    PKG_MANAGER="apt"
elif command -v dnf &> /dev/null; then
    PKG_MANAGER="dnf"
elif command -v pacman &> /dev/null; then
    PKG_MANAGER="pacman"
else
    echo -e "${RED}Error: Unsupported package manager. Please install dependencies manually.${NC}"
    exit 1
fi

echo "Detected package manager: $PKG_MANAGER"
echo ""
echo "This script will install the following dependencies:"
echo "  - Build essentials (gcc, make, etc.)"
echo "  - WebKit2GTK 4.1"
echo "  - AppIndicator3"
echo "  - librsvg"
echo "  - patchelf"
echo "  - Node.js 20.x"
echo "  - Rust (via rustup)"
echo "  - Tauri CLI"
echo ""

# Install system dependencies based on package manager
case $PKG_MANAGER in
    apt)
        echo -e "${YELLOW}Installing system dependencies via apt...${NC}"
        sudo apt update
        sudo apt install -y \
            build-essential \
            curl \
            wget \
            file \
            libssl-dev \
            libgtk-3-dev \
            libwebkit2gtk-4.1-dev \
            libayatana-appindicator3-dev \
            librsvg2-dev \
            patchelf

        # Install Node.js if not present
        if ! command -v node &> /dev/null; then
            echo -e "${YELLOW}Installing Node.js 20.x...${NC}"
            curl -fsSL https://deb.nodesource.com/setup_20.x | sudo -E bash -
            sudo apt install -y nodejs
        fi
        ;;

    dnf)
        echo -e "${YELLOW}Installing system dependencies via dnf...${NC}"
        sudo dnf install -y \
            gcc \
            gcc-c++ \
            make \
            curl \
            wget \
            file \
            openssl-devel \
            gtk3-devel \
            webkit2gtk4.1-devel \
            libappindicator-gtk3-devel \
            librsvg2-devel \
            patchelf

        # Install Node.js if not present
        if ! command -v node &> /dev/null; then
            echo -e "${YELLOW}Installing Node.js...${NC}"
            sudo dnf install -y nodejs npm
        fi
        ;;

    pacman)
        echo -e "${YELLOW}Installing system dependencies via pacman...${NC}"
        sudo pacman -Syu --noconfirm \
            base-devel \
            curl \
            wget \
            file \
            openssl \
            gtk3 \
            webkit2gtk-4.1 \
            libappindicator-gtk3 \
            librsvg \
            patchelf \
            nodejs \
            npm
        ;;
esac

echo -e "${GREEN}✓ System dependencies installed${NC}"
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
echo "  ./scripts/build-linux.sh"
echo ""
echo "Or run in development mode:"
echo "  cd src && npm install && npm run build && cd .."
echo "  cd src-tauri && cargo tauri dev"
