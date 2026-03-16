// Canonical TypeScript types mirroring the Rust protocol module.
// All Tauri command return values and event payloads use these types.

// --- Printers ---

export type PrinterState = "Idle" | "Processing" | "Stopped" | "Unknown";

export interface PrinterInfo {
  name: string;
  is_default: boolean;
  state: PrinterState;
  state_message: string;
  is_accepting_jobs: boolean;
  make_and_model: string;
  device_uri: string;
  uuid: string | null;
  is_discovered: boolean;
  is_temporary: boolean;
  is_local: boolean;
  options: Record<string, string>;
}

// --- Scale ---

export type ScaleStatus =
  | "stable"
  | "in_motion"
  | "zero"
  | "fault"
  | "under_zero"
  | "over_limit"
  | "unknown";

export interface ScaleReading {
  weight: number;
  unit: string;
  status: ScaleStatus;
  timestamp: string;
}

export interface ScaleConnectionState {
  connected: boolean;
  streaming: boolean;
  stream_id: string | null;
}

// --- Connection ---

// Matches the ws-status event payload emitted by the Rust backend:
//   "connected" | "disconnected" | "reconnecting:<attempt>" | "failed"
export type WsStatusPayload = string;

export type ConnectionStatus =
  | "connected"
  | "disconnected"
  | "connecting"
  | "authenticating"
  | "reconnecting"
  | "failed"
  | "error";

export interface AuthResult {
  success: boolean;
  deviceId?: string;
  message?: string;
}

// --- Print jobs ---

export interface PrintSuccessEvent {
  printer: string;
  jobId: string;
}

export interface PrintErrorEvent {
  printer: string;
  error: string;
}

// --- Test print ---

export interface TestPrintResult {
  jobId: string;
}

// --- Diagnostics ---

export interface DiagnosticsResult {
  file_path: string;
  collection_duration_ms: number;
  printer_count: number;
}
