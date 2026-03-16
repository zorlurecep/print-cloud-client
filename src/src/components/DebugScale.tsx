import React, { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ScaleReading, ScaleConnectionState } from "../types";

interface DebugScaleProps {
  onBack: () => void;
}

function formatTime(iso: string): string {
  try {
    const d = new Date(iso);
    const hh = String(d.getHours()).padStart(2, "0");
    const mm = String(d.getMinutes()).padStart(2, "0");
    const ss = String(d.getSeconds()).padStart(2, "0");
    const ms = String(d.getMilliseconds()).padStart(3, "0");
    return `${hh}:${mm}:${ss}.${ms}`;
  } catch {
    return iso;
  }
}

function statusColor(status: string): string {
  switch (status) {
    case "stable":
      return "var(--success-color)";
    case "in_motion":
      return "#fbbf24";
    case "zero":
      return "var(--text-secondary)";
    default:
      return "var(--error-color)";
  }
}

const DebugScale: React.FC<DebugScaleProps> = ({ onBack }) => {
  const [connected, setConnected] = useState<boolean>(false);
  const [streaming, setStreaming] = useState<boolean>(false);
  const [streamId, setStreamId] = useState<string | null>(null);

  const [isReading, setIsReading] = useState<boolean>(false);
  const [readResult, setReadResult] = useState<ScaleReading | null>(null);
  const [readError, setReadError] = useState<string>("");

  const [isTogglingStream, setIsTogglingStream] = useState<boolean>(false);
  const [streamError, setStreamError] = useState<string>("");

  const [lastReading, setLastReading] = useState<ScaleReading | null>(null);

  // Uses the async-IIFE + mounted-flag pattern to avoid a React 18 StrictMode
  // race where the unlisten Promise resolves after the second mount.
  useEffect(() => {
    let mounted = true;
    const unlistenFns: Array<() => void> = [];

    (async () => {
      try {
        const unlistenStatus = await listen<ScaleConnectionState>(
          "scale_status",
          (event) => {
            setConnected(event.payload.connected);
            setStreaming(event.payload.streaming);
            setStreamId(event.payload.stream_id);
            if (!event.payload.streaming) setLastReading(null);
          },
        );
        if (!mounted) {
          unlistenStatus();
          return;
        }
        unlistenFns.push(unlistenStatus);

        const unlistenReading = await listen<ScaleReading>(
          "scale_reading",
          (event) => {
            setLastReading(event.payload);
          },
        );
        if (!mounted) {
          unlistenReading();
          return;
        }
        unlistenFns.push(unlistenReading);

        const status = await invoke<ScaleConnectionState>("get_scale_status");
        if (mounted) {
          setConnected(status.connected);
          setStreaming(status.streaming);
          setStreamId(status.stream_id);
        }
      } catch (err) {
        console.error("Debug Scale: setup failed:", err);
      }
    })();

    return () => {
      mounted = false;
      unlistenFns.forEach((fn) => fn());
    };
  }, []);

  const handleReadOnce = async () => {
    setIsReading(true);
    setReadError("");
    setReadResult(null);
    try {
      const result = await invoke<ScaleReading>("scale_read", {
        timeoutMs: 5000,
      });
      setReadResult(result);
      setLastReading(result);
    } catch (err: unknown) {
      setReadError(err instanceof Error ? err.message : String(err));
    } finally {
      setIsReading(false);
    }
  };

  const handleStreamToggle = async () => {
    setIsTogglingStream(true);
    setStreamError("");
    try {
      if (!streaming) {
        const id = await invoke<string>("scale_stream_start", {
          intervalMs: 200,
        });
        setStreamId(id);
        setStreaming(true);
      } else {
        if (!streamId) return;
        await invoke<string>("scale_stream_stop", { streamId });
        setStreaming(false);
        setStreamId(null);
      }
    } catch (err: unknown) {
      setStreamError(err instanceof Error ? err.message : String(err));
    } finally {
      setIsTogglingStream(false);
    }
  };

  const ReadingDisplay: React.FC<{ reading: ScaleReading }> = ({ reading }) => (
    <div className="debug-result-box">
      <div className="debug-detail-row">
        <span className="debug-label">Weight:</span>
        <span className="debug-value">
          {reading.weight} {reading.unit}
        </span>
      </div>
      <div className="debug-detail-row">
        <span className="debug-label">Status:</span>
        <span
          className="debug-value state-badge"
          style={{ color: statusColor(reading.status) }}
        >
          {reading.status}
        </span>
      </div>
      <div className="debug-detail-row">
        <span className="debug-label">Time:</span>
        <span className="debug-value mono">
          {formatTime(reading.timestamp)}
        </span>
      </div>
    </div>
  );

  return (
    <div className="debug-container">
      <header>
        <h1>Scale Debug</h1>
        <p className="subtitle">Dymo MS10 / M25 USB HID</p>
      </header>

      <main>
        <div className="card">
          <button onClick={onBack} className="secondary-btn">
            ← Back to Main
          </button>
        </div>

        {/* Scale Status */}
        <div className="card">
          <h2>Scale Status</h2>
          <div className="backend-info">
            <span className="backend-label">Device</span>
            <span
              className={`status-badge ${connected ? "connected" : "disconnected"}`}
            >
              {connected ? "Connected" : "Disconnected"}
            </span>
          </div>
        </div>

        {/* Read Once */}
        <div className="card">
          <h2>Read Once</h2>
          <p className="subtitle">Wait for a stable reading (5 s timeout)</p>
          <button
            onClick={handleReadOnce}
            disabled={isReading || !connected}
            className="primary-btn"
          >
            {isReading ? "Reading..." : "Read Once"}
          </button>

          {readError && (
            <div
              className="debug-result-box error"
              style={{ marginTop: "1rem" }}
            >
              <div className="result-title">Error</div>
              <div className="error-text">{readError}</div>
            </div>
          )}
          {readResult && !readError && (
            <>
              <div className="result-title" style={{ marginTop: "1rem" }}>
                Reading
              </div>
              <ReadingDisplay reading={readResult} />
            </>
          )}
        </div>

        {/* Live Stream */}
        <div className="card">
          <div className="card-header">
            <h2>Live Stream</h2>
            {streaming && (
              <span className="status-badge connected">Streaming</span>
            )}
          </div>

          <button
            onClick={handleStreamToggle}
            disabled={isTogglingStream || (!streaming && !connected)}
            className={streaming ? "secondary-btn" : "primary-btn"}
          >
            {isTogglingStream
              ? streaming
                ? "Stopping..."
                : "Starting..."
              : streaming
                ? "Stop Stream"
                : "Start Stream"}
          </button>

          {streamError && (
            <div className="error-message" style={{ marginTop: "1rem" }}>
              {streamError}
            </div>
          )}
          {streaming && !lastReading && (
            <p className="no-printers">Waiting for readings...</p>
          )}
          {streaming && lastReading && <ReadingDisplay reading={lastReading} />}
        </div>

        {/* Last Reading */}
        <div className="card">
          <h2>Last Reading</h2>
          {lastReading ? (
            <ReadingDisplay reading={lastReading} />
          ) : (
            <p className="no-printers">No reading yet.</p>
          )}
        </div>
      </main>

      <footer>
        <p>v0.1.0 - Debug UI</p>
      </footer>
    </div>
  );
};

export default DebugScale;
