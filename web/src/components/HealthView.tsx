import { useQuery } from '@tanstack/react-query';
import { api } from '../api';

interface HealthViewProps {
  projectId: string;
  onSelectIssue: (key: string) => void;
}

function fmtDays(val: number | null): string {
  if (val === null) return 'n/a';
  if (val < 1) return `${(val * 24).toFixed(1)}h`;
  return `${val.toFixed(1)}d`;
}

export function HealthView({ projectId, onSelectIssue }: HealthViewProps) {
  const healthQuery = useQuery({
    queryKey: ['health', projectId],
    queryFn: () => api.projectHealth(projectId),
    enabled: Boolean(projectId),
  });

  const data = healthQuery.data;

  if (healthQuery.isLoading || !data) {
    return <p className="empty-state">Loading flow metrics...</p>;
  }

  return (
    <div className="health-layout">
      <section className="metric-strip" aria-label="Flow health metrics">
        <div className="metric-cell">
          <span className="metric-label">Completed sample</span>
          <strong className="metric-value">{data.completed_count}</strong>
          <span className="metric-note">
            {data.sle_ready
              ? 'SLE thresholds active'
              : `Need ${Math.max(0, 10 - data.completed_count)} more for SLE`}
          </span>
        </div>

        <div className="metric-cell">
          <span className="metric-label">50th / 85th / 95th cycle time</span>
          <strong className="metric-value">
            {fmtDays(data.p50_days)} / {fmtDays(data.p85_days)} / {fmtDays(data.p95_days)}
          </strong>
          <span className="metric-note">Exact Type-7 percentiles from issue_events</span>
        </div>

        <div className="metric-cell">
          <span className="metric-label">Carryover rate</span>
          <strong className="metric-value">
            {(data.carryover_rate * 100).toFixed(0)}%
          </strong>
          <span className="metric-note">Tickets rolled over across sprints</span>
        </div>
      </section>

      <section className="list-panel" aria-label="Active WIP">
        <div className="column-head">
          <h3 className="column-title">Active work in progress</h3>
          <span className="count-num">{data.aging_wip.length}</span>
        </div>
        {data.aging_wip.length === 0 ? (
          <p className="empty-state">No tickets currently in progress or in review.</p>
        ) : (
          data.aging_wip.map((item) => (
            <div
              key={item.key}
              className={`list-row ${item.is_aging ? 'is-selected' : ''}`}
            >
              <button
                type="button"
                className="list-row-main"
                onClick={() => onSelectIssue(item.key)}
              >
                <span className="issue-key">{item.key}</span>
                <span className="list-row-title">{item.title}</span>
                <span className="priority-text">
                  {item.status.replace('_', ' ')}
                </span>
              </button>
              <div className="list-row-actions">
                <span
                  className={item.is_aging ? 'lease-text' : 'issue-key'}
                >
                  {fmtDays(item.elapsed_days)}
                  {item.is_aging ? ' · exceeds 85th SLE' : ''}
                </span>
              </div>
            </div>
          ))
        )}
      </section>
    </div>
  );
}
