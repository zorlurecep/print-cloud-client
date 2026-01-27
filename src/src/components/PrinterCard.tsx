import React, { useState, useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

interface PrinterInfo {
    id: string;
    name: string;
    driver: string | null;
    uri: string | null;
    is_default: boolean;
    is_shared: boolean;
    status: string;
}

interface PrinterListChangedEvent {
    printers: PrinterInfo[];
    added: PrinterInfo[];
    removed: string[];
}

interface PrintJobResponse {
    job_id: string;
    success: boolean;
    error: string | null;
}

interface PrinterCardProps {
    onPrintJobStatusChange: (status: string) => void;
}

const PrinterCard: React.FC<PrinterCardProps> = ({ onPrintJobStatusChange }) => {
    const [printers, setPrinters] = useState<PrinterInfo[]>([]);
    const [selectedPrinter, setSelectedPrinter] = useState<string>('');
    const [isLoading, setIsLoading] = useState<boolean>(false);
    const [isRefreshing, setIsRefreshing] = useState<boolean>(false);
    const [error, setError] = useState<string>('');

    // Use ref to track selectedPrinter in event handlers without causing re-subscriptions
    const selectedPrinterRef = useRef<string>(selectedPrinter);

    // Keep ref in sync with state
    useEffect(() => {
        selectedPrinterRef.current = selectedPrinter;
    }, [selectedPrinter]);

    // Initial load - runs only once on mount
    useEffect(() => {
        loadPrinters();
    }, []);

    // Event listener setup - runs only once on mount
    useEffect(() => {
        // Listen for printer list changes from the backend monitor
        const unlistenChanged = listen<PrinterListChangedEvent>('printer-list-changed', (event) => {
            console.log('Printer list changed:', event.payload);
            const { printers: newPrinters, added, removed } = event.payload;

            setPrinters(newPrinters);

            // Auto-select default printer if current selection was removed or none selected
            const currentSelected = selectedPrinterRef.current;
            if (removed.includes(currentSelected) || !currentSelected) {
                const defaultPrinter = newPrinters.find(p => p.is_default);
                setSelectedPrinter(defaultPrinter?.id || newPrinters[0]?.id || '');
            }

            // Show notification for changes (not on initial load)
            if (added.length > 0) {
                console.log('Printers added:', added.map(p => p.name).join(', '));
            }
            if (removed.length > 0) {
                console.log('Printers removed:', removed.join(', '));
            }
        });

        // Listen for individual printer added events
        const unlistenAdded = listen<{ printer: PrinterInfo }>('printer-added', (event) => {
            console.log('Printer added:', event.payload.printer.name);
        });

        // Listen for individual printer removed events
        const unlistenRemoved = listen<string>('printer-removed', (event) => {
            console.log('Printer removed:', event.payload);
        });

        // Cleanup listeners on unmount
        return () => {
            unlistenChanged.then(fn => fn());
            unlistenAdded.then(fn => fn());
            unlistenRemoved.then(fn => fn());
        };
    }, []);

    const loadPrinters = async () => {
        setIsRefreshing(true);
        setError('');
        try {
            const printerList = await invoke<PrinterInfo[]>('list_printers');
            setPrinters(printerList);

            // Auto-select default printer if none selected
            if (!selectedPrinter && printerList.length > 0) {
                const defaultPrinter = printerList.find(p => p.is_default);
                setSelectedPrinter(defaultPrinter?.id || printerList[0].id);
            }
        } catch (err: unknown) {
            const errorMsg = err instanceof Error ? err.message : String(err);
            setError(errorMsg);
            console.error('Failed to load printers:', errorMsg);
        } finally {
            setIsRefreshing(false);
        }
    };

    const handleTestPrint = async () => {
        if (!selectedPrinter) {
            setError('Please select a printer');
            return;
        }

        setIsLoading(true);
        setError('');
        onPrintJobStatusChange('sending');

        try {
            const result = await invoke<PrintJobResponse>('test_print', {
                printerId: selectedPrinter
            });

            if (result.success) {
                onPrintJobStatusChange('success');
            } else {
                onPrintJobStatusChange('error');
                setError(result.error || 'Print job failed');
            }
        } catch (err: unknown) {
            const errorMsg = err instanceof Error ? err.message : String(err);
            setError(errorMsg);
            onPrintJobStatusChange('error');
            console.error('Test print failed:', errorMsg);
        } finally {
            setIsLoading(false);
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
                        {isRefreshing ? '...' : 'Refresh'}
                    </button>
                </div>
            </div>

            {error && (
                <div className="error-message">
                    {error}
                </div>
            )}

            {printers.length === 0 && !isRefreshing ? (
                <p className="no-printers">No printers found on this device.</p>
            ) : (
                <>
                    <div className="printer-select-wrapper">
                        <select
                            value={selectedPrinter}
                            onChange={(e) => setSelectedPrinter(e.target.value)}
                            className="printer-select"
                            disabled={isLoading || printers.length === 0}
                        >
                            {printers.map((printer) => (
                                <option key={printer.id} value={printer.id}>
                                    {printer.name} {printer.is_default ? '(Default)' : ''}
                                </option>
                            ))}
                        </select>
                    </div>

                    {selectedPrinter && (
                        <div className="printer-details">
                            {(() => {
                                const printer = printers.find(p => p.id === selectedPrinter);
                                if (!printer) return null;
                                return (
                                    <>
                                        <div className="detail-row">
                                            <span className="detail-label">Driver:</span>
                                            <span className="detail-value">{printer.driver || 'Unknown'}</span>
                                        </div>
                                        <div className="detail-row">
                                            <span className="detail-label">Connection:</span>
                                            <span className="detail-value detail-uri" title={printer.uri || 'Unknown'}>
                                                {printer.uri ? printer.uri.split('://')[0] : 'Unknown'}
                                            </span>
                                        </div>
                                        <div className="detail-row">
                                            <span className="detail-label">Status:</span>
                                            <span className={`detail-value status-${printer.status}`}>
                                                {printer.status}
                                            </span>
                                        </div>
                                        {printer.is_shared && (
                                            <div className="detail-row">
                                                <span className="detail-label">Shared:</span>
                                                <span className="detail-value shared-badge">Yes</span>
                                            </div>
                                        )}
                                    </>
                                );
                            })()}
                        </div>
                    )}

                    <button
                        onClick={handleTestPrint}
                        disabled={isLoading || !selectedPrinter}
                        className="primary-btn test-print-btn"
                    >
                        {isLoading ? 'Printing...' : 'Test Print'}
                    </button>
                </>
            )}
        </div>
    );
};

export default PrinterCard;
