import { useQuery } from '@tanstack/react-query';
import { api } from '../api';

interface HealthViewProps {
  projectId: string;
  activeSprintId: string | null;
  onSelectIssue: (key: string) => void;
}

function fmtDays(val: number | null): string {
  if (val === null) return 'n/a';
  if (val < 1) return `${(val * 24).toFixed(1)}h`;
  return `${val.toFixed(1)}d`;
}

export function HealthView({
  projectId,
  activeSprintId,
  onSelectIssue,
}: HealthViewProps) {
  const healthQuery = useQuery({
    queryKey: ['health', projectId],
    queryFn: () => api.projectHealth(projectId),
    enabled: Boolean(projectId),
  });

  const burndownQuery = useQuery({
    queryKey: ['burndown', activeSprintId],
    queryFn: () => api.sprintBurndown(activeSprintId!),
    enabled: Boolean(activeSprintId),
  });

  const data = healthQuery.data;
  const bd = burndownQuery.data;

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

      {bd && bd.points.length > 0 ? (
        <section className="burndown-panel" aria-label="Sprint burndown chart">
          <div className="column-head">
            <h3 className="column-title">
              Sprint burndown · {bd.sprint_name}
            </h3>
            <span className="count-num">
              {bd.completed_issues}/{bd.total_issues} tickets ·{' '}
              {bd.completed_points}/{bd.total_points} pts done
            </span>
          </div>
          <div className="burndown-body">
            {(() => {
              const w = 640;
              const h = 180;
              const pad = 24;
              const maxY = Math.max(bd.total_points, 1);
              const maxX = Math.max(bd.points.length - 1, 1);
              const x = (i: number) => pad + (i / maxX) * (w - pad * 2);
              const y = (v: number) => h - pad - (v / maxY) * (h - pad * 2);
              const idealLine = bd.points
                .map((p, i) => `${x(i).toFixed(1)},${y(p.ideal_points).toFixed(1)}`)
                .join(' ');
              const actualLine = bd.points
                .map((p, i) => `${x(i).toFixed(1)},${y(p.remaining_points).toFixed(1)}`)
                .join(' ');
              return (
                <svg
                  viewBox={`0 0 ${w} ${h}`}
                  className="burndown-svg"
                  role="img"
                  aria-label={`Burndown chart for ${bd.sprint_name}`}
                >
                  <line x1={pad} y1={pad} x2={pad} y2={h - pad} stroke="var(--rule-strong)" strokeWidth="1" />
                  <line x1={pad} y1={h - pad} x2={w - pad} y2={h - pad} stroke="var(--rule-strong)" strokeWidth="1" />
                  <polyline
                    fill="none"
                    stroke="var(--ink-muted)"
                    strokeWidth="1.5"
                    strokeDasharray="4 4"
                    points={idealLine}
                  />
                  <polyline
                    fill="none"
                    stroke="var(--accent)"
                    strokeWidth="2.5"
                    points={actualLine}
                  />
                  {bd.points.map((p, i) => (
                    <circle
                      key={p.day}
                      cx={x(i)}
                      cy={y(p.remaining_points)}
                      r="3.5"
                      fill="var(--accent)"
                    />
                  ))}
                </svg>
              );
            })()}
            <div className="burndown-legend">
              <span>Dashed: ideal pace</span>
              <span className="lease-text">Solid: remaining points</span>
            </div>
          </div>
        </section>
      ) : null}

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
