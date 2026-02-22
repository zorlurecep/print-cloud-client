import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-shell';
import './index.css';
import StatusCard from './components/StatusCard';
import PrinterCard from './components/PrinterCard';
import DebugPrinter from './components/DebugPrinter';
import DebugScale from './components/DebugScale';

type ConnectionStatus = 'connected' | 'disconnected' | 'connecting' | 'error' | 'authenticating';

function App() {
  const [response, setResponse] = useState<string>('');
  const [connectionStatus, setConnectionStatus] = useState<ConnectionStatus>('disconnected');
  const [platform, setPlatform] = useState<string>('Detecting...');
  const [isLoading, setIsLoading] = useState<boolean>(false);
  const [serverResponse, setServerResponse] = useState<string>('');
  const [printJobStatus, setPrintJobStatus] = useState<string>('');
  const [isAuthenticated, setIsAuthenticated] = useState<boolean>(false);
  const [showDebugUI, setShowDebugUI] = useState<boolean>(false);
  const [showScaleDebugUI, setShowScaleDebugUI] = useState<boolean>(false);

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
      if (event.payload === 'connected') {
        setConnectionStatus('connected');
      } else if (event.payload === 'disconnected') {
        setConnectionStatus('disconnected');
      }
    });

    // Listen for WebSocket messages from Rust backend
    const unlistenMessage = listen<string>('ws-message', (event) => {
      console.log('WS Message:', event.payload);

      try {
        const message = JSON.parse(event.payload);

        // Check for AUTH_RESULT with "tokens matched" (lowercase type)
        if (message.type === 'auth_result' && message.payload?.message === 'tokens matched') {
          setServerResponse('✓ Authentication successful - Tokens matched!');
          setConnectionStatus('connected');
        } else {
          setServerResponse(event.payload);
        }
      } catch {
        setServerResponse(event.payload);
      }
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
    setConnectionStatus('connecting');

    try {
      // First get the hello message from Rust backend
      console.log('Step 1: Getting hello message...');
      const helloMessage = await invoke<string>('greet', { name: 'World' });
      console.log('Step 1 complete:', helloMessage);
      setResponse(helloMessage);

      // Connect via Rust backend
      console.log('Step 2: Connecting...');
      const connectResult = await invoke<string>('connect');
      console.log('Step 2 complete:', connectResult);
      // Status will be updated via the ws-status event

      // Send the hello message to the server
      console.log('Step 3: Sending message...');
      const sendResult = await invoke<string>('send_message', { message: helloMessage });
      console.log('Step 3 complete:', sendResult);

    } catch (error: unknown) {
      console.error('Error occurred:', error);
      const errorMsg = error instanceof Error ? error.message : String(error);
      setServerResponse(`Error: ${errorMsg}`);
      setConnectionStatus('error');
    } finally {
      setIsLoading(false);
    }
  };

  const disconnect = async () => {
    try {
      await invoke<string>('disconnect');
      setConnectionStatus('disconnected');
      setServerResponse('');
    } catch (error: unknown) {
      console.error('Disconnect error:', error);
    }
  };

  const handleLogin = async () => {
    console.log('Login button clicked');
    setIsLoading(true);
    setConnectionStatus('authenticating');

    try {
      // Fetch auth URL from config and open in browser
      const authUrl = await invoke<string>('get_auth_url');
      console.log('Opening browser to', authUrl);
      await open(authUrl);
      console.log('Browser opened successfully');
      // Start polling for token
      const token = await invoke<string>('poll_for_token', {
        maxAttempts: 30,  // 60 seconds / 2 seconds = 30 attempts
        intervalMs: 2000
      });

      if (token) {
        setIsAuthenticated(true);
        setConnectionStatus('connecting');

        // Connect to WebSocket with token
        const connectResult = await invoke<string>('connect_with_token', { token });
        console.log('Connected with auth:', connectResult);
        setConnectionStatus('connected');
      } else {
        setConnectionStatus('error');
        setServerResponse('Login timeout - no token received');
      }
    } catch (error: unknown) {
      console.error('Login error:', error);
      const errorMsg = error instanceof Error ? error.message : String(error);
      setServerResponse(`Login error: ${errorMsg}`);
      setConnectionStatus('error');
    } finally {
      setIsLoading(false);
    }
  };

  // Show debug UI if requested
  if (showDebugUI) {
    return <DebugPrinter onBack={() => setShowDebugUI(false)} />;
  }
  if (showScaleDebugUI) {
    return <DebugScale onBack={() => setShowScaleDebugUI(false)} />;
  }

  return (
    <div className="container">
      <header>
        <h1>Print Cloud Client</h1>
        <p className="subtitle">Desktop Gateway</p>
      </header>

      <main>
        <div className="card">
          <h2>Authentication</h2>
          {!isAuthenticated ? (
            <>
              <p>Click the button to login via browser</p>
              <button
                onClick={handleLogin}
                disabled={isLoading}
                className="primary-btn"
              >
                {isLoading ? 'Waiting for login...' : 'Login'}
              </button>
            </>
          ) : (
            <p className="response-text">✓ Authenticated</p>
          )}
        </div>

        {isAuthenticated && (
          <>
            <div className="card">
              <h2>Connection Test</h2>
              <p>Click the button to send a hello message to the server via WebSocket.</p>

              <div className="button-row">
                <button
                  onClick={sendToServer}
                  disabled={isLoading || connectionStatus === 'connected'}
                  className="primary-btn"
                >
                  {isLoading ? 'Sending...' : 'Send Hello to Server'}
                </button>
                {connectionStatus === 'connected' && (
                  <button
                    onClick={disconnect}
                    className="secondary-btn"
                  >
                    Disconnect
                  </button>
                )}
              </div>

              <div className="response-area">
                <div className="message-row">
                  <span className="label">Client:</span>
                  {response ? (
                    <span className={connectionStatus === 'error' ? 'error-text' : 'response-text'}>{response}</span>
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
            </div>

            <PrinterCard onPrintJobStatusChange={setPrintJobStatus} />
          </>
        )}

        <div className="card">
          <div className="button-row">
            <button
              onClick={() => setShowDebugUI(true)}
              className="secondary-btn"
            >
              Debug Printer Backend
            </button>
            <button
              onClick={() => setShowScaleDebugUI(true)}
              className="secondary-btn"
            >
              Debug Scale
            </button>
          </div>
        </div>

        <StatusCard
          connectionStatus={connectionStatus}
          platform={platform}
          printJobStatus={printJobStatus || undefined}
        />
      </main>

      <footer>
        <p>v0.1.0</p>
      </footer>
    </div>
  );
}

export default App;
