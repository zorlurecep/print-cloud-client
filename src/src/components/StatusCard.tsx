import React from 'react';

interface StatusCardProps {
    connectionStatus: 'connected' | 'disconnected' | 'connecting' | 'error' | 'authenticating';
    platform: string;
    printJobStatus?: string;
}

const StatusCard: React.FC<StatusCardProps> = ({ connectionStatus, platform, printJobStatus }) => {
    let statusText = 'Disconnected';
    let statusClass = 'status-badge disconnected';

    if (connectionStatus === 'connected') {
        statusText = 'Connected';
        statusClass = 'status-badge connected';
    } else if (connectionStatus === 'connecting') {
        statusText = 'Connecting';
        statusClass = 'status-badge connecting';
    } else if (connectionStatus === 'authenticating') {
        statusText = 'Authenticating';
        statusClass = 'status-badge connecting';
    } else if (connectionStatus === 'error') {
        statusText = 'Error';
        statusClass = 'status-badge error';
    }

    return (
        <div className="card status-card">
            <div className="status-row">
                <span>Connection</span>
                <span className={statusClass}>{statusText}</span>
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
