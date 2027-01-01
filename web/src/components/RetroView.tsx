import { useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { api, type RetroColumn } from '../api';

const RETRO_COLUMNS: { kind: RetroColumn; label: string; placeholder: string }[] = [
  { kind: 'went_well', label: 'Went well', placeholder: 'What shipped cleanly?' },
  { kind: 'needs_work', label: 'Needs work', placeholder: 'Where did we stall?' },
  {
    kind: 'action_item',
    label: 'Action items',
    placeholder: 'Concrete fix for next sprint',
  },
];

interface RetroViewProps {
  projectId: string;
  sprintId: string | null;
  onSelectIssue: (key: string) => void;
  onNotify: (msg: string) => void;
}

export function RetroView({
  projectId,
  sprintId,
  onSelectIssue,
  onNotify,
}: RetroViewProps) {
  const qc = useQueryClient();
  const [drafts, setDrafts] = useState<Record<RetroColumn, string>>({
    went_well: '',
    needs_work: '',
    action_item: '',
  });

  const retroQuery = useQuery({
    queryKey: ['retro', projectId, sprintId],
    queryFn: () => api.listRetro(projectId, sprintId),
    enabled: Boolean(projectId),
  });

  const invalidate = () => {
    qc.invalidateQueries({ queryKey: ['retro', projectId] });
    qc.invalidateQueries({ queryKey: ['issues', projectId] });
  };

  const createMut = useMutation({
    mutationFn: ({ kind, body }: { kind: RetroColumn; body: string }) =>
      api.createRetro({
        project_id: projectId,
        sprint_id: sprintId,
        column_kind: kind,
        body,
      }),
    onSuccess: (_, vars) => {
      setDrafts((prev) => ({ ...prev, [vars.kind]: '' }));
      invalidate();
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const voteMut = useMutation({
    mutationFn: (id: string) => api.voteRetro(id),
    onSuccess: () => invalidate(),
  });

  const convertMut = useMutation({
    mutationFn: (id: string) => api.convertRetro(id),
    onSuccess: (created) => {
      invalidate();
      onNotify(`Converted to ${created.issue.key}`);
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const deleteMut = useMutation({
    mutationFn: (id: string) => api.deleteRetro(id),
    onSuccess: () => invalidate(),
  });

  const items = retroQuery.data ?? [];

  const handleSubmit = (kind: RetroColumn) => (e: FormEvent) => {
    e.preventDefault();
    const text = drafts[kind].trim();
    if (!text) return;
    createMut.mutate({ kind, body: text });
  };

  return (
    <div className="retro-grid">
      {RETRO_COLUMNS.map((col) => {
        const colItems = items.filter((i) => i.column_kind === col.kind);
        return (
          <section key={col.kind} className="column" aria-label={col.label}>
            <div className="column-head">
              <h3 className="column-title">{col.label}</h3>
              <span className="count-num">{colItems.length}</span>
            </div>

            <form className="retro-form" onSubmit={handleSubmit(col.kind)}>
              <input
                value={drafts[col.kind]}
                onChange={(e) =>
                  setDrafts((prev) => ({ ...prev, [col.kind]: e.target.value }))
                }
                placeholder={col.placeholder}
                aria-label={`Add to ${col.label}`}
              />
              <button type="submit" className="btn-ghost">
                Add
              </button>
            </form>

            <div className="card-list">
              {colItems.map((item) => (
                <div key={item.id} className="retro-card">
                  <p className="card-title">{item.body}</p>
                  <div className="retro-actions">
                    <button
                      type="button"
                      className="btn-ghost"
                      onClick={() => voteMut.mutate(item.id)}
                    >
                      +{item.votes}
                    </button>
                    {item.converted_issue_key ? (
                      <button
                        type="button"
                        className="btn-text"
                        onClick={() => onSelectIssue(item.converted_issue_key!)}
                      >
                        {item.converted_issue_key}
                      </button>
                    ) : col.kind === 'action_item' ? (
                      <button
                        type="button"
                        className="btn-primary"
                        onClick={() => convertMut.mutate(item.id)}
                      >
                        Convert to ticket
                      </button>
                    ) : null}
                    <button
                      type="button"
                      className="btn-text"
                      onClick={() => deleteMut.mutate(item.id)}
                    >
                      Remove
                    </button>
                  </div>
                </div>
              ))}
            </div>
          </section>
        );
      })}
    </div>
  );
}
