import { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-shell";
import "./index.css";
import StatusCard from "./components/StatusCard";
import PrinterCard from "./components/PrinterCard";
import DebugPrinter from "./components/DebugPrinter";
import DebugScale from "./components/DebugScale";
import type {
  ConnectionStatus,
  AuthResult,
  PrintSuccessEvent,
  PrintErrorEvent,
} from "./types";

function App() {
  const [appMode, setAppMode] = useState<"dev" | "release" | null>(null);
  const [connectionStatus, setConnectionStatus] =
    useState<ConnectionStatus>("disconnected");
  const [platform, setPlatform] = useState<string>("Detecting...");
  const [isLoading, setIsLoading] = useState<boolean>(false);
  const [isAuthenticated, setIsAuthenticated] = useState<boolean>(false);
  const [loginError, setLoginError] = useState<string>("");
  const [printJobStatus, setPrintJobStatus] = useState<string>("");
  const [showDebugUI, setShowDebugUI] = useState<boolean>(false);
  const [showScaleDebugUI, setShowScaleDebugUI] = useState<boolean>(false);

  useEffect(() => {
    // Detect platform
    const ua = navigator.userAgent.toLowerCase();
    if (ua.includes("mac")) setPlatform("macOS");
    else if (ua.includes("win")) setPlatform("Windows");
    else setPlatform("Unknown");

    // Determine build mode (release = minimal UI, dev = full debug UI)
    invoke<string>("get_app_mode").then((mode) => {
      setAppMode(mode as "dev" | "release");
    });

    const unlistenFns: Array<() => void> = [];

    (async () => {
      // ws-status: "connected" | "disconnected" | "reconnecting:<N>" | "failed"
      const unlistenStatus = await listen<string>("ws-status", (event) => {
        const payload = event.payload;
        if (payload === "connected") {
          setConnectionStatus("connected");
        } else if (payload === "disconnected") {
          setConnectionStatus("disconnected");
        } else if (payload.startsWith("reconnecting:")) {
          setConnectionStatus("reconnecting");
        } else if (payload === "failed") {
          setConnectionStatus("failed");
        }
      });
      unlistenFns.push(unlistenStatus);

      // auth-result: emitted by the backend after the server confirms auth
      const unlistenAuth = await listen<AuthResult>("auth-result", (event) => {
        if (event.payload.success) {
          setIsAuthenticated(true);
          setConnectionStatus("connected");
        } else {
          setLoginError(event.payload.message ?? "Authentication failed");
          setConnectionStatus("error");
        }
      });
      unlistenFns.push(unlistenAuth);

      // Poll get_auth_status briefly to catch auto-connect that completed before
      // the auth-result listener above was registered (race condition on startup).
      for (let i = 0; i < 10; i++) {
        await new Promise((r) => setTimeout(r, 300));
        const authenticated = await invoke<boolean>("get_auth_status");
        if (authenticated) {
          setIsAuthenticated(true);
          setConnectionStatus("connected");
          break;
        }
      }

      // print job outcomes emitted by process_print_job
      const unlistenPrintSuccess = await listen<PrintSuccessEvent>(
        "print-success",
        () => {
          setPrintJobStatus("success");
        },
      );
      unlistenFns.push(unlistenPrintSuccess);

      const unlistenPrintError = await listen<PrintErrorEvent>(
        "print-error",
        () => {
          setPrintJobStatus("error");
        },
      );
      unlistenFns.push(unlistenPrintError);
    })();

    return () => {
      unlistenFns.forEach((fn) => fn());
    };
  }, []);

  // In release mode: hide window after successful login
  useEffect(() => {
    if (appMode === "release" && isAuthenticated) {
      invoke("hide_window").catch(console.error);
    }
  }, [appMode, isAuthenticated]);

  const handleLogin = async () => {
    setIsLoading(true);
    setLoginError("");
    setConnectionStatus("authenticating");

    try {
      const authUrl = await invoke<string>("get_auth_url");
      await open(authUrl);

      const token = await invoke<string>("poll_for_token");

      if (token) {
        setConnectionStatus("connecting");
        await invoke<string>("connect_with_token", { token });
        // isAuthenticated and connectionStatus are updated via auth-result event
      } else {
        setConnectionStatus("error");
        setLoginError("Login timeout — no token received");
      }
    } catch (error: unknown) {
      const errorMsg = error instanceof Error ? error.message : String(error);
      setLoginError(`Login error: ${errorMsg}`);
      setConnectionStatus("error");
    } finally {
      setIsLoading(false);
    }
  };

  const handleDisconnect = async () => {
    try {
      await invoke<string>("disconnect");
      setConnectionStatus("disconnected");
      setIsAuthenticated(false);
    } catch (error: unknown) {
      console.error("Disconnect error:", error);
    }
  };

  // Dev-only debug screens
  if (appMode === "dev" && showDebugUI) {
    return <DebugPrinter onBack={() => setShowDebugUI(false)} />;
  }
  if (appMode === "dev" && showScaleDebugUI) {
    return <DebugScale onBack={() => setShowScaleDebugUI(false)} />;
  }

  // Release UI: login or authenticated state
  if (appMode === "release") {
    return (
      <div className="container">
        <header>
          <h1>Print Cloud Client</h1>
          <p className="subtitle">Desktop Gateway</p>
        </header>

        <main>
          <div className="card">
            {isAuthenticated ? (
              <div className="button-row">
                <p className="response-text">Connected</p>
                <button onClick={handleDisconnect} className="secondary-btn">
                  Logout
                </button>
              </div>
            ) : (
              <>
                {loginError && (
                  <div className="error-message">{loginError}</div>
                )}
                <button
                  onClick={handleLogin}
                  disabled={isLoading}
                  className="primary-btn"
                >
                  {isLoading ? "Waiting for login..." : "Login"}
                </button>
              </>
            )}
          </div>
        </main>
      </div>
    );
  }

  // Dev UI: full debug interface (also shown while appMode is still loading)
  return (
    <div className="container">
      <header>
        <h1>Print Cloud Client</h1>
        <p className="subtitle">Desktop Gateway</p>
      </header>

      <main>
        {/* Authentication */}
        <div className="card">
          <h2>Authentication</h2>
          {!isAuthenticated ? (
            <>
              <p>Click the button to login via browser</p>
              {loginError && <div className="error-message">{loginError}</div>}
              <button
                onClick={handleLogin}
                disabled={isLoading}
                className="primary-btn"
              >
                {isLoading ? "Waiting for login..." : "Login"}
              </button>
            </>
          ) : (
            <div className="button-row">
              <p className="response-text">✓ Authenticated</p>
              <button onClick={handleDisconnect} className="secondary-btn">
                Disconnect
              </button>
            </div>
          )}
        </div>

        {/* Printers — only shown once authenticated */}
        {isAuthenticated && (
          <PrinterCard onPrintJobStatusChange={setPrintJobStatus} />
        )}

        {/* Debug tools */}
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
