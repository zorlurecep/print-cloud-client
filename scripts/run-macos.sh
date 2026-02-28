#!/bin/bash
set -e

echo "=== Print Cloud Client - macOS Run Script ==="
echo ""

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

# Default values
BUILD_TYPE="release"
LOG_LEVEL="info"
NO_BUNDLE=true
FORCE_REBUILD=false
RUN_TESTS=false

# Parse command line arguments
while [[ $# -gt 0 ]]; do
    case $1 in
        -d|--debug)
            BUILD_TYPE="debug"
            # Check if next argument is a log level
            if [[ -n "$2" && ! "$2" =~ ^- ]]; then
                LOG_LEVEL="$2"
                shift
            fi
            shift
            ;;
        -r|--release)
            BUILD_TYPE="release"
            # Check if next argument is a log level
            if [[ -n "$2" && ! "$2" =~ ^- ]]; then
                LOG_LEVEL="$2"
                shift
            fi
            shift
            ;;
        -l|--log)
            if [[ -n "$2" && ! "$2" =~ ^- ]]; then
                LOG_LEVEL="$2"
                shift
            fi
            shift
            ;;
        -b|--bundle)
            NO_BUNDLE=false
            shift
            ;;
        --rebuild)
            FORCE_REBUILD=true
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
            echo "  -d, --debug [LEVEL]     Run in debug mode (default log level: info)"
            echo "  -r, --release [LEVEL]   Run in release mode (default log level: info)"
            echo "  -l, --log LEVEL         Set log level (trace, debug, info, warn, error)"
            echo "  -b, --bundle            Create app bundle/installers (default: disabled)"
            echo "  --rebuild               Force rebuild before running"
            echo "  -t, --test              Run tests before running the app"
            echo "  -h, --help              Show this help message"
            echo ""
            echo "Examples:"
            echo "  $0                      # Run existing binary (fastest)"
            echo "  $0 -d                   # Run debug mode"
            echo "  $0 -d trace             # Debug with trace logs"
            echo "  $0 -t                   # Run tests then launch app"
            echo "  $0 -t --rebuild         # Run tests, rebuild, then launch"
            echo "  $0 --rebuild            # Force rebuild then run"
            echo "  $0 -d -b trace          # Debug with bundle and trace logs"
            exit 0
            ;;
        *)
            # Try to interpret as log level if previous arg was -d or -r
            case "$1" in
                trace|debug|info|warn|error)
                    LOG_LEVEL="$1"
                    ;;
                *)
                    echo -e "${RED}Unknown option or invalid log level: $1${NC}"
                    echo "Use -h or --help for usage information"
                    exit 1
                    ;;
            esac
            shift
            ;;
    esac
done

# Validate log level
case "$LOG_LEVEL" in
    trace|debug|info|warn|error)
        ;;
    *)
        echo -e "${RED}Invalid log level: $LOG_LEVEL${NC}"
        echo "Valid levels: trace, debug, info, warn, error"
        exit 1
        ;;
esac

echo "Build Type: $BUILD_TYPE"
echo "Log Level: $LOG_LEVEL"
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

# Get script directory and project root
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$PROJECT_ROOT"

# Run tests if requested
if [ "$RUN_TESTS" = true ]; then
    echo "=== Running tests ==="
    cd src-tauri
    cargo test
    echo -e "${GREEN}✓ All tests passed${NC}"
    cd "$PROJECT_ROOT"
    echo ""
fi

# Check if binary exists
BINARY_PATH="src-tauri/target/$BUILD_TYPE/print-cloud-client"
NEEDS_BUILD=false

if [ ! -f "$BINARY_PATH" ]; then
    NEEDS_BUILD=true
    echo "Binary not found. Building..."
elif [ "$FORCE_REBUILD" = true ]; then
    NEEDS_BUILD=true
    echo "Forcing rebuild..."
else
    echo "Using existing binary"
fi

if [ "$NEEDS_BUILD" = true ]; then
    BUILD_FLAGS=""
    if [ "$BUILD_TYPE" = "debug" ]; then
        BUILD_FLAGS="-d"
    fi
    if [ "$NO_BUNDLE" = false ]; then
        BUILD_FLAGS="$BUILD_FLAGS -b"
    fi

    echo "=== Building application ==="
    ./scripts/build-macos.sh $BUILD_FLAGS
fi

echo ""
echo "=== Starting application ==="
cd src-tauri

if [ "$BUILD_TYPE" = "release" ] && [ -d "target/release/bundle/macos/Print Cloud Client.app" ]; then
    RUST_LOG="$LOG_LEVEL" open "target/release/bundle/macos/Print Cloud Client.app"
else
    RUST_LOG="$LOG_LEVEL" "target/$BUILD_TYPE/print-cloud-client"
fi
