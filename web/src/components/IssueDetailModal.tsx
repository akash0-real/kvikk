import { useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  api,
  type IssuePriority,
  type IssueStatus,
  type Sprint,
} from '../api';
import { ModalDialog } from './ModalDialog';

interface IssueDetailModalProps {
  issueKey: string | null;
  sprints: Sprint[];
  onClose: () => void;
  onNotify: (msg: string) => void;
}

export function IssueDetailModal({
  issueKey,
  sprints,
  onClose,
  onNotify,
}: IssueDetailModalProps) {
  const qc = useQueryClient();
  const [newDod, setNewDod] = useState('');
  const [voterName, setVoterName] = useState(() => {
    try {
      return localStorage.getItem('kvikk-voter') || 'me';
    } catch {
      return 'me';
    }
  });
  const [draftTitle, setDraftTitle] = useState<string | null>(null);
  const [draftDesc, setDraftDesc] = useState<string | null>(null);
  const [draftDev, setDraftDev] = useState<string | null>(null);
  const [draftReviewer, setDraftReviewer] = useState<string | null>(null);
  const [draftQa, setDraftQa] = useState<string | null>(null);

  const detailQuery = useQuery({
    queryKey: ['issue', issueKey],
    queryFn: () => api.getIssue(issueKey!),
    enabled: Boolean(issueKey),
  });

  const detail = detailQuery.data;

  const invalidateAll = () => {
    qc.invalidateQueries({ queryKey: ['issues'] });
    if (issueKey) qc.invalidateQueries({ queryKey: ['issue', issueKey] });
  };

  const updateMut = useMutation({
    mutationFn: (patch: Parameters<typeof api.updateIssue>[1]) =>
      api.updateIssue(issueKey!, patch),
    onSuccess: () => {
      invalidateAll();
      setDraftTitle(null);
      setDraftDesc(null);
      setDraftDev(null);
      setDraftReviewer(null);
      setDraftQa(null);
      onNotify('Ticket updated');
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const addDodMut = useMutation({
    mutationFn: (label: string) => api.addDod(issueKey!, label),
    onSuccess: () => {
      setNewDod('');
      invalidateAll();
    },
  });

  const toggleDodMut = useMutation({
    mutationFn: ({ id, checked }: { id: string; checked: boolean }) =>
      api.toggleDod(id, checked),
    onSuccess: () => invalidateAll(),
  });

  const deleteDodMut = useMutation({
    mutationFn: (id: string) => api.deleteDod(id),
    onSuccess: () => invalidateAll(),
  });

  const releaseMut = useMutation({
    mutationFn: () => api.releaseLease(issueKey!),
    onSuccess: () => {
      invalidateAll();
      onNotify('Agent lease released');
    },
  });

  const votePokerMut = useMutation({
    mutationFn: (points: number) =>
      api.castPokerVote(issueKey!, voterName.trim() || 'me', points),
    onSuccess: () => {
      invalidateAll();
      onNotify('Estimate vote recorded');
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const pokerStateMut = useMutation({
    mutationFn: (body: {
      revealed?: boolean;
      reset?: boolean;
      apply_points?: number | null;
    }) => api.setPokerState(issueKey!, body),
    onSuccess: () => invalidateAll(),
    onError: (err: Error) => onNotify(err.message),
  });

  const handleSaveText = (e: FormEvent) => {
    e.preventDefault();
    if (!detail) return;
    updateMut.mutate({
      title: draftTitle ?? detail.issue.title,
      description: draftDesc ?? detail.issue.description,
      assignee_dev: draftDev !== null ? draftDev || null : undefined,
      assignee_reviewer:
        draftReviewer !== null ? draftReviewer || null : undefined,
      assignee_qa: draftQa !== null ? draftQa || null : undefined,
      expected_updated_at: detail.issue.updated_at,
    });
  };

  const handleAddDod = (e: FormEvent) => {
    e.preventDefault();
    if (!newDod.trim()) return;
    addDodMut.mutate(newDod.trim());
  };

  const leaseActive =
    detail?.issue.leased_by &&
    detail.issue.lease_expires_at &&
    detail.issue.lease_expires_at > Date.now();

  return (
    <ModalDialog
      open={Boolean(issueKey)}
      title={detail ? `${detail.issue.key}` : 'Loading ticket'}
      onClose={() => {
        setDraftTitle(null);
        setDraftDesc(null);
        setDraftDev(null);
        setDraftReviewer(null);
        setDraftQa(null);
        onClose();
      }}
    >
      {detailQuery.isLoading || !detail ? (
        <p className="empty-state">Loading ticket details...</p>
      ) : (
        <>
          <form onSubmit={handleSaveText} className="field">
            <label htmlFor="detail-title">Title</label>
            <input
              id="detail-title"
              value={draftTitle ?? detail.issue.title}
              onChange={(e) => setDraftTitle(e.target.value)}
            />

            <div className="field-row">
              <div className="field">
                <label htmlFor="detail-status">Status</label>
                <select
                  id="detail-status"
                  value={detail.issue.status}
                  onChange={(e) =>
                    updateMut.mutate({
                      status: e.target.value as IssueStatus,
                      expected_updated_at: detail.issue.updated_at,
                    })
                  }
                >
                  <option value="triage">Triage</option>
                  <option value="todo">Todo</option>
                  <option value="in_progress">In progress</option>
                  <option value="in_review">In review</option>
                  <option value="done">Done</option>
                  <option value="declined">Declined</option>
                </select>
              </div>

              <div className="field">
                <label htmlFor="detail-priority">Priority</label>
                <select
                  id="detail-priority"
                  value={detail.issue.priority}
                  onChange={(e) =>
                    updateMut.mutate({
                      priority: e.target.value as IssuePriority,
                      expected_updated_at: detail.issue.updated_at,
                    })
                  }
                >
                  <option value="low">Low</option>
                  <option value="medium">Medium</option>
                  <option value="high">High</option>
                  <option value="urgent">Urgent</option>
                </select>
              </div>

              <div className="field">
                <label htmlFor="detail-sprint">Sprint</label>
                <select
                  id="detail-sprint"
                  value={detail.issue.sprint_id ?? ''}
                  onChange={(e) =>
                    updateMut.mutate({
                      sprint_id: e.target.value || null,
                      expected_updated_at: detail.issue.updated_at,
                    })
                  }
                >
                  <option value="">Backlog</option>
                  {sprints.map((s) => (
                    <option key={s.id} value={s.id}>
                      {s.name} ({s.status})
                    </option>
                  ))}
                </select>
              </div>
            </div>

            <div className="field-row">
              <div className="field">
                <label htmlFor="detail-dev">Dev owner</label>
                <input
                  id="detail-dev"
                  value={draftDev ?? detail.issue.assignee_dev ?? ''}
                  onChange={(e) => setDraftDev(e.target.value)}
                  placeholder="Unassigned"
                />
              </div>
              <div className="field">
                <label htmlFor="detail-reviewer">Reviewer</label>
                <input
                  id="detail-reviewer"
                  value={draftReviewer ?? detail.issue.assignee_reviewer ?? ''}
                  onChange={(e) => setDraftReviewer(e.target.value)}
                  placeholder="Unassigned"
                />
              </div>
              <div className="field">
                <label htmlFor="detail-qa">QA owner</label>
                <input
                  id="detail-qa"
                  value={draftQa ?? detail.issue.assignee_qa ?? ''}
                  onChange={(e) => setDraftQa(e.target.value)}
                  placeholder="Unassigned"
                />
              </div>
            </div>

            <label htmlFor="detail-desc">Description (Markdown)</label>
            <textarea
              id="detail-desc"
              value={draftDesc ?? detail.issue.description}
              onChange={(e) => setDraftDesc(e.target.value)}
              placeholder="Write acceptance criteria or notes..."
            />

            {(draftTitle !== null ||
              draftDesc !== null ||
              draftDev !== null ||
              draftReviewer !== null ||
              draftQa !== null) && (
              <div>
                <button type="submit" className="btn-primary">
                  Save changes
                </button>
              </div>
            )}
          </form>

          {leaseActive ? (
            <div className="dod-item">
              <span className="lease-text">
                Active lease: {detail.issue.leased_by}
              </span>
              <button
                type="button"
                className="btn-ghost"
                onClick={() => releaseMut.mutate()}
              >
                Release lease
              </button>
            </div>
          ) : null}

          {/* Inline Planning Poker */}
          <div className="field">
            <label>
              Planning poker{' '}
              {detail.issue.story_points !== null
                ? `(${detail.issue.story_points} pts)`
                : '(unestimated)'}
            </label>
            <div className="poker-box">
              <div className="poker-row">
                <input
                  className="poker-voter"
                  value={voterName}
                  onChange={(e) => {
                    setVoterName(e.target.value);
                    try {
                      localStorage.setItem('kvikk-voter', e.target.value);
                    } catch {
                      // Ignore storage errors
                    }
                  }}
                  placeholder="Your name"
                  aria-label="Voter name"
                />
                <div className="poker-cards" role="group" aria-label="Fibonacci points">
                  {[1, 2, 3, 5, 8, 13].map((pt) => {
                    const mine = detail.poker_votes.find(
                      (v) => v.voter === (voterName.trim() || 'me'),
                    );
                    return (
                      <button
                        key={pt}
                        type="button"
                        className={mine?.points === pt ? 'btn-primary' : 'btn-ghost'}
                        onClick={() => votePokerMut.mutate(pt)}
                      >
                        {pt}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="poker-footer">
                <span className="issue-key">
                  {detail.poker_votes.length === 0
                    ? 'No votes yet'
                    : detail.issue.poker_revealed
                      ? detail.poker_votes
                          .map((v) => `${v.voter}:${v.points}`)
                          .join(' · ')
                      : `${detail.poker_votes.length} vote(s) hidden`}
                </span>
                <div className="list-row-actions">
                  {!detail.issue.poker_revealed && detail.poker_votes.length > 0 ? (
                    <button
                      type="button"
                      className="btn-ghost"
                      onClick={() =>
                        pokerStateMut.mutate({ revealed: true })
                      }
                    >
                      Reveal
                    </button>
                  ) : null}
                  {detail.issue.poker_revealed && detail.poker_votes.length > 0 ? (
                    <button
                      type="button"
                      className="btn-primary"
                      onClick={() => {
                        const sorted = [...detail.poker_votes]
                          .map((v) => v.points)
                          .sort((a, b) => a - b);
                        const median = sorted[Math.floor(sorted.length / 2)];
                        pokerStateMut.mutate({
                          revealed: true,
                          apply_points: median,
                        });
                        onNotify(`Applied ${median} pts`);
                      }}
                    >
                      Apply median
                    </button>
                  ) : null}
                  {detail.poker_votes.length > 0 ? (
                    <button
                      type="button"
                      className="btn-text"
                      onClick={() => pokerStateMut.mutate({ reset: true })}
                    >
                      Reset
                    </button>
                  ) : null}
                </div>
              </div>
            </div>
          </div>

          <div className="field">
            <label>
              Definition of done ({detail.issue.dod_done}/{detail.issue.dod_total})
            </label>
            <div className="dod-list">
              {detail.dod_items.map((item) => (
                <div key={item.id} className="dod-item">
                  <label className="dod-check-label">
                    <input
                      type="checkbox"
                      checked={item.checked}
                      onChange={(e) =>
                        toggleDodMut.mutate({
                          id: item.id,
                          checked: e.target.checked,
                        })
                      }
                    />
                    <span>
                      {item.label}
                      {item.proof ? (
                        <span className="dod-proof">Proof: {item.proof}</span>
                      ) : null}
                    </span>
                  </label>
                  <button
                    type="button"
                    className="btn-text"
                    onClick={() => deleteDodMut.mutate(item.id)}
                    aria-label={`Remove ${item.label}`}
                  >
                    Remove
                  </button>
                </div>
              ))}
            </div>

            <form onSubmit={handleAddDod} className="dod-add-row">
              <input
                value={newDod}
                onChange={(e) => setNewDod(e.target.value)}
                placeholder="Add checklist item (e.g. Unit tests pass)"
              />
              <button type="submit" className="btn-ghost">
                Add
              </button>
            </form>
          </div>

          {detail.events.length > 0 ? (
            <div className="event-list">
              <strong>History</strong>
              {detail.events.slice(0, 8).map((ev) => (
                <div key={ev.id}>
                  {ev.actor} {ev.event_type.replace('_', ' ')}
                  {ev.from_value ? ` from ${ev.from_value}` : ''}
                  {ev.to_value ? ` to ${ev.to_value}` : ''}
                </div>
              ))}
            </div>
          ) : null}
        </>
      )}
    </ModalDialog>
  );
}
