import React, { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

interface DebugScaleProps {
  onBack: () => void;
}

interface ScaleStatusPayload {
  connected: boolean;
  streaming: boolean;
  stream_id: string | null;
}

interface ScaleReadingPayload {
  weight: number;
  unit: string;
  status: string;
  stream_id: string | null;
  timestamp: string;
}

function formatTime(iso: string): string {
  try {
    const d = new Date(iso);
    const hh = String(d.getHours()).padStart(2, '0');
    const mm = String(d.getMinutes()).padStart(2, '0');
    const ss = String(d.getSeconds()).padStart(2, '0');
    const ms = String(d.getMilliseconds()).padStart(3, '0');
    return `${hh}:${mm}:${ss}.${ms}`;
  } catch {
    return iso;
  }
}

function statusColor(status: string): string {
  switch (status) {
    case 'stable':    return 'var(--success-color)';
    case 'in_motion': return '#fbbf24';
    case 'zero':      return 'var(--text-secondary)';
    default:          return 'var(--error-color)';
  }
}

const DebugScale: React.FC<DebugScaleProps> = ({ onBack }) => {
  const [connected, setConnected]           = useState<boolean>(false);
  const [streaming, setStreaming]           = useState<boolean>(false);
  const [streamId, setStreamId]             = useState<string | null>(null);

  const [isReading, setIsReading]           = useState<boolean>(false);
  const [readResult, setReadResult]         = useState<ScaleReadingPayload | null>(null);
  const [readError, setReadError]           = useState<string>('');

  const [isTogglingStream, setIsTogglingStream] = useState<boolean>(false);
  const [streamError, setStreamError]       = useState<string>('');

  const [lastReading, setLastReading]       = useState<ScaleReadingPayload | null>(null);

  // ── Mount: fetch initial state + subscribe to Tauri events ──────────────
  //
  // Uses the async-IIFE + mounted-flag pattern to avoid a React 18 StrictMode
  // race. `listen()` is async — the unlisten function is only available after
  // the Promise resolves. StrictMode mounts → unmounts → remounts, and the
  // simple `.then(fn => fn())` cleanup can fire *after* the second mount
  // registers new listeners, accidentally unregistering them. Awaiting inside
  // an IIFE and storing unlisten refs synchronously prevents that race.
  useEffect(() => {
    let mounted = true;
    const unlistenFns: Array<() => void> = [];

    (async () => {
      try {
        const unlistenStatus = await listen<ScaleStatusPayload>('scale_status', (event) => {
          console.log('Debug Scale: scale_status', event.payload);
          setConnected(event.payload.connected);
          setStreaming(event.payload.streaming);
          setStreamId(event.payload.stream_id);
          if (!event.payload.streaming) {
            setLastReading(null);
          }
        });
        if (!mounted) { unlistenStatus(); return; }
        unlistenFns.push(unlistenStatus);

        const unlistenReading = await listen<ScaleReadingPayload>('scale_reading', (event) => {
          console.log('Debug Scale: scale_reading', event.payload);
          setLastReading(event.payload);
        });
        if (!mounted) { unlistenReading(); return; }
        unlistenFns.push(unlistenReading);

        // Fetch initial state only after both listeners are live so we cannot
        // miss a scale_status event that fires between setup steps.
        const status = await invoke<ScaleStatusPayload>('get_scale_status');
        console.log('Debug Scale: get_scale_status =>', status);
        if (mounted) {
          setConnected(status.connected);
          setStreaming(status.streaming);
          setStreamId(status.stream_id);
        }
      } catch (err) {
        console.error('Debug Scale: setup failed:', err);
      }
    })();

    return () => {
      mounted = false;
      unlistenFns.forEach(fn => fn());
    };
  }, []);

  // ── Read Once ────────────────────────────────────────────────────────────
  const handleReadOnce = async () => {
    setIsReading(true);
    setReadError('');
    setReadResult(null);
    try {
      console.log('Debug Scale: Calling scale_read...');
      const result = await invoke<ScaleReadingPayload>('scale_read', { timeoutMs: 5000 });
      console.log('Debug Scale: scale_read result:', result);
      setReadResult(result);
      setLastReading(result);
    } catch (err: unknown) {
      const errorMsg = err instanceof Error ? err.message : String(err);
      console.error('Debug Scale: scale_read error:', errorMsg);
      setReadError(errorMsg);
    } finally {
      setIsReading(false);
    }
  };

  // ── Stream Toggle ────────────────────────────────────────────────────────
  const handleStreamToggle = async () => {
    setIsTogglingStream(true);
    setStreamError('');
    try {
      if (!streaming) {
        console.log('Debug Scale: Calling scale_stream_start...');
        const id = await invoke<string>('scale_stream_start', { intervalMs: 200 });
        console.log('Debug Scale: stream started, id:', id);
        setStreamId(id);
        setStreaming(true);
      } else {
        if (!streamId) return;
        console.log('Debug Scale: Calling scale_stream_stop, id:', streamId);
        await invoke<string>('scale_stream_stop', { streamId });
        console.log('Debug Scale: stream stopped');
        setStreaming(false);
        setStreamId(null);
      }
    } catch (err: unknown) {
      const errorMsg = err instanceof Error ? err.message : String(err);
      console.error('Debug Scale: stream toggle error:', errorMsg);
      setStreamError(errorMsg);
    } finally {
      setIsTogglingStream(false);
    }
  };

  return (
    <div className="debug-container">
      <header>
        <h1>Scale Debug</h1>
        <p className="subtitle">Dymo MS10 / M25 USB HID</p>
      </header>

      <main>
        {/* Back Button */}
        <div className="card">
          <button onClick={onBack} className="secondary-btn">
            ← Back to Main
          </button>
        </div>

        {/* 1. Status Indicator */}
        <div className="card">
          <h2>Scale Status</h2>
          <div className="backend-info">
            <span className="backend-label">Device</span>
            <span
              className={`status-badge ${connected ? 'connected' : 'disconnected'}`}
            >
              {connected ? 'Connected' : 'Disconnected'}
            </span>
          </div>
        </div>

        {/* 2. Read Once */}
        <div className="card">
          <h2>Read Once</h2>
          <p className="subtitle">Wait for a stable reading (5 s timeout)</p>
          <button
            onClick={handleReadOnce}
            disabled={isReading || !connected}
            className="primary-btn"
          >
            {isReading ? 'Reading...' : 'Read Once'}
          </button>

          {readError && (
            <div className="debug-result-box error" style={{ marginTop: '1rem' }}>
              <div className="result-title">Error</div>
              <div className="error-text">{readError}</div>
            </div>
          )}

          {readResult && !readError && (
            <div className="debug-result-box">
              <div className="result-title">Reading</div>
              <div className="debug-detail-row">
                <span className="debug-label">Weight:</span>
                <span className="debug-value">
                  {readResult.weight} {readResult.unit}
                </span>
              </div>
              <div className="debug-detail-row">
                <span className="debug-label">Status:</span>
                <span
                  className="debug-value state-badge"
                  style={{ color: statusColor(readResult.status) }}
                >
                  {readResult.status}
                </span>
              </div>
              <div className="debug-detail-row">
                <span className="debug-label">Time:</span>
                <span className="debug-value mono">{formatTime(readResult.timestamp)}</span>
              </div>
            </div>
          )}
        </div>

        {/* 3. Stream Toggle */}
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
            className={streaming ? 'secondary-btn' : 'primary-btn'}
          >
            {isTogglingStream
              ? (streaming ? 'Stopping...' : 'Starting...')
              : (streaming ? 'Stop Stream' : 'Start Stream')}
          </button>

          {streamError && (
            <div className="error-message" style={{ marginTop: '1rem' }}>
              {streamError}
            </div>
          )}

          {streaming && !lastReading && (
            <p className="no-printers">Waiting for readings...</p>
          )}

          {streaming && lastReading && (
            <div className="debug-result-box">
              <div className="debug-detail-row">
                <span className="debug-label">Weight:</span>
                <span className="debug-value">{lastReading.weight} {lastReading.unit}</span>
              </div>
              <div className="debug-detail-row">
                <span className="debug-label">Status:</span>
                <span
                  className="debug-value state-badge"
                  style={{ color: statusColor(lastReading.status) }}
                >
                  {lastReading.status}
                </span>
              </div>
              <div className="debug-detail-row">
                <span className="debug-label">Time:</span>
                <span className="debug-value mono">{formatTime(lastReading.timestamp)}</span>
              </div>
            </div>
          )}
        </div>

        {/* 4. Last Reading */}
        <div className="card">
          <h2>Last Reading</h2>
          {lastReading ? (
            <div className="debug-result-box">
              <div className="debug-detail-row">
                <span className="debug-label">Weight:</span>
                <span className="debug-value">
                  {lastReading.weight} {lastReading.unit}
                </span>
              </div>
              <div className="debug-detail-row">
                <span className="debug-label">Status:</span>
                <span
                  className="debug-value state-badge"
                  style={{ color: statusColor(lastReading.status) }}
                >
                  {lastReading.status}
                </span>
              </div>
              <div className="debug-detail-row">
                <span className="debug-label">Time:</span>
                <span className="debug-value mono">{formatTime(lastReading.timestamp)}</span>
              </div>
            </div>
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
