import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import './index.css';
import StatusCard from './components/StatusCard';

function App() {
  const [response, setResponse] = useState<string>('');
  const [status, setStatus] = useState<'connected' | 'disconnected' | 'error'>('disconnected');
  const [platform, setPlatform] = useState<string>('Detecting...');
  const [isLoading, setIsLoading] = useState<boolean>(false);
  const [wsStatus, setWsStatus] = useState<'connected' | 'disconnected' | 'connecting'>('disconnected');
  const [serverResponse, setServerResponse] = useState<string>('');

  useEffect(() => {
    // Detect platform
    const ua = navigator.userAgent.toLowerCase();
    if (ua.includes('mac')) setPlatform('macOS');
    else if (ua.includes('win')) setPlatform('Windows');
    else if (ua.includes('linux')) setPlatform('Linux');
    else setPlatform('Unknown');

    // Listen for WebSocket status changes from Rust backend
    const unlistenStatus = listen<string>('ws-status', (event) => {
      console.log('WS Status:', event.payload);
      setWsStatus(event.payload as 'connected' | 'disconnected');
      if (event.payload === 'connected') {
        setStatus('connected');
      }
    });

    // Listen for WebSocket messages from Rust backend
    const unlistenMessage = listen<string>('ws-message', (event) => {
      console.log('WS Message:', event.payload);
      setServerResponse(event.payload);
    });

    // Cleanup listeners on unmount
    return () => {
      unlistenStatus.then(fn => fn());
      unlistenMessage.then(fn => fn());
    };
  }, []);

  const sendToServer = async () => {
    setIsLoading(true);
    setServerResponse('');
    setWsStatus('connecting');

    try {
      // First get the hello message from Rust backend
      console.log('Step 1: Getting hello message...');
      const helloMessage = await invoke<string>('greet', { name: 'World' });
      console.log('Step 1 complete:', helloMessage);
      setResponse(helloMessage);
      setStatus('connected');

      // Connect to WebSocket via Rust backend
      console.log('Step 2: Connecting to WebSocket...');
      const connectResult = await invoke<string>('connect_websocket');
      console.log('Step 2 complete:', connectResult);

      // Send the hello message to the server
      console.log('Step 3: Sending message...');
      const sendResult = await invoke<string>('send_message', { message: helloMessage });
      console.log('Step 3 complete:', sendResult);

    } catch (error: unknown) {
      console.error('Error occurred:', error);
      const errorMsg = error instanceof Error ? error.message : String(error);
      setServerResponse(`Error: ${errorMsg}`);
      setStatus('error');
      setWsStatus('disconnected');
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
          <p>Click the button to send a hello message to the server via WebSocket.</p>

          <button
            onClick={sendToServer}
            disabled={isLoading}
            className="primary-btn"
          >
            {isLoading ? 'Sending...' : 'Send Hello to Server'}
          </button>

          <div className="response-area">
            <div className="message-row">
              <span className="label">Client:</span>
              {response ? (
                <span className={status === 'error' ? 'error-text' : 'response-text'}>{response}</span>
              ) : (
                <span className="placeholder">Hello message will appear here...</span>
              )}
            </div>
            <div className="message-row">
              <span className="label">Server:</span>
              {serverResponse ? (
                <span className="response-text server-response">{serverResponse}</span>
              ) : (
                <span className="placeholder">Waiting for server response...</span>
              )}
            </div>
          </div>

          <div className="ws-status">
            WebSocket: <span className={`ws-badge ws-${wsStatus}`}>{wsStatus}</span>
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
