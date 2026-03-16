# Print Cloud Client (PCC)

Tauri desktop application that connects to Print Cloud Service (PCS) over WebSocket and relays print jobs to local printers and scale readings from USB scales.

```
Print Cloud Service ──► PCC (this app) ──► Local Printer
                                      └──► USB Scale (Dymo)
```

## Supported Platforms

- **macOS** (Intel & Apple Silicon)
- **Windows** (x86-64)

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
│   │   └── config.json     # Server URLs and runtime config
│   └── src/
│       ├── api/            # Tauri commands + WS message handlers
│       ├── connection/     # WebSocket client + reconnect loop
│       ├── crypto/         # Ed25519 signing, X25519 decryption, key management
│       ├── printer/        # Platform print backends (macOS CUPS, Windows WinSpool)
│       ├── scale/          # Dymo USB scale driver + monitor
│       ├── protocol/       # Message type definitions
│       └── state/          # AppState + config
└── scripts/                # Platform build/run/install scripts
```

## Configuration

Edit `src-tauri/resources/config.json` to point at your PCS instance — no recompile needed for dev builds. Release builds bake the config in at compile time.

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
  "token_ttl_secs": 3600,
  "transfer_retention_hours": 1,
  "transfer_cleanup_interval_minutes": 15
}
```

`max_reconnect_attempts: 0` means unlimited reconnects. `token_ttl_secs` should match `TOKEN_EXPIRY_HOURS * 3600` on ATS — PCC proactively refreshes at 80% of this value.

## Quick Start

### Development

```bash
cd src && npm install && cd ..
cargo tauri dev
```

This loads `resources/config.json` at runtime for fast iteration without recompiling.

### Production Build

**macOS:**
```bash
./scripts/install-deps-macos.sh   # first time only
./scripts/build-macos.sh -b
# Output: src-tauri/target/release/bundle/macos/Print Cloud Client.app
```

**Windows:**
```powershell
.\scripts\install-deps-windows.ps1   # first time only
.\scripts\build-windows.ps1 -Bundle
# Output: src-tauri\target\release\bundle\msi\ or nsis\
```

### Running

**macOS:**
```bash
./scripts/run-macos.sh            # release build, runs in tray
./scripts/run-macos.sh --debug    # dev build, full debug UI
```

**Windows:**
```powershell
.\scripts\run-windows.ps1
.\scripts\run-windows.ps1 -Debug
```

## UI Modes

| Mode | When | What you see |
|------|------|-------------|
| **Release** | Production build | Minimal login screen; hides to system tray after auth |
| **Dev** | Debug build | Full debug UI: printer list, test print, scale streaming |

## Key Flows

### Login
1. User clicks Login — browser opens ATS auth page with device `machineId`
2. User authenticates in browser; ATS POSTs token to local auth bridge (port 34521)
3. PCC connects to PCS WebSocket and sends signed `auth` message with device public keys
4. PCS responds with `auth_result`; PCC persists token for auto-connect on next launch

### Print Job
1. PCS sends `print_job` message (base64 PDF in data URL, target printer name)
2. PCC validates MIME type, writes temp file, submits to platform print backend
3. PCC emits `print-success` or `print-error` event to frontend

### Binary File Transfer
1. PCS sends `file_transfer_start` → PCC creates temp file, initializes AES-GCM decryptor
2. PCS streams binary chunks → PCC decrypts and hashes each chunk
3. PCS sends `file_transfer_end` → PCC verifies SHA-256, submits to printer, sends `file_transfer_ack`

### Scale
- HID monitor polls Dymo MS10/M25 continuously
- One-shot reads and continuous streams both supported
- PCS can start/stop scale streams remotely via WebSocket messages

## Security

### Device Identity
On first launch, PCC generates an Ed25519 + X25519 key pair stored in an AES-256-GCM encrypted file at `<app_data>/device_keys.dat`. The encryption key is derived from the machine UUID, tying the key file to this specific device and OS user.

### Outbound Message Signing
Every WebSocket message sent to PCS is wrapped in a signed envelope:

```
signing_input = "{id}|{type}|{timestamp}|{base64(sha256(canonical_payload_json))}"
signature     = ed25519.sign(signing_input, device_private_key)
```

PCS rejects any message with an invalid signature or a timestamp outside ±30 seconds (replay protection).

### Inbound Message Verification
Every message received from PCS is verified against the PCS Ed25519 public key. PCC fetches the current key from `{pcs_url}/.well-known/pubkey` at startup, enabling key rotation without a rebuild. A compiled-in fallback is used until the fetch completes.

### Print Job Encryption
Print job files can be encrypted by PCS before transfer using ECIES:
- PCS generates an ephemeral X25519 key pair per job (forward secrecy)
- Shared secret: `ECDH(ephemeral_priv, pcc_x25519_pub)`
- Key derivation: `HKDF-SHA256(shared_secret, "pcc-print-job-v1")` → 32-byte AES key
- Each 64 KB chunk is independently encrypted: `AES-256-GCM(key, baseNonce || chunkIndex, chunk)`
- PCC decrypts inline per chunk — no full-file buffering

SHA-256 of the plaintext is verified after decryption.

### Token Persistence
- **Windows:** JWT stored in `auth_token.dat` encrypted with DPAPI (tied to OS user account)
- **macOS:** Stored as plaintext in `<app_data>/auth_token.dat` (protected by OS user permissions)
- Machine UUID file follows the same pattern (`machine_id` / DPAPI-encrypted on Windows)

### Token Refresh
`POST /api/v1/auth/refresh-token` requests to ATS are signed with the device Ed25519 key:

```
signing_input = "{token}|{machineId}|{timestamp_ms}"
```

ATS pins the device's public key on first refresh and verifies every subsequent request.

## Key Rotation

To rotate the PCS signing key:
1. Generate a new key pair on PCS
2. Update `PCS_ED25519_PUBLIC_KEY_B64` in `src-tauri/src/crypto/signing.rs` and rebuild PCC
3. Running instances pick up the new key automatically from `/.well-known/pubkey` on next startup

## Troubleshooting

**"cargo-tauri not found"**
```bash
cargo install tauri-cli
```

**Frontend not loading**
```bash
cd src && npm run build
```

**Permission denied on scripts (macOS)**
```bash
chmod +x scripts/*.sh
```

**App not appearing after launch (macOS release build)**
Look for the PCC icon in the menu bar — the app runs as a menu bar accessory with no Dock icon.
