import React from 'react';

interface StatusCardProps {
    status: 'connected' | 'disconnected' | 'error';
    platform: string;
}

const StatusCard: React.FC<StatusCardProps> = ({ status, platform }) => {
    let statusText = 'Disconnected';
    let statusClass = 'status-badge disconnected';

    if (status === 'connected') {
        statusText = 'Connected';
        statusClass = 'status-badge connected';
    } else if (status === 'error') {
        statusText = 'Error';
        statusClass = 'status-badge error';
    }

    return (
        <div className="card status-card">
            <div className="status-row">
                <span>Status</span>
                <span className={statusClass}>{statusText}</span>
            </div>
            <div className="status-row">
                <span>Platform</span>
                <span id="platform-info">{platform}</span>
            </div>
        </div>
    );
};

export default StatusCard;
