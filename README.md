# Print Cloud Client (PCC)

Tauri desktop application that connects to Print Cloud Service (PCS) over WebSocket and relays print jobs to local printers and scale readings from USB scales.

```
Print Cloud Service ──► PCC (this app) ──► Local Printer
                                      └──► USB Scale
```

## Tech Stack

- **Framework:** Tauri 2.x
- **Backend:** Rust (tokio async runtime)
- **Frontend:** React + TypeScript + Vite

## Project Structure

```
print-cloud-client/
├── src/                    # Frontend (React + TypeScript + Vite)
├── src-tauri/              # Rust backend
│   ├── resources/
│   │   └── config.json     # Server URLs and runtime config (no recompile needed)
│   └── src/
│       ├── api/            # WS message handlers + file transfer
│       ├── connection/     # WebSocket client + reconnect loop
│       ├── crypto/         # Ed25519 signing, X25519 decryption, key management
│       ├── printer/        # Platform print backends (macOS, Windows)
│       ├── scale/          # Dymo scale driver + monitor
│       ├── protocol/       # Message type definitions
│       └── state/          # AppState + config
└── scripts/                # Platform build/install scripts
```

## Configuration

Edit `src-tauri/resources/config.json` to point at your PCS instance — no recompile needed:

```json
{
  "auth_base_url": "https://your-ats.example.com",
  "ws_base_url": "wss://your-pcs.example.com",
  "max_reconnect_attempts": 0,
  "reconnect_delay_secs": 5,
  "heartbeat_interval_secs": 300,
  "connection_timeout_secs": 10,
  "file_transfer_timeout_secs": 60,
  "printer_monitor_interval_secs": 5,
  "scale_reconnect_interval_ms": 5000,
  "token_ttl_secs": 3600
}
```

`token_ttl_secs` should match `TOKEN_EXPIRY_HOURS * 3600` on ATS. PCC proactively refreshes at 80% of this value.

## Quick Start

### Development

```bash
# Install frontend dependencies
cd src && npm install && cd ..

# Run with hot reload
cd src-tauri && cargo tauri dev
```

### Production Build

**macOS:**
```bash
./scripts/install-deps-macos.sh
./scripts/build-macos.sh
# Output: src-tauri/target/release/bundle/macos/Print Cloud Client.app
```

**Linux:**
```bash
./scripts/install-deps-linux.sh
./scripts/build-linux.sh
# Output: src-tauri/target/release/bundle/appimage/
```

**Windows:**
- Install Visual Studio Build Tools, Node.js, Rust, `cargo install tauri-cli`
- `cd src-tauri && cargo tauri build`

## Security

### Device Identity

On first launch, PCC generates an Ed25519 + X25519 key pair stored in an AES-256-GCM encrypted file at `<app_data>/device_keys.dat`. The encryption key is derived from the machine ID, tying it to this specific device.

### Outbound Message Signing

Every WebSocket message sent to PCS is wrapped in a signed envelope:

```
signing_input = "{id}|{type}|{timestamp}|{base64(sha256(canonical_payload_json))}"
signature     = ed25519.sign(signing_input, device_private_key)
```

PCS rejects any message with an invalid signature or a timestamp outside ±30 seconds.

### Inbound Message Verification

Every message received from PCS is verified against the PCS Ed25519 public key. PCC fetches the current key from `{pcs_url}/.well-known/pubkey` at startup, enabling key rotation without a rebuild. A compiled-in fallback is used until the fetch completes.

### Print Job Encryption

Print job files are encrypted by PCS before transfer using ECIES:
- PCS generates an ephemeral X25519 key pair per job (forward secrecy)
- Shared secret: `ECDH(ephemeral_priv, pcc_x25519_pub)`
- Key derivation: `HKDF-SHA256(shared_secret, "pcc-print-job-v1")` → 32-byte AES key
- Each 64 KB chunk is independently encrypted: `AES-256-GCM(key, baseNonce || chunkIndex, chunk)`
- PCC decrypts inline per chunk — no full-file buffering

SHA-256 is verified against the plaintext after decryption.

### Token Refresh Signing

`POST /api/v1/auth/refresh-token` requests to ATS are signed with the device Ed25519 key:

```
signing_input = "{token}|{machineId}|{timestamp_ms}"
```

ATS pins the device's public key on first refresh and verifies every subsequent refresh request.

## Key Rotation

To rotate the PCS signing key:
1. Generate a new key pair (see PCS README)
2. Update `PCS_ED25519_PRIVATE_KEY` in your PCS environment
3. Update `PCS_ED25519_PUBLIC_KEY_B64` in `src-tauri/src/crypto/signing.rs` and rebuild PCC
4. Running PCC instances pick up the new key automatically from `/.well-known/pubkey` on next startup

## Troubleshooting

**"cargo-tauri not found"**
```bash
cargo install tauri-cli
```

**"webkit2gtk not found" (Linux)**
```bash
./scripts/install-deps-linux.sh
```

**Frontend not loading**
```bash
cd src && npm run build
```

**Permission denied on scripts**
```bash
chmod +x scripts/*.sh
```
