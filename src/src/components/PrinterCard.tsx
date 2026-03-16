import React, { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { PrinterInfo } from "../types";

interface PrinterCardProps {
  onPrintJobStatusChange: (status: string) => void;
}

const PrinterCard: React.FC<PrinterCardProps> = ({
  onPrintJobStatusChange: _onPrintJobStatusChange,
}) => {
  const [printers, setPrinters] = useState<PrinterInfo[]>([]);
  const [selectedPrinter, setSelectedPrinter] = useState<string>("");
  const [isRefreshing, setIsRefreshing] = useState<boolean>(false);
  const [error, setError] = useState<string>("");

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
        const defaultPrinter = printerList.find((p) => p.is_default);
        setSelectedPrinter(defaultPrinter?.name ?? printerList[0].name);
      }
    } catch (err: unknown) {
      const errorMsg = err instanceof Error ? err.message : String(err);
      setError(errorMsg);
      console.error("Failed to load printers:", errorMsg);
    } finally {
      setIsRefreshing(false);
    }
  };

  const selectedInfo = printers.find((p) => p.name === selectedPrinter) ?? null;

  const stateColor = (state: string): string => {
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
    <div className="card">
      <div className="card-header">
        <h2>Printers</h2>
        <div className="header-actions">
          <span className="printer-count">{printers.length}</span>
          <button
            onClick={loadPrinters}
            disabled={isRefreshing}
            className="refresh-btn"
            title="Refresh printer list"
          >
            {isRefreshing ? "..." : "Refresh"}
          </button>
        </div>
      </div>

      {error && <div className="error-message">{error}</div>}

      {printers.length === 0 && !isRefreshing ? (
        <p className="no-printers">No printers found on this device.</p>
      ) : (
        <>
          <div className="printer-select-wrapper">
            <select
              value={selectedPrinter}
              onChange={(e) => setSelectedPrinter(e.target.value)}
              className="printer-select"
              disabled={printers.length === 0}
            >
              {printers.map((printer) => (
                <option key={printer.name} value={printer.name}>
                  {printer.name}
                  {printer.is_default ? " (Default)" : ""}
                </option>
              ))}
            </select>
          </div>

          {selectedInfo && (
            <div className="printer-details">
              <div className="detail-row">
                <span className="detail-label">Model:</span>
                <span className="detail-value">
                  {selectedInfo.make_and_model || "Unknown"}
                </span>
              </div>
              <div className="detail-row">
                <span className="detail-label">Connection:</span>
                <span
                  className="detail-value detail-uri"
                  title={selectedInfo.device_uri || "Unknown"}
                >
                  {selectedInfo.device_uri
                    ? selectedInfo.device_uri.split("://")[0]
                    : "Unknown"}
                </span>
              </div>
              <div className="detail-row">
                <span className="detail-label">Status:</span>
                <span
                  className="detail-value"
                  style={{ color: stateColor(selectedInfo.state) }}
                >
                  {selectedInfo.state}
                </span>
              </div>
              {!selectedInfo.is_accepting_jobs && (
                <div className="detail-row">
                  <span className="detail-label">Jobs:</span>
                  <span
                    className="detail-value"
                    style={{ color: "var(--error-color)" }}
                  >
                    Not accepting
                  </span>
                </div>
              )}
            </div>
          )}
        </>
      )}
    </div>
  );
};

export default PrinterCard;
