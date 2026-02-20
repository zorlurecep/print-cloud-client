import React, { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';

interface PrinterResponse {
  name: string;
  is_default: boolean;
  state: string;
  uuid: string | null;
}

interface DebugPrinterProps {
  onBack: () => void;
}

interface BackendToggleResponse {
  current_mode: string;
  message: string;
}

interface DiagnosticsResponse {
  file_path: string;
  collection_duration_ms: number;
  printer_count: number;
}

const DebugPrinter: React.FC<DebugPrinterProps> = ({ onBack }) => {
  const [printers, setPrinters] = useState<PrinterResponse[]>([]);
  const [defaultPrinter, setDefaultPrinter] = useState<PrinterResponse | null>(null);
  const [isLoading, setIsLoading] = useState<boolean>(false);
  const [isRefreshing, setIsRefreshing] = useState<boolean>(false);
  const [error, setError] = useState<string>('');
  const [testPrintError, setTestPrintError] = useState<string>('');
  const [currentBackend, setCurrentBackend] = useState<string>('Platform');
  const [isTogglingBackend, setIsTogglingBackend] = useState<boolean>(false);
  const [diagnosticsResult, setDiagnosticsResult] = useState<DiagnosticsResponse | null>(null);
  const [isCollectingDiagnostics, setIsCollectingDiagnostics] = useState<boolean>(false);
  const [diagnosticsError, setDiagnosticsError] = useState<string>('');

  useEffect(() => {
    loadPrinters();
    getBackendMode();
  }, []);

  const getBackendMode = async () => {
    try {
      console.log('Debug UI: Calling get_printer_backend_mode...');
      const mode = await invoke<string>('get_printer_backend_mode');
      console.log('Debug UI: Current backend mode:', mode);
      setCurrentBackend(mode);
    } catch (err: unknown) {
      console.error('Debug UI: Failed to get backend mode:', err);
    }
  };

  const loadPrinters = async () => {
    setIsRefreshing(true);
    setError('');
    try {
      console.log('Debug UI: Calling list_printers...');
      const printerList = await invoke<PrinterResponse[]>('list_printers');
      console.log('Debug UI: Received printers:', printerList);
      setPrinters(printerList);
    } catch (err: unknown) {
      const errorMsg = err instanceof Error ? err.message : String(err);
      setError(`Failed to load printers: ${errorMsg}`);
      console.error('Debug UI: Failed to load printers:', errorMsg);
    } finally {
      setIsRefreshing(false);
    }
  };

  const handleGetDefaultPrinter = async () => {
    setIsLoading(true);
    setError('');
    try {
      console.log('Debug UI: Calling get_default_printer...');
      const printer = await invoke<PrinterResponse | null>('get_default_printer');
      console.log('Debug UI: Received default printer:', printer);
      setDefaultPrinter(printer);
      if (!printer) {
        setError('No default printer found');
      }
    } catch (err: unknown) {
      const errorMsg = err instanceof Error ? err.message : String(err);
      setError(`Failed to get default printer: ${errorMsg}`);
      console.error('Debug UI: Failed to get default printer:', errorMsg);
    } finally {
      setIsLoading(false);
    }
  };

  const handleTestPrint = async () => {
    setIsLoading(true);
    setTestPrintError('');
    try {
      console.log('Debug UI: Calling test_print...');
      await invoke<string>('test_print');
    } catch (err: unknown) {
      const errorMsg = err instanceof Error ? err.message : String(err);
      setTestPrintError(errorMsg);
      console.log('Debug UI: test_print returned expected error:', errorMsg);
    } finally {
      setIsLoading(false);
    }
  };

  const handleToggleBackend = async () => {
    setIsTogglingBackend(true);
    try {
      console.log('Debug UI: Toggling printer backend...');
      const response = await invoke<BackendToggleResponse>('toggle_printer_backend');
      console.log('Debug UI: Backend toggled:', response);
      setCurrentBackend(response.current_mode);
      setError(response.message);
      // Refresh printers after toggling backend
      await new Promise(resolve => setTimeout(resolve, 500));
      loadPrinters();
    } catch (err: unknown) {
      const errorMsg = err instanceof Error ? err.message : String(err);
      setError(`Failed to toggle backend: ${errorMsg}`);
      console.error('Debug UI: Failed to toggle backend:', errorMsg);
    } finally {
      setIsTogglingBackend(false);
    }
  };

  const handleCollectDiagnostics = async () => {
    setIsCollectingDiagnostics(true);
    setDiagnosticsError('');
    setDiagnosticsResult(null);
    try {
      console.log('Debug UI: Collecting printer diagnostics...');
      const result = await invoke<DiagnosticsResponse>('collect_printer_diagnostics');
      console.log('Debug UI: Diagnostics collected:', result);
      setDiagnosticsResult(result);
    } catch (err: unknown) {
      const errorMsg = err instanceof Error ? err.message : String(err);
      setDiagnosticsError(`Failed to collect diagnostics: ${errorMsg}`);
      console.error('Debug UI: Failed to collect diagnostics:', errorMsg);
    } finally {
      setIsCollectingDiagnostics(false);
    }
  };

  const getStateColor = (state: string): string => {
    switch (state.toLowerCase()) {
      case 'idle':
        return 'var(--success-color)';
      case 'processing':
        return '#fbbf24';
      case 'stopped':
        return 'var(--error-color)';
      default:
        return 'var(--text-secondary)';
    }
  };

  return (
    <div className="debug-container">
      <header>
        <h1>Printer Backend Debug</h1>
        <p className="subtitle">Testing new printer backend</p>
      </header>

      <main>
        {/* Back Button */}
        <div className="card">
          <button onClick={onBack} className="secondary-btn">
            ← Back to Main
          </button>
        </div>

        {/* Backend Toggle Section */}
        <div className="card">
          <h2>Printer Backend</h2>
          <div className="backend-info">
            <span className="backend-label">Current Backend:</span>
            <span className="backend-value">{currentBackend}</span>
          </div>
          <button
            onClick={handleToggleBackend}
            disabled={isTogglingBackend}
            className="primary-btn"
          >
            {isTogglingBackend ? 'Switching...' : `Switch to ${currentBackend === 'Mock' ? 'Platform' : 'Mock'} Backend`}
          </button>
        </div>

        {/* List Printers Section */}
        <div className="card">
          <div className="card-header">
            <h2>List Printers</h2>
            <button
              onClick={loadPrinters}
              disabled={isRefreshing}
              className="refresh-btn"
              title="Refresh printer list"
            >
              {isRefreshing ? '...' : 'Refresh'}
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
                    {printer.is_default && <span className="default-badge">Default</span>}
                  </div>
                  <div className="debug-detail-row">
                    <span className="debug-label">UUID:</span>
                    <span className="debug-value mono">{printer.uuid || 'null'}</span>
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
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Get Default Printer Section */}
        <div className="card">
          <h2>Get Default Printer</h2>
          <button
            onClick={handleGetDefaultPrinter}
            disabled={isLoading}
            className="primary-btn"
          >
            {isLoading ? 'Fetching...' : 'Get Default Printer'}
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
                <span className="debug-value mono">{defaultPrinter.uuid || 'null'}</span>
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
            </div>
          )}
        </div>

        {/* Test Print Section */}
        <div className="card">
          <h2>Test Print Command</h2>
          <p className="subtitle">Currently not implemented in backend</p>
          <button
            onClick={handleTestPrint}
            disabled={isLoading}
            className="primary-btn"
          >
            {isLoading ? 'Testing...' : 'Test Print'}
          </button>

          {testPrintError && (
            <div className="debug-result-box error">
              <div className="result-title">Expected Error:</div>
              <div className="error-text">{testPrintError}</div>
            </div>
          )}
        </div>

        {/* Printer Diagnostics Section */}
        <div className="card">
          <h2>Printer Diagnostics</h2>
          <p className="subtitle">Collect comprehensive printer system diagnostics</p>
          <button
            onClick={handleCollectDiagnostics}
            disabled={isCollectingDiagnostics}
            className="primary-btn"
          >
            {isCollectingDiagnostics ? 'Collecting...' : 'Collect Diagnostics'}
          </button>

          {diagnosticsError && (
            <div className="error-message">{diagnosticsError}</div>
          )}

          {diagnosticsResult && (
            <div className="debug-result-box">
              <div className="result-title">Diagnostics Collected Successfully!</div>
              <div className="debug-detail-row">
                <span className="debug-label">File Path:</span>
                <span className="debug-value mono" style={{ fontSize: '0.85em', wordBreak: 'break-all' }}>
                  {diagnosticsResult.file_path}
                </span>
              </div>
              <div className="debug-detail-row">
                <span className="debug-label">Printers Found:</span>
                <span className="debug-value">{diagnosticsResult.printer_count}</span>
              </div>
              <div className="debug-detail-row">
                <span className="debug-label">Collection Time:</span>
                <span className="debug-value">{diagnosticsResult.collection_duration_ms}ms</span>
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
