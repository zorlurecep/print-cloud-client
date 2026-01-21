# Use official Rust image as base
FROM rust:bookworm

# Install system dependencies required for Tauri
RUN apt-get update && apt-get install -y \
    libwebkit2gtk-4.1-dev \
    build-essential \
    curl \
    wget \
    file \
    libssl-dev \
    libgtk-3-dev \
    libayatana-appindicator3-dev \
    librsvg2-dev \
    javascriptcoregtk-4.1-dev \
    libsoup-3.0-dev \
    patchelf \
    && rm -rf /var/lib/apt/lists/*

# Install Node.js
RUN curl -fsSL https://deb.nodesource.com/setup_20.x | bash - && \
    apt-get install -y nodejs

# Workaround for Tauri build hook running from /app in Docker
# This makes ../src resolve to /src which redirects to /app/src
RUN ln -s /app/src /src

# Install Tauri CLI
# We accept the risk that "cargo-tauri" might take a moment to compile/install,
# but using `cargo install` is standard practice here.
RUN cargo install tauri-cli

# Set working directory
WORKDIR /app

# Expose port if dev server uses one (default 1420)
EXPOSE 1420

# Default command to run the dev server
# We will override this in docker-compose, but good to have
CMD ["bash"]
