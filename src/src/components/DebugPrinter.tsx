import React, { useState, useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { PrinterInfo, DiagnosticsResult } from "../types";

interface TestPrintState {
  isPrinting: boolean;
  jobId: string | null;
  error: string;
}

interface DebugPrinterProps {
  onBack: () => void;
}

const DebugPrinter: React.FC<DebugPrinterProps> = ({ onBack }) => {
  const [printers, setPrinters] = useState<PrinterInfo[]>([]);
  const [defaultPrinter, setDefaultPrinter] = useState<PrinterInfo | null>(
    null,
  );
  const [isLoading, setIsLoading] = useState<boolean>(false);
  const [isRefreshing, setIsRefreshing] = useState<boolean>(false);
  const [error, setError] = useState<string>("");
  const [selectedPrinter, setSelectedPrinter] = useState<string>("");
  const [testPrint, setTestPrint] = useState<TestPrintState>({
    isPrinting: false,
    jobId: null,
    error: "",
  });
  const [customFile, setCustomFile] = useState<File | null>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const [diagnosticsResult, setDiagnosticsResult] =
    useState<DiagnosticsResult | null>(null);
  const [isCollectingDiagnostics, setIsCollectingDiagnostics] =
    useState<boolean>(false);
  const [diagnosticsError, setDiagnosticsError] = useState<string>("");

  useEffect(() => {
    loadPrinters();
  }, []);

  const loadPrinters = async () => {
    setIsRefreshing(true);
    setError("");
    try {
      const printerList = await invoke<PrinterInfo[]>("list_printers");
      setPrinters(printerList);
      if (!selectedPrinter && printerList.length > 0) {
        const def = printerList.find((p) => p.is_default);
        setSelectedPrinter(def?.name ?? printerList[0].name);
      }
    } catch (err: unknown) {
      const errorMsg = err instanceof Error ? err.message : String(err);
      setError(`Failed to load printers: ${errorMsg}`);
    } finally {
      setIsRefreshing(false);
    }
  };

  const handleTestPrint = async () => {
    if (!selectedPrinter) return;
    setTestPrint({ isPrinting: true, jobId: null, error: "" });
    try {
      let jobId: string;
      if (customFile) {
        const buffer = await customFile.arrayBuffer();
        const fileBytes = Array.from(new Uint8Array(buffer));
        jobId = await invoke<string>("print_custom_file", {
          printerName: selectedPrinter,
          fileBytes,
        });
      } else {
        jobId = await invoke<string>("test_print", {
          printerName: selectedPrinter,
        });
      }
      setTestPrint({ isPrinting: false, jobId, error: "" });
    } catch (err: unknown) {
      setTestPrint({
        isPrinting: false,
        jobId: null,
        error: err instanceof Error ? err.message : String(err),
      });
    }
  };

  const handleGetDefaultPrinter = async () => {
    setIsLoading(true);
    setError("");
    try {
      const printer = await invoke<PrinterInfo | null>("get_default_printer");
      setDefaultPrinter(printer);
      if (!printer) setError("No default printer found");
    } catch (err: unknown) {
      const errorMsg = err instanceof Error ? err.message : String(err);
      setError(`Failed to get default printer: ${errorMsg}`);
    } finally {
      setIsLoading(false);
    }
  };

  const handleCollectDiagnostics = async () => {
    setIsCollectingDiagnostics(true);
    setDiagnosticsError("");
    setDiagnosticsResult(null);
    try {
      const result = await invoke<DiagnosticsResult>(
        "collect_printer_diagnostics",
      );
      setDiagnosticsResult(result);
    } catch (err: unknown) {
      const errorMsg = err instanceof Error ? err.message : String(err);
      setDiagnosticsError(`Failed to collect diagnostics: ${errorMsg}`);
    } finally {
      setIsCollectingDiagnostics(false);
    }
  };

  const getStateColor = (state: string): string => {
    switch (state) {
      case "Idle":
        return "var(--success-color)";
      case "Processing":
        return "#fbbf24";
      case "Stopped":
        return "var(--error-color)";
      default:
        return "var(--text-secondary)";
    }
  };

  return (
    <div className="debug-container">
      <header>
        <h1>Printer Backend Debug</h1>
      </header>

      <main>
        <div className="card">
          <button onClick={onBack} className="secondary-btn">
            ← Back to Main
          </button>
        </div>

        {/* List Printers */}
        <div className="card">
          <div className="card-header">
            <h2>List Printers</h2>
            <button
              onClick={loadPrinters}
              disabled={isRefreshing}
              className="refresh-btn"
              title="Refresh printer list"
            >
              {isRefreshing ? "..." : "Refresh"}
            </button>
          </div>

          {error && <div className="error-message">{error}</div>}

          {printers.length === 0 && !isRefreshing ? (
            <p className="no-printers">No printers found.</p>
          ) : (
            <div className="debug-printer-list">
              {printers.map((printer, idx) => (
                <div key={idx} className="debug-printer-card">
                  <div className="printer-name-row">
                    <span className="printer-name">{printer.name}</span>
                    {printer.is_default && (
                      <span className="default-badge">Default</span>
                    )}
                  </div>
                  <div className="debug-detail-row">
                    <span className="debug-label">UUID:</span>
                    <span className="debug-value mono">
                      {printer.uuid ?? "null"}
                    </span>
                  </div>
                  <div className="debug-detail-row">
                    <span className="debug-label">State:</span>
                    <span
                      className="debug-value state-badge"
                      style={{ color: getStateColor(printer.state) }}
                    >
                      {printer.state}
                    </span>
                  </div>
                  <div className="debug-detail-row">
                    <span className="debug-label">Model:</span>
                    <span className="debug-value">
                      {printer.make_and_model || "—"}
                    </span>
                  </div>
                  <div className="debug-detail-row">
                    <span className="debug-label">URI:</span>
                    <span
                      className="debug-value mono"
                      style={{ fontSize: "0.85em", wordBreak: "break-all" }}
                    >
                      {printer.device_uri || "—"}
                    </span>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Test Print */}
        <div className="card">
          <h2>Test Print</h2>
          <p className="subtitle">Send a test page to a printer</p>

          <div className="printer-select-wrapper">
            <select
              value={selectedPrinter}
              onChange={(e) => setSelectedPrinter(e.target.value)}
              className="printer-select"
              disabled={printers.length === 0 || testPrint.isPrinting}
            >
              {printers.length === 0 && (
                <option value="">No printers found</option>
              )}
              {printers.map((p) => (
                <option key={p.name} value={p.name}>
                  {p.name}
                  {p.is_default ? " (Default)" : ""}
                </option>
              ))}
            </select>
          </div>

          {/* Optional custom file */}
          <div style={{ marginTop: "0.75rem" }}>
            <input
              ref={fileInputRef}
              type="file"
              accept="application/pdf,.pdf"
              style={{ display: "none" }}
              onChange={(e) => setCustomFile(e.target.files?.[0] ?? null)}
            />
            <div className="button-row">
              <button
                onClick={() => fileInputRef.current?.click()}
                disabled={testPrint.isPrinting}
                className="secondary-btn"
              >
                {customFile ? "Change File" : "Choose PDF…"}
              </button>
              {customFile && (
                <button
                  onClick={() => {
                    setCustomFile(null);
                    if (fileInputRef.current) fileInputRef.current.value = "";
                  }}
                  className="secondary-btn"
                  disabled={testPrint.isPrinting}
                >
                  ✕ Clear
                </button>
              )}
            </div>
            {customFile && (
              <p
                style={{
                  marginTop: "0.4rem",
                  fontSize: "0.85em",
                  color: "var(--text-secondary)",
                }}
              >
                {customFile.name} ({(customFile.size / 1024).toFixed(1)} KB)
              </p>
            )}
            {!customFile && (
              <p
                style={{
                  marginTop: "0.4rem",
                  fontSize: "0.85em",
                  color: "var(--text-secondary)",
                }}
              >
                No file selected — will send built-in test page
              </p>
            )}
          </div>

          <button
            onClick={handleTestPrint}
            disabled={testPrint.isPrinting || !selectedPrinter}
            className="primary-btn"
            style={{ marginTop: "0.75rem" }}
          >
            {testPrint.isPrinting
              ? "Printing..."
              : customFile
                ? `Print "${customFile.name}"`
                : "Send Test Page"}
          </button>

          {testPrint.error && (
            <div className="error-message" style={{ marginTop: "0.75rem" }}>
              {testPrint.error}
            </div>
          )}
          {testPrint.jobId && !testPrint.error && (
            <div className="debug-result-box" style={{ marginTop: "0.75rem" }}>
              <div className="result-title">Job Submitted</div>
              <div className="debug-detail-row">
                <span className="debug-label">Job ID:</span>
                <span className="debug-value mono">{testPrint.jobId}</span>
              </div>
            </div>
          )}
        </div>

        {/* Get Default Printer */}
        <div className="card">
          <h2>Get Default Printer</h2>
          <button
            onClick={handleGetDefaultPrinter}
            disabled={isLoading}
            className="primary-btn"
          >
            {isLoading ? "Fetching..." : "Get Default Printer"}
          </button>

          {defaultPrinter && (
            <div className="debug-result-box">
              <div className="result-title">Default Printer Found:</div>
              <div className="debug-detail-row">
                <span className="debug-label">Name:</span>
                <span className="debug-value">{defaultPrinter.name}</span>
              </div>
              <div className="debug-detail-row">
                <span className="debug-label">UUID:</span>
                <span className="debug-value mono">
                  {defaultPrinter.uuid ?? "null"}
                </span>
              </div>
              <div className="debug-detail-row">
                <span className="debug-label">State:</span>
                <span
                  className="debug-value state-badge"
                  style={{ color: getStateColor(defaultPrinter.state) }}
                >
                  {defaultPrinter.state}
                </span>
              </div>
              <div className="debug-detail-row">
                <span className="debug-label">Model:</span>
                <span className="debug-value">
                  {defaultPrinter.make_and_model || "—"}
                </span>
              </div>
            </div>
          )}
        </div>

        {/* Printer Diagnostics */}
        <div className="card">
          <h2>Printer Diagnostics</h2>
          <button
            onClick={handleCollectDiagnostics}
            disabled={isCollectingDiagnostics}
            className="primary-btn"
          >
            {isCollectingDiagnostics ? "Collecting..." : "Collect Diagnostics"}
          </button>

          {diagnosticsError && (
            <div className="error-message">{diagnosticsError}</div>
          )}

          {diagnosticsResult && (
            <div className="debug-result-box">
              <div className="result-title">
                Diagnostics Collected Successfully!
              </div>
              <div className="debug-detail-row">
                <span className="debug-label">File Path:</span>
                <span
                  className="debug-value mono"
                  style={{ fontSize: "0.85em", wordBreak: "break-all" }}
                >
                  {diagnosticsResult.file_path}
                </span>
              </div>
              <div className="debug-detail-row">
                <span className="debug-label">Printers Found:</span>
                <span className="debug-value">
                  {diagnosticsResult.printer_count}
                </span>
              </div>
              <div className="debug-detail-row">
                <span className="debug-label">Collection Time:</span>
                <span className="debug-value">
                  {diagnosticsResult.collection_duration_ms}ms
                </span>
              </div>
            </div>
          )}
        </div>
      </main>

      <footer>
        <p>v0.1.0 - Debug UI</p>
      </footer>
    </div>
  );
};

export default DebugPrinter;
