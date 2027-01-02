import { useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  api,
  type Issue,
  type IssuePriority,
  type IssueStatus,
  type IssueType,
  type Sprint,
  type User,
} from '../api';
import { ModalDialog } from './ModalDialog';
import { MarkdownPreview } from './MarkdownPreview';

interface IssueDetailModalProps {
  issueKey: string | null;
  sprints: Sprint[];
  epics: Issue[];
  users: User[];
  currentUser: User | null;
  onClose: () => void;
  onNotify: (msg: string) => void;
}

export function IssueDetailModal({
  issueKey,
  sprints,
  epics,
  users,
  currentUser,
  onClose,
  onNotify,
}: IssueDetailModalProps) {
  const qc = useQueryClient();
  const [newDod, setNewDod] = useState('');
  const [newSubtask, setNewSubtask] = useState('');
  const [newComment, setNewComment] = useState('');
  const [draftTags, setDraftTags] = useState<string | null>(null);
  const [voterName, setVoterName] = useState(() => {
    try {
      return localStorage.getItem('kvikk-voter') || '';
    } catch {
      return '';
    }
  });
  const effectiveActor = voterName.trim() || currentUser?.name || 'me';
  const [draftTitle, setDraftTitle] = useState<string | null>(null);
  const [draftDesc, setDraftDesc] = useState<string | null>(null);
  const [draftDev, setDraftDev] = useState<string | null>(null);
  const [draftReviewer, setDraftReviewer] = useState<string | null>(null);
  const [draftQa, setDraftQa] = useState<string | null>(null);
  const [descMode, setDescMode] = useState<'write' | 'preview'>('write');
  const [confirmDelete, setConfirmDelete] = useState(false);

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
      setDraftTags(null);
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
      api.castPokerVote(issueKey!, effectiveActor, points),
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

  const addSubtaskMut = useMutation({
    mutationFn: (title: string) =>
      api.createIssue({
        project_id: detail!.issue.project_id,
        parent_id: detail!.issue.id,
        sprint_id: detail!.issue.sprint_id,
        status: 'todo',
        title,
      }),
    onSuccess: () => {
      setNewSubtask('');
      invalidateAll();
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const toggleSubtaskMut = useMutation({
    mutationFn: ({ key, done }: { key: string; done: boolean }) =>
      api.updateIssue(key, { status: done ? 'done' : 'todo' }),
    onSuccess: () => invalidateAll(),
  });

  const addCommentMut = useMutation({
    mutationFn: (body: string) =>
      api.addComment(issueKey!, effectiveActor, body),
    onSuccess: () => {
      setNewComment('');
      invalidateAll();
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const deleteCommentMut = useMutation({
    mutationFn: (id: string) => api.deleteComment(id),
    onSuccess: () => invalidateAll(),
  });

  const deleteIssueMut = useMutation({
    mutationFn: () => api.deleteIssue(issueKey!),
    onSuccess: () => {
      const deletedKey = issueKey;
      qc.invalidateQueries({ queryKey: ['issues'] });
      qc.invalidateQueries({ queryKey: ['health'] });
      qc.invalidateQueries({ queryKey: ['burndown'] });
      qc.invalidateQueries({ queryKey: ['retro'] });
      setConfirmDelete(false);
      onClose();
      if (deletedKey) onNotify(`Deleted ${deletedKey}`);
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const handleSaveText = (e: FormEvent) => {
    e.preventDefault();
    if (!detail) return;
    updateMut.mutate({
      title: draftTitle ?? detail.issue.title,
      description: draftDesc ?? detail.issue.description,
      tags:
        draftTags !== null
          ? draftTags
              .split(',')
              .map((t) => t.trim())
              .filter(Boolean)
          : undefined,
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
        setDraftTags(null);
        setDraftDev(null);
        setDraftReviewer(null);
        setDraftQa(null);
        setDescMode('write');
        setConfirmDelete(false);
        onClose();
      }}
      footer={
        detail ? (
          <div className="dialog-foot-spread">
            {confirmDelete ? (
              <div className="delete-confirm">
                <span className="delete-confirm-text">
                  Delete {detail.issue.key} permanently?
                </span>
                <button
                  type="button"
                  className="btn-danger"
                  disabled={deleteIssueMut.isPending}
                  onClick={() => deleteIssueMut.mutate()}
                >
                  Confirm delete
                </button>
                <button
                  type="button"
                  className="btn-text"
                  onClick={() => setConfirmDelete(false)}
                >
                  Cancel
                </button>
              </div>
            ) : (
              <button
                type="button"
                className="btn-text btn-danger-text"
                onClick={() => setConfirmDelete(true)}
              >
                Delete ticket
              </button>
            )}
          </div>
        ) : undefined
      }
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
                <label htmlFor="detail-type">Type</label>
                <select
                  id="detail-type"
                  value={detail.issue.issue_type}
                  onChange={(e) =>
                    updateMut.mutate({
                      issue_type: e.target.value as IssueType,
                      expected_updated_at: detail.issue.updated_at,
                    })
                  }
                >
                  <option value="story">Story</option>
                  <option value="bug">Bug</option>
                  <option value="task">Task</option>
                  <option value="epic">Epic</option>
                </select>
              </div>

              {detail.issue.issue_type !== 'epic' ? (
                <div className="field">
                  <label htmlFor="detail-epic">Epic</label>
                  <select
                    id="detail-epic"
                    value={detail.issue.epic_id ?? ''}
                    onChange={(e) =>
                      updateMut.mutate({
                        epic_id: e.target.value || null,
                        expected_updated_at: detail.issue.updated_at,
                      })
                    }
                  >
                    <option value="">No epic</option>
                    {epics
                      .filter((ep) => ep.id !== detail.issue.id)
                      .map((ep) => (
                        <option key={ep.id} value={ep.id}>
                          {ep.key} {ep.title}
                        </option>
                      ))}
                  </select>
                </div>
              ) : null}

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
            </div>

            <datalist id="workspace-members">
              {users.map((u) => (
                <option key={u.id} value={u.name} />
              ))}
            </datalist>

            <div className="field-row">
              <div className="field">
                <label htmlFor="detail-dev">Dev owner</label>
                <input
                  id="detail-dev"
                  list="workspace-members"
                  value={draftDev ?? detail.issue.assignee_dev ?? ''}
                  onChange={(e) => setDraftDev(e.target.value)}
                  placeholder="Unassigned"
                />
              </div>
              <div className="field">
                <label htmlFor="detail-reviewer">Reviewer</label>
                <input
                  id="detail-reviewer"
                  list="workspace-members"
                  value={draftReviewer ?? detail.issue.assignee_reviewer ?? ''}
                  onChange={(e) => setDraftReviewer(e.target.value)}
                  placeholder="Unassigned"
                />
              </div>
              <div className="field">
                <label htmlFor="detail-qa">QA owner</label>
                <input
                  id="detail-qa"
                  list="workspace-members"
                  value={draftQa ?? detail.issue.assignee_qa ?? ''}
                  onChange={(e) => setDraftQa(e.target.value)}
                  placeholder="Unassigned"
                />
              </div>
            </div>

            <label htmlFor="detail-tags">Tags (comma separated)</label>
            <input
              id="detail-tags"
              value={draftTags ?? detail.issue.tags.join(', ')}
              onChange={(e) => setDraftTags(e.target.value)}
              placeholder="backend, bug, perf"
            />

            <div className="desc-header">
              <label htmlFor="detail-desc">Description (Markdown)</label>
              <div className="mode-toggle" role="tablist" aria-label="Description mode">
                <button
                  type="button"
                  role="tab"
                  aria-selected={descMode === 'write'}
                  onClick={() => setDescMode('write')}
                >
                  Write
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={descMode === 'preview'}
                  onClick={() => setDescMode('preview')}
                >
                  Preview
                </button>
              </div>
            </div>
            {descMode === 'write' ? (
              <textarea
                id="detail-desc"
                value={draftDesc ?? detail.issue.description}
                onChange={(e) => setDraftDesc(e.target.value)}
                placeholder="Write acceptance criteria or notes..."
              />
            ) : (
              <MarkdownPreview source={draftDesc ?? detail.issue.description} />
            )}

            {(draftTitle !== null ||
              draftDesc !== null ||
              draftTags !== null ||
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
                  placeholder={currentUser?.name || 'Your name'}
                  aria-label="Voter name"
                />
                <div className="poker-cards" role="group" aria-label="Fibonacci points">
                  {[1, 2, 3, 5, 8, 13].map((pt) => {
                    const mine = detail.poker_votes.find(
                      (v) => v.voter === effectiveActor,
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

          {/* Subtasks */}
          {!detail.issue.parent_id ? (
            <div className="field">
              <label>
                Subtasks ({detail.issue.subtask_done}/{detail.issue.subtask_total})
              </label>
              {detail.subtasks.length > 0 ? (
                <div className="dod-list">
                  {detail.subtasks.map((sub) => (
                    <div key={sub.id} className="dod-item">
                      <label className="dod-check-label">
                        <input
                          type="checkbox"
                          checked={sub.status === 'done'}
                          onChange={(e) =>
                            toggleSubtaskMut.mutate({
                              key: sub.key,
                              done: e.target.checked,
                            })
                          }
                        />
                        <span>
                          <span className="issue-key">{sub.key}</span> {sub.title}
                        </span>
                      </label>
                    </div>
                  ))}
                </div>
              ) : null}
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  if (newSubtask.trim()) addSubtaskMut.mutate(newSubtask.trim());
                }}
                className="dod-add-row"
              >
                <input
                  value={newSubtask}
                  onChange={(e) => setNewSubtask(e.target.value)}
                  placeholder="Add subtask..."
                />
                <button type="submit" className="btn-ghost">
                  Add
                </button>
              </form>
            </div>
          ) : null}

          {/* Comments */}
          <div className="field">
            <label>Comments ({detail.comments.length})</label>
            {detail.comments.length > 0 ? (
              <div className="dod-list">
                {detail.comments.map((c) => (
                  <div key={c.id} className="dod-item">
                    <div>
                      <strong className="issue-key">{c.author}</strong>
                      <p className="comment-body">{c.body}</p>
                    </div>
                    <button
                      type="button"
                      className="btn-text"
                      onClick={() => deleteCommentMut.mutate(c.id)}
                    >
                      Remove
                    </button>
                  </div>
                ))}
              </div>
            ) : null}
            <form
              onSubmit={(e) => {
                e.preventDefault();
                if (newComment.trim()) addCommentMut.mutate(newComment.trim());
              }}
              className="dod-add-row"
            >
              <input
                value={newComment}
                onChange={(e) => setNewComment(e.target.value)}
                placeholder="Write a comment or blocker note..."
              />
              <button type="submit" className="btn-ghost">
                Post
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
