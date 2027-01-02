import { useMemo, useState, type FormEvent } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { api, type Issue, type IssueType, type Sprint } from '../api';
import { ModalDialog } from './ModalDialog';

interface BacklogSprintViewProps {
  projectId: string;
  sprints: Sprint[];
  allIssues: Issue[];
  selectedKeys: string[];
  onToggleSelectKey: (key: string) => void;
  onClearSelected: () => void;
  onSelectIssue: (key: string) => void;
  onNotify: (msg: string) => void;
}

const TYPE_LABEL: Record<IssueType, string> = {
  story: 'STORY',
  bug: 'BUG',
  task: 'TASK',
  epic: 'EPIC',
};

export function BacklogSprintView({
  projectId,
  sprints,
  allIssues,
  selectedKeys,
  onToggleSelectKey,
  onClearSelected,
  onSelectIssue,
  onNotify,
}: BacklogSprintViewProps) {
  const qc = useQueryClient();
  const [selectedEpicId, setSelectedEpicId] = useState<string>('');
  const [newEpicTitle, setNewEpicTitle] = useState('');
  const [inlineDrafts, setInlineDrafts] = useState<Record<string, string>>({});
  const [createSprintOpen, setCreateSprintOpen] = useState(false);
  const [editingSprint, setEditingSprint] = useState<Sprint | null>(null);
  const [completingSprint, setCompletingSprint] = useState<Sprint | null>(null);
  const [rolloverTargetId, setRolloverTargetId] = useState<string>('');

  // Sprint form state
  const [spName, setSpName] = useState('');
  const [spGoal, setSpGoal] = useState('');
  const [spStart, setSpStart] = useState('');
  const [spEnd, setSpEnd] = useState('');

  const invalidate = () => {
    qc.invalidateQueries({ queryKey: ['sprints', projectId] });
    qc.invalidateQueries({ queryKey: ['issues', projectId] });
    qc.invalidateQueries({ queryKey: ['burndown'] });
  };

  const epics = useMemo(
    () =>
      allIssues.filter(
        (i) => i.issue_type === 'epic' && i.status !== 'declined',
      ),
    [allIssues],
  );

  const epicMap = useMemo(() => {
    const map = new Map<string, Issue>();
    for (const ep of epics) map.set(ep.id, ep);
    return map;
  }, [epics]);

  const nonEpicItems = useMemo(
    () =>
      allIssues.filter(
        (i) =>
          !i.parent_id &&
          i.issue_type !== 'epic' &&
          i.status !== 'triage' &&
          i.status !== 'declined' &&
          (!selectedEpicId || i.epic_id === selectedEpicId),
      ),
    [allIssues, selectedEpicId],
  );

  const activeSprint = useMemo(
    () => sprints.find((s) => s.status === 'active') ?? null,
    [sprints],
  );
  const plannedSprints = useMemo(
    () => sprints.filter((s) => s.status === 'planned'),
    [sprints],
  );

  const visibleSprints = useMemo(() => {
    const list: Sprint[] = [];
    if (activeSprint) list.push(activeSprint);
    list.push(...plannedSprints);
    return list;
  }, [activeSprint, plannedSprints]);

  const backlogIssues = useMemo(
    () => nonEpicItems.filter((i) => !i.sprint_id),
    [nonEpicItems],
  );

  const createSprintMut = useMutation({
    mutationFn: () =>
      api.createSprint(
        projectId,
        spName.trim(),
        spGoal.trim(),
        spStart || null,
        spEnd || null,
      ),
    onSuccess: (s) => {
      invalidate();
      setCreateSprintOpen(false);
      setSpName('');
      setSpGoal('');
      setSpStart('');
      setSpEnd('');
      onNotify(`Created ${s.name}`);
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const updateSprintMut = useMutation({
    mutationFn: () =>
      api.updateSprint(editingSprint!.id, {
        name: spName.trim(),
        goal: spGoal.trim(),
        start_date: spStart || null,
        end_date: spEnd || null,
      }),
    onSuccess: (s) => {
      invalidate();
      setEditingSprint(null);
      onNotify(`Updated ${s.name}`);
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const startSprintMut = useMutation({
    mutationFn: (id: string) => api.startSprint(id),
    onSuccess: (s) => {
      invalidate();
      onNotify(`Started ${s.name}`);
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const completeSprintMut = useMutation({
    mutationFn: ({ id, nextId }: { id: string; nextId: string | null }) =>
      api.completeSprint(id, nextId),
    onSuccess: (res) => {
      invalidate();
      setCompletingSprint(null);
      onNotify(
        res.rolled_over > 0
          ? `Sprint completed. Rolled over ${res.rolled_over} unfinished item(s).`
          : 'Sprint completed with zero carryover.',
      );
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const deleteSprintMut = useMutation({
    mutationFn: (id: string) => api.deleteSprint(id),
    onSuccess: () => {
      invalidate();
      onNotify('Sprint deleted; issues returned to backlog');
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const quickCreateMut = useMutation({
    mutationFn: (args: {
      sprint_id: string | null;
      title: string;
      issue_type?: IssueType;
    }) =>
      api.createIssue({
        project_id: projectId,
        sprint_id: args.sprint_id,
        epic_id: selectedEpicId || null,
        issue_type: args.issue_type ?? 'story',
        status: 'todo',
        title: args.title,
      }),
    onSuccess: (created, vars) => {
      const bucket = vars.sprint_id ?? '__backlog__';
      setInlineDrafts((prev) => ({ ...prev, [bucket]: '' }));
      invalidate();
      onNotify(`Created ${created.issue.key}`);
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const createEpicMut = useMutation({
    mutationFn: (title: string) =>
      api.createIssue({
        project_id: projectId,
        issue_type: 'epic',
        status: 'todo',
        title,
      }),
    onSuccess: (created) => {
      setNewEpicTitle('');
      invalidate();
      onNotify(`Created epic ${created.issue.key}`);
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const moveSprintMut = useMutation({
    mutationFn: ({
      issue,
      sprint_id,
    }: {
      issue: Issue;
      sprint_id: string | null;
    }) =>
      api.updateIssue(issue.key, {
        sprint_id,
        expected_updated_at: issue.updated_at,
      }),
    onSuccess: () => invalidate(),
    onError: (err: Error) => onNotify(err.message),
  });

  const bulkMut = useMutation({
    mutationFn: api.bulkUpdateIssues,
    onSuccess: (res) => {
      onClearSelected();
      invalidate();
      onNotify(`Updated ${res.updated} ticket(s)`);
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const openEditSprint = (s: Sprint) => {
    setEditingSprint(s);
    setSpName(s.name);
    setSpGoal(s.goal);
    setSpStart(s.start_date ?? '');
    setSpEnd(s.end_date ?? '');
  };

  const openCreateSprint = () => {
    setSpName(`Sprint ${sprints.length + 1}`);
    setSpGoal('');
    setSpStart(new Date().toISOString().slice(0, 10));
    const twoWeeks = new Date(Date.now() + 14 * 86_400_000)
      .toISOString()
      .slice(0, 10);
    setSpEnd(twoWeeks);
    setCreateSprintOpen(true);
  };

  const renderIssueRow = (issue: Issue) => {
    const epic = issue.epic_id ? epicMap.get(issue.epic_id) : null;
    return (
      <div key={issue.id} className="list-row">
        <input
          type="checkbox"
          checked={selectedKeys.includes(issue.key)}
          onChange={() => onToggleSelectKey(issue.key)}
          aria-label={`Select ${issue.key}`}
        />
        <button
          type="button"
          className="list-row-main"
          onClick={() => onSelectIssue(issue.key)}
        >
          <span className="type-code" data-type={issue.issue_type}>
            {TYPE_LABEL[issue.issue_type] ?? 'TASK'}
          </span>
          <span className="issue-key">{issue.key}</span>
          <span className="list-row-title">{issue.title}</span>
          {epic ? <span className="epic-tag">{epic.title}</span> : null}
        </button>

        <div className="list-row-actions">
          <span className="issue-key">{issue.status.replace('_', ' ')}</span>
          {issue.story_points !== null ? (
            <span className="issue-key">{issue.story_points}p</span>
          ) : null}
          {issue.assignee_dev ? (
            <span className="issue-key">@{issue.assignee_dev}</span>
          ) : null}
          <select
            className="sprint-move-select"
            aria-label={`Assign ${issue.key} to sprint`}
            value={issue.sprint_id ?? ''}
            onChange={(e) =>
              moveSprintMut.mutate({
                issue,
                sprint_id: e.target.value || null,
              })
            }
          >
            <option value="">Backlog</option>
            {visibleSprints.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
          </select>
        </div>
      </div>
    );
  };

  const renderInlineCapture = (sprintId: string | null, placeholder: string) => {
    const key = sprintId ?? '__backlog__';
    const val = inlineDrafts[key] ?? '';
    const onSubmit = (e: FormEvent) => {
      e.preventDefault();
      if (!val.trim()) return;
      quickCreateMut.mutate({ sprint_id: sprintId, title: val.trim() });
    };
    return (
      <form onSubmit={onSubmit} className="sprint-inline-add">
        <input
          value={val}
          onChange={(e) =>
            setInlineDrafts((prev) => ({ ...prev, [key]: e.target.value }))
          }
          placeholder={placeholder}
          aria-label={placeholder}
        />
        <button type="submit" className="btn-ghost">
          Add
        </button>
      </form>
    );
  };

  const incompleteInCompleting = useMemo(() => {
    if (!completingSprint) return { done: 0, open: 0 };
    const inSprint = allIssues.filter(
      (i) =>
        i.sprint_id === completingSprint.id &&
        !i.parent_id &&
        i.status !== 'triage' &&
        i.status !== 'declined',
    );
    const done = inSprint.filter((i) => i.status === 'done').length;
    return { done, open: inSprint.length - done };
  }, [allIssues, completingSprint]);

  return (
    <div className="planning-layout">
      {/* Left Epics Rail */}
      <aside className="epics-rail" aria-label="Epics">
        <div className="column-head">
          <h3 className="column-title">Epics</h3>
          <span className="count-num">{epics.length}</span>
        </div>

        <button
          type="button"
          className={`epic-item ${selectedEpicId === '' ? 'is-active' : ''}`}
          onClick={() => setSelectedEpicId('')}
        >
          <span>All work</span>
          <span className="count-num">{allIssues.filter((i) => i.issue_type !== 'epic' && !i.parent_id && i.status !== 'triage').length}</span>
        </button>

        {epics.map((ep) => {
          const linked = allIssues.filter(
            (i) => i.epic_id === ep.id && i.status !== 'declined',
          );
          const done = linked.filter((i) => i.status === 'done').length;
          return (
            <div
              key={ep.id}
              className={`epic-item ${selectedEpicId === ep.id ? 'is-active' : ''}`}
            >
              <button
                type="button"
                className="epic-select-btn"
                onClick={() =>
                  setSelectedEpicId(selectedEpicId === ep.id ? '' : ep.id)
                }
              >
                <span className="issue-key">{ep.key}</span>
                <span className="epic-title">{ep.title}</span>
              </button>
              <div className="epic-meta-row">
                <span className="count-num">
                  {done}/{linked.length} done
                </span>
                <button
                  type="button"
                  className="btn-text"
                  onClick={() => onSelectIssue(ep.key)}
                >
                  Open
                </button>
              </div>
            </div>
          );
        })}

        <form
          className="retro-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (newEpicTitle.trim()) createEpicMut.mutate(newEpicTitle.trim());
          }}
        >
          <input
            value={newEpicTitle}
            onChange={(e) => setNewEpicTitle(e.target.value)}
            placeholder="New epic..."
            aria-label="New epic title"
          />
          <button type="submit" className="btn-ghost">
            +
          </button>
        </form>
      </aside>

      {/* Main Stacked Sprints + Backlog */}
      <div className="planning-main">
        {selectedKeys.length > 0 ? (
          <div className="bulk-bar">
            <span className="issue-key">{selectedKeys.length} selected</span>
            <div className="list-row-actions">
              {visibleSprints.map((s) => (
                <button
                  key={s.id}
                  type="button"
                  className="btn-ghost"
                  onClick={() =>
                    bulkMut.mutate({ keys: selectedKeys, sprint_id: s.id })
                  }
                >
                  Move to {s.name}
                </button>
              ))}
              <button
                type="button"
                className="btn-ghost"
                onClick={() =>
                  bulkMut.mutate({ keys: selectedKeys, sprint_id: null })
                }
              >
                Move to backlog
              </button>
              <button
                type="button"
                className="btn-ghost"
                onClick={() =>
                  bulkMut.mutate({ keys: selectedKeys, priority: 'high' })
                }
              >
                Mark high
              </button>
              <button
                type="button"
                className="btn-text"
                onClick={onClearSelected}
              >
                Clear
              </button>
            </div>
          </div>
        ) : null}

        {/* Stacked Active & Planned Sprint Containers */}
        {visibleSprints.map((sprint) => {
          const items = nonEpicItems.filter((i) => i.sprint_id === sprint.id);
          const pts = items.reduce((sum, i) => sum + (i.story_points ?? 0), 0);
          const doneCount = items.filter((i) => i.status === 'done').length;

          return (
            <section
              key={sprint.id}
              className="sprint-container"
              aria-label={sprint.name}
            >
              <div className="sprint-header">
                <div>
                  <div className="sprint-title-row">
                    <span
                      className="status-bar"
                      data-status={
                        sprint.status === 'active' ? 'in_progress' : 'todo'
                      }
                      aria-hidden="true"
                    />
                    <h2 className="column-title">{sprint.name}</h2>
                    <span className="issue-key">
                      {sprint.status === 'active' ? 'ACTIVE' : 'PLANNED'}
                    </span>
                    <span className="count-num">
                      {items.length} issues · {pts} pts · {doneCount} done
                    </span>
                    {sprint.start_date || sprint.end_date ? (
                      <span className="issue-key">
                        {sprint.start_date ?? '?'} to {sprint.end_date ?? '?'}
                      </span>
                    ) : null}
                  </div>
                  {sprint.goal ? (
                    <p className="sprint-goal-line">{sprint.goal}</p>
                  ) : null}
                </div>

                <div className="list-row-actions">
                  <button
                    type="button"
                    className="btn-ghost"
                    onClick={() => openEditSprint(sprint)}
                  >
                    Edit
                  </button>
                  {sprint.status === 'planned' ? (
                    <>
                      <button
                        type="button"
                        className="btn-primary"
                        disabled={items.length === 0}
                        title={
                          items.length === 0
                            ? 'Add at least one issue before starting this sprint'
                            : 'Start this sprint'
                        }
                        onClick={() => startSprintMut.mutate(sprint.id)}
                      >
                        Start sprint
                      </button>
                      <button
                        type="button"
                        className="btn-text"
                        onClick={() => deleteSprintMut.mutate(sprint.id)}
                      >
                        Delete
                      </button>
                    </>
                  ) : (
                    <button
                      type="button"
                      className="btn-primary"
                      onClick={() => {
                        setRolloverTargetId(plannedSprints[0]?.id ?? '');
                        setCompletingSprint(sprint);
                      }}
                    >
                      Complete sprint
                    </button>
                  )}
                </div>
              </div>

              {items.length === 0 ? (
                <p className="sprint-empty">
                  Plan this sprint by adding issues below or moving tickets from the backlog.
                </p>
              ) : (
                items.map(renderIssueRow)
              )}

              {renderInlineCapture(sprint.id, `+ Create issue in ${sprint.name}...`)}
            </section>
          );
        })}

        {/* Backlog Container */}
        <section className="sprint-container" aria-label="Product backlog">
          <div className="sprint-header">
            <div className="sprint-title-row">
              <h2 className="column-title">Backlog</h2>
              <span className="count-num">{backlogIssues.length} issues</span>
            </div>
            <div className="list-row-actions">
              <button
                type="button"
                className="btn-ghost"
                onClick={openCreateSprint}
              >
                + Create sprint
              </button>
            </div>
          </div>

          {backlogIssues.length === 0 ? (
            <p className="sprint-empty">
              Backlog is empty. Capture work below or create a sprint to start planning.
            </p>
          ) : (
            backlogIssues.map(renderIssueRow)
          )}

          {renderInlineCapture(null, '+ Create issue in backlog...')}
        </section>
      </div>

      {/* Create Sprint Dialog */}
      <ModalDialog
        open={createSprintOpen}
        title="Create sprint"
        onClose={() => setCreateSprintOpen(false)}
        footer={
          <>
            <button
              type="button"
              className="btn-ghost"
              onClick={() => setCreateSprintOpen(false)}
            >
              Cancel
            </button>
            <button
              type="submit"
              form="plan-create-sprint-form"
              className="btn-primary"
              disabled={createSprintMut.isPending}
            >
              Create sprint
            </button>
          </>
        }
      >
        <form
          id="plan-create-sprint-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (spName.trim()) createSprintMut.mutate();
          }}
          className="field"
        >
          <div className="field">
            <label htmlFor="sp-name">Sprint name</label>
            <input
              id="sp-name"
              autoFocus
              required
              value={spName}
              onChange={(e) => setSpName(e.target.value)}
            />
          </div>
          <div className="field-row">
            <div className="field">
              <label htmlFor="sp-start">Start date</label>
              <input
                id="sp-start"
                type="date"
                value={spStart}
                onChange={(e) => setSpStart(e.target.value)}
              />
            </div>
            <div className="field">
              <label htmlFor="sp-end">End date</label>
              <input
                id="sp-end"
                type="date"
                value={spEnd}
                onChange={(e) => setSpEnd(e.target.value)}
              />
            </div>
          </div>
          <div className="field">
            <label htmlFor="sp-goal">Sprint goal</label>
            <textarea
              id="sp-goal"
              value={spGoal}
              onChange={(e) => setSpGoal(e.target.value)}
              placeholder="What outcome defines success for this sprint?"
            />
          </div>
        </form>
      </ModalDialog>

      {/* Edit Sprint Dialog */}
      <ModalDialog
        open={Boolean(editingSprint)}
        title={editingSprint ? `Edit ${editingSprint.name}` : 'Edit sprint'}
        onClose={() => setEditingSprint(null)}
        footer={
          <>
            <button
              type="button"
              className="btn-ghost"
              onClick={() => setEditingSprint(null)}
            >
              Cancel
            </button>
            <button
              type="submit"
              form="plan-edit-sprint-form"
              className="btn-primary"
              disabled={updateSprintMut.isPending}
            >
              Save sprint
            </button>
          </>
        }
      >
        <form
          id="plan-edit-sprint-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (spName.trim()) updateSprintMut.mutate();
          }}
          className="field"
        >
          <div className="field">
            <label htmlFor="esp-name">Sprint name</label>
            <input
              id="esp-name"
              autoFocus
              required
              value={spName}
              onChange={(e) => setSpName(e.target.value)}
            />
          </div>
          <div className="field-row">
            <div className="field">
              <label htmlFor="esp-start">Start date</label>
              <input
                id="esp-start"
                type="date"
                value={spStart}
                onChange={(e) => setSpStart(e.target.value)}
              />
            </div>
            <div className="field">
              <label htmlFor="esp-end">End date</label>
              <input
                id="esp-end"
                type="date"
                value={spEnd}
                onChange={(e) => setSpEnd(e.target.value)}
              />
            </div>
          </div>
          <div className="field">
            <label htmlFor="esp-goal">Sprint goal</label>
            <textarea
              id="esp-goal"
              value={spGoal}
              onChange={(e) => setSpGoal(e.target.value)}
            />
          </div>
        </form>
      </ModalDialog>

      {/* Complete Sprint Rollover Dialog */}
      <ModalDialog
        open={Boolean(completingSprint)}
        title={
          completingSprint
            ? `Complete ${completingSprint.name}`
            : 'Complete sprint'
        }
        onClose={() => setCompletingSprint(null)}
        footer={
          <>
            <button
              type="button"
              className="btn-ghost"
              onClick={() => setCompletingSprint(null)}
            >
              Cancel
            </button>
            <button
              type="button"
              className="btn-primary"
              disabled={completeSprintMut.isPending}
              onClick={() => {
                if (!completingSprint) return;
                completeSprintMut.mutate({
                  id: completingSprint.id,
                  nextId: rolloverTargetId || null,
                });
              }}
            >
              Complete sprint
            </button>
          </>
        }
      >
        <p className="card-title">
          {incompleteInCompleting.done} issue(s) completed,{' '}
          {incompleteInCompleting.open} incomplete issue(s) will roll over with a carried badge.
        </p>
        {incompleteInCompleting.open > 0 ? (
          <div className="field">
            <label htmlFor="rollover-target">Move unfinished issues to</label>
            <select
              id="rollover-target"
              value={rolloverTargetId}
              onChange={(e) => setRolloverTargetId(e.target.value)}
            >
              <option value="">Backlog</option>
              {plannedSprints.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.name}
                </option>
              ))}
            </select>
          </div>
        ) : null}
      </ModalDialog>
    </div>
  );
}
