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
            if [[ -n "$2" && ! "$2" =~ ^- ]]; then
                LOG_LEVEL="$2"
                shift
            fi
            shift
            ;;
        -r|--release)
            BUILD_TYPE="release"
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
            echo "  -d, --debug [LEVEL]     Build and run in debug mode (foreground)"
            echo "  -r, --release [LEVEL]   Build and run in release mode (background tray)"
            echo "  -l, --log LEVEL         Set log level (trace, debug, info, warn, error)"
            echo "  -b, --bundle            Create app bundle before running"
            echo "  --rebuild               Force rebuild before running"
            echo "  -t, --test              Run tests before building"
            echo "  -h, --help              Show this help message"
            echo ""
            echo "Examples:"
            echo "  $0 -d                   # Debug build, run in foreground"
            echo "  $0 -d debug             # Debug build with debug logs"
            echo "  $0 -r                   # Release build, run in tray (background)"
            echo "  $0 --rebuild -d         # Force rebuild then run debug"
            exit 0
            ;;
        trace|debug|info|warn|error)
            LOG_LEVEL="$1"
            shift
            ;;
        *)
            echo -e "${RED}Unknown option: $1${NC}"
            echo "Use -h or --help for usage information"
            exit 1
            ;;
    esac
done

# Validate log level
case "$LOG_LEVEL" in
    trace|debug|info|warn|error) ;;
    *)
        echo -e "${RED}Invalid log level: $LOG_LEVEL${NC}"
        echo "Valid levels: trace, debug, info, warn, error"
        exit 1
        ;;
esac

echo "Build Type:  $BUILD_TYPE"
echo "Log Level:   $LOG_LEVEL"
echo "Bundling:    $([ "$NO_BUNDLE" = true ] && echo "disabled" || echo "enabled")"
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
    cd "$PROJECT_ROOT"
    echo -e "${GREEN}All tests passed${NC}"
    echo ""
fi

# Check if binary exists and whether a build is needed
BINARY_PATH="$PROJECT_ROOT/src-tauri/target/$BUILD_TYPE/print-cloud-client"

if [ ! -f "$BINARY_PATH" ]; then
    echo -e "${YELLOW}Binary not found — building first...${NC}"
    NEEDS_BUILD=true
elif [ "$FORCE_REBUILD" = true ]; then
    echo -e "${YELLOW}Forcing rebuild...${NC}"
    NEEDS_BUILD=true
else
    echo -e "${GREEN}Using existing binary${NC}"
    NEEDS_BUILD=false
fi

if [ "$NEEDS_BUILD" = true ]; then
    BUILD_FLAGS=""
    [ "$BUILD_TYPE" = "debug" ] && BUILD_FLAGS="$BUILD_FLAGS -d"
    [ "$NO_BUNDLE" = false ] && BUILD_FLAGS="$BUILD_FLAGS -b"
    echo ""
    echo "=== Building application ==="
    "$SCRIPT_DIR/build-macos.sh" $BUILD_FLAGS
fi

echo ""
echo "=== Starting application ==="

# Always use the cargo binary directly — it exists after any build (bundled or not)
# and accepts --verbosity. Never use `open` on a .app — it cannot pass CLI arguments.

# Debug mode: run in the foreground so stdout/stderr are visible in the terminal.
# Release mode: run in the background (app lives in the system tray after login).
#   Log output goes to the rolling log file — tail it separately if needed.
if [ "$BUILD_TYPE" = "debug" ]; then
    echo -e "${GREEN}Running debug binary in foreground...${NC}"
    "$BINARY_PATH" --verbosity "$LOG_LEVEL"
else
    LOG_DIR="$HOME/Library/Application Support/com.printcloud.client/logs"
    echo -e "${GREEN}Running release binary in background (system tray)...${NC}"
    echo "Logs: $LOG_DIR"
    echo "      tail -f \"$LOG_DIR/print-cloud-client.log.\$(date +%Y-%m-%d)\""
    "$BINARY_PATH" --verbosity "$LOG_LEVEL" &
    disown
fi
