import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import './index.css';
import StatusCard from './components/StatusCard';

function App() {
  const [response, setResponse] = useState<string>('');
  const [status, setStatus] = useState<'connected' | 'disconnected' | 'error'>('disconnected');
  const [platform, setPlatform] = useState<string>('Detecting...');
  const [isLoading, setIsLoading] = useState<boolean>(false);

  useEffect(() => {
    // Detect platform
    const ua = navigator.userAgent.toLowerCase();
    if (ua.includes('mac')) setPlatform('macOS');
    else if (ua.includes('win')) setPlatform('Windows');
    else if (ua.includes('linux')) setPlatform('Linux');
    else setPlatform('Unknown');
  }, []);

  const testConnection = async () => {
    setIsLoading(true);
    setStatus('disconnected');
    setResponse('');

    try {
      const res = await invoke<string>('greet', { name: 'World' });
      setResponse(res);
      setStatus('connected');
    } catch (error) {
      console.error('IPC Error:', error);
      setResponse(`Error: ${error}`);
      setStatus('error');
    } finally {
      setIsLoading(false);
    }
  };

  return (
    <div className="container">
      <header>
        <h1>Print Cloud Client</h1>
        <p className="subtitle">Desktop Gateway</p>
      </header>

      <main>
        <div className="card">
          <h2>Connection Test</h2>
          <p>Click the button to test the Rust backend connection.</p>

          <button
            onClick={testConnection}
            disabled={isLoading}
            className="primary-btn"
          >
            {isLoading ? 'Testing...' : 'Test Connection'}
          </button>

          <div className="response-area">
            {response ? (
              // Use a class based on status if needed, or just display text
              <span className={status === 'error' ? 'error-text' : 'response-text'}>{response}</span>
            ) : (
              <span className="placeholder">Response will appear here...</span>
            )}
          </div>
        </div>

        <StatusCard status={status} platform={platform} />
      </main>

      <footer>
        <p>v0.1.0</p>
      </footer>
    </div>
  );
}

export default App;
