import React from 'react';
import type { ConnectionStatus } from '../types';

interface StatusCardProps {
  connectionStatus: ConnectionStatus;
  platform: string;
  printJobStatus?: string;
}

const StatusCard: React.FC<StatusCardProps> = ({ connectionStatus, platform, printJobStatus }) => {
  const statusMap: Record<ConnectionStatus, { text: string; cls: string }> = {
    connected:     { text: 'Connected',     cls: 'connected' },
    disconnected:  { text: 'Disconnected',  cls: 'disconnected' },
    connecting:    { text: 'Connecting',    cls: 'connecting' },
    authenticating:{ text: 'Authenticating',cls: 'connecting' },
    reconnecting:  { text: 'Reconnecting',  cls: 'connecting' },
    failed:        { text: 'Failed',        cls: 'error' },
    error:         { text: 'Error',         cls: 'error' },
  };

  const { text, cls } = statusMap[connectionStatus] ?? { text: connectionStatus, cls: 'disconnected' };

  return (
    <div className="card status-card">
      <div className="status-row">
        <span>Connection</span>
        <span className={`status-badge ${cls}`}>{text}</span>
      </div>
      <div className="status-row">
        <span>Platform</span>
        <span id="platform-info">{platform}</span>
      </div>
      {printJobStatus && (
        <div className="status-row">
          <span>Print Job</span>
          <span className={`status-badge ${printJobStatus === 'success' ? 'connected' : printJobStatus === 'error' ? 'error' : 'disconnected'}`}>
            {printJobStatus}
          </span>
        </div>
      )}
    </div>
  );
};

export default StatusCard;
