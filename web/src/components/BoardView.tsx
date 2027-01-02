import { useEffect, useRef, useState, type FormEvent } from 'react';
import {
  draggable,
  dropTargetForElements,
} from '@atlaskit/pragmatic-drag-and-drop/element/adapter';
import type { Issue, IssueStatus } from '../api';

const BOARD_COLUMNS: { status: IssueStatus; label: string }[] = [
  { status: 'todo', label: 'Todo' },
  { status: 'in_progress', label: 'In progress' },
  { status: 'in_review', label: 'In review' },
  { status: 'done', label: 'Done' },
];

interface BoardViewProps {
  issues: Issue[];
  epicTitles?: Map<string, string>;
  onSelectIssue: (key: string) => void;
  onMoveIssue: (args: {
    key: string;
    status: IssueStatus;
    before_issue_id?: string | null;
    after_issue_id?: string | null;
    expected_updated_at: number;
  }) => void;
  onQuickAdd: (status: IssueStatus, title: string) => void;
}

export function BoardView({
  issues,
  epicTitles,
  onSelectIssue,
  onMoveIssue,
  onQuickAdd,
}: BoardViewProps) {
  return (
    <div className="board-grid">
      {BOARD_COLUMNS.map((col) => {
        const colIssues = issues.filter((i) => i.status === col.status);
        return (
          <BoardColumn
            key={col.status}
            status={col.status}
            label={col.label}
            issues={colIssues}
            epicTitles={epicTitles}
            onSelectIssue={onSelectIssue}
            onMoveIssue={onMoveIssue}
            onQuickAdd={onQuickAdd}
          />
        );
      })}
    </div>
  );
}

interface BoardColumnProps {
  status: IssueStatus;
  label: string;
  issues: Issue[];
  epicTitles?: Map<string, string>;
  onSelectIssue: (key: string) => void;
  onMoveIssue: BoardViewProps['onMoveIssue'];
  onQuickAdd: (status: IssueStatus, title: string) => void;
}

function BoardColumn({
  status,
  label,
  issues,
  epicTitles,
  onSelectIssue,
  onMoveIssue,
  onQuickAdd,
}: BoardColumnProps) {
  const ref = useRef<HTMLDivElement>(null);
  const [isOver, setIsOver] = useState(false);
  const [adding, setAdding] = useState(false);
  const [quickTitle, setQuickTitle] = useState('');

  const handleQuickSubmit = (e: FormEvent) => {
    e.preventDefault();
    const trimmed = quickTitle.trim();
    if (!trimmed) return;
    onQuickAdd(status, trimmed);
    setQuickTitle('');
    setAdding(false);
  };

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    return dropTargetForElements({
      element: el,
      getData: () => ({ type: 'column', status }),
      onDragEnter: () => setIsOver(true),
      onDragLeave: () => setIsOver(false),
      onDrop: ({ source, location }) => {
        setIsOver(false);
        const cardHit = location.current.dropTargets.some(
          (t) => t.data.type === 'card',
        );
        if (cardHit) return;
        const issue = source.data.issue as Issue | undefined;
        if (!issue) return;
        const last = issues.filter((i) => i.id !== issue.id).at(-1);
        onMoveIssue({
          key: issue.key,
          status,
          after_issue_id: last?.id ?? null,
          before_issue_id: null,
          expected_updated_at: issue.updated_at,
        });
      },
    });
  }, [issues, onMoveIssue, status]);

  return (
    <section
      ref={ref}
      className={`column ${isOver ? 'is-over' : ''}`}
      aria-label={label}
    >
      <div className="column-head">
        <h3 className="column-title">
          <span className="status-bar" data-status={status} aria-hidden="true" />
          {label}
        </h3>
        <span className="count-num">{issues.length}</span>
      </div>

      <div className="card-list">
        {issues.map((issue, idx) => (
          <IssueCard
            key={issue.id}
            issue={issue}
            epicTitle={issue.epic_id ? epicTitles?.get(issue.epic_id) ?? null : null}
            prevIssueId={idx > 0 ? issues[idx - 1].id : null}
            onSelect={() => onSelectIssue(issue.key)}
            onDropBefore={(dragged) => {
              if (dragged.id === issue.id) return;
              onMoveIssue({
                key: dragged.key,
                status,
                after_issue_id: idx > 0 ? issues[idx - 1].id : null,
                before_issue_id: issue.id,
                expected_updated_at: dragged.updated_at,
              });
            }}
          />
        ))}
      </div>

      <div className="column-foot">
        {adding ? (
          <form onSubmit={handleQuickSubmit} className="quick-add-form">
            <input
              autoFocus
              value={quickTitle}
              onChange={(e) => setQuickTitle(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Escape') {
                  setAdding(false);
                  setQuickTitle('');
                }
              }}
              placeholder={`Add to ${label}...`}
              aria-label={`New ticket in ${label}`}
            />
            <div className="quick-add-actions">
              <button type="submit" className="btn-primary">
                Add
              </button>
              <button
                type="button"
                className="btn-text"
                onClick={() => {
                  setAdding(false);
                  setQuickTitle('');
                }}
              >
                Cancel
              </button>
            </div>
          </form>
        ) : (
          <button
            type="button"
            className="column-add-btn"
            onClick={() => setAdding(true)}
          >
            + Add ticket
          </button>
        )}
      </div>
    </section>
  );
}

interface IssueCardProps {
  issue: Issue;
  epicTitle: string | null;
  prevIssueId: string | null;
  onSelect: () => void;
  onDropBefore: (dragged: Issue) => void;
}

function IssueCard({ issue, epicTitle, onSelect, onDropBefore }: IssueCardProps) {
  const ref = useRef<HTMLButtonElement>(null);
  const [dragging, setDragging] = useState(false);
  const [dropTarget, setDropTarget] = useState(false);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;

    const cleanupDrag = draggable({
      element: el,
      getInitialData: () => ({ type: 'card', issue }),
      onDragStart: () => setDragging(true),
      onDrop: () => setDragging(false),
    });

    const cleanupDrop = dropTargetForElements({
      element: el,
      getData: () => ({ type: 'card', issueId: issue.id }),
      onDragEnter: () => setDropTarget(true),
      onDragLeave: () => setDropTarget(false),
      onDrop: ({ source }) => {
        setDropTarget(false);
        const dragged = source.data.issue as Issue | undefined;
        if (dragged) onDropBefore(dragged);
      },
    });

    return () => {
      cleanupDrag();
      cleanupDrop();
    };
  }, [issue, onDropBefore]);

  const leaseActive =
    issue.leased_by &&
    issue.lease_expires_at &&
    issue.lease_expires_at > Date.now();

  return (
    <button
      ref={ref}
      type="button"
      className={`issue-card ${dragging ? 'is-dragging' : ''} ${dropTarget ? 'is-drop-target' : ''}`}
      onClick={onSelect}
    >
      <div className="card-top">
        <span className="card-top-left">
          <span className="type-code" data-type={issue.issue_type}>
            {(issue.issue_type || 'task').toUpperCase()}
          </span>
          <span className="issue-key">{issue.key}</span>
        </span>
        <span className="priority-text" data-priority={issue.priority}>
          {issue.priority}
        </span>
      </div>
      <p className="card-title">{issue.title}</p>
      {epicTitle ? (
        <div className="card-epic-row">
          <span className="epic-tag">{epicTitle}</span>
        </div>
      ) : null}
      {(issue.dod_total > 0 ||
        issue.subtask_total > 0 ||
        issue.tags.length > 0 ||
        leaseActive ||
        issue.story_points !== null ||
        issue.assignee_dev ||
        issue.assignee_reviewer ||
        issue.assignee_qa ||
        issue.carried_count > 0 ||
        issue.added_mid_sprint) ? (
        <div className="card-meta">
          {issue.story_points !== null ? (
            <span>{issue.story_points} pts</span>
          ) : null}
          {issue.tags.map((t) => (
            <span key={t}>#{t}</span>
          ))}
          {issue.subtask_total > 0 ? (
            <span>
              Sub {issue.subtask_done}/{issue.subtask_total}
            </span>
          ) : null}
          {issue.assignee_dev ? <span>dev:{issue.assignee_dev}</span> : null}
          {issue.assignee_reviewer ? (
            <span>rev:{issue.assignee_reviewer}</span>
          ) : null}
          {issue.assignee_qa ? <span>qa:{issue.assignee_qa}</span> : null}
          {issue.dod_total > 0 ? (
            <span>
              DoD {issue.dod_done}/{issue.dod_total}
            </span>
          ) : null}
          {leaseActive ? (
            <span className="lease-text">leased:{issue.leased_by}</span>
          ) : null}
          {issue.carried_count > 0 ? (
            <span>carried x{issue.carried_count}</span>
          ) : null}
          {issue.added_mid_sprint ? <span>mid-sprint</span> : null}
        </div>
      ) : null}
    </button>
  );
}
