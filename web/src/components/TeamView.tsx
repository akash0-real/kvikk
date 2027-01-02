import { useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { api, type User } from '../api';

interface TeamViewProps {
  currentUser: User | null;
  onNotify: (msg: string) => void;
}

export function TeamView({ currentUser, onNotify }: TeamViewProps) {
  const qc = useQueryClient();
  const [tokenName, setTokenName] = useState('');
  const [revealedToken, setRevealedToken] = useState<string | null>(null);

  const usersQuery = useQuery({
    queryKey: ['users'],
    queryFn: api.listUsers,
  });

  const tokensQuery = useQuery({
    queryKey: ['api-tokens'],
    queryFn: api.listApiTokens,
    enabled: Boolean(currentUser),
  });

  const createTokMut = useMutation({
    mutationFn: (name: string) => api.createApiToken(name),
    onSuccess: (created) => {
      setTokenName('');
      setRevealedToken(created.plaintext);
      qc.invalidateQueries({ queryKey: ['api-tokens'] });
      onNotify('Personal API token created');
    },
    onError: (err: Error) => onNotify(err.message),
  });

  const revokeTokMut = useMutation({
    mutationFn: (id: string) => api.revokeApiToken(id),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ['api-tokens'] });
      onNotify('API token revoked');
    },
  });

  const handleCreate = (e: FormEvent) => {
    e.preventDefault();
    if (!tokenName.trim()) return;
    createTokMut.mutate(tokenName.trim());
  };

  return (
    <div className="team-layout">
      <section className="list-panel" aria-label="Workspace members">
        <div className="column-head">
          <h3 className="column-title">Workspace members</h3>
          <span className="count-num">{usersQuery.data?.length ?? 0}</span>
        </div>
        {(usersQuery.data ?? []).length === 0 ? (
          <p className="empty-state">No registered accounts yet.</p>
        ) : (
          (usersQuery.data ?? []).map((u) => (
            <div key={u.id} className="list-row">
              <div className="list-row-main">
                <span className="type-code" data-type={u.role === 'admin' ? 'epic' : 'task'}>
                  {u.role.toUpperCase()}
                </span>
                <span className="list-row-title">{u.name}</span>
                {u.email ? <span className="issue-key">{u.email}</span> : null}
              </div>
              <div className="list-row-actions">
                <span className="issue-key">{u.provider}</span>
              </div>
            </div>
          ))
        )}
      </section>

      <section className="list-panel" aria-label="Personal API tokens">
        <div className="column-head">
          <h3 className="column-title">Personal API tokens (MCP HTTP & CLI)</h3>
          <span className="count-num">{tokensQuery.data?.length ?? 0}</span>
        </div>

        <div className="team-token-body">
          <p className="auth-note">
            Use a personal Bearer token to authenticate coding agents hitting <code>POST /mcp</code> or scripts calling <code>/api/*</code>.
          </p>

          {revealedToken ? (
            <div className="token-reveal">
              <div>
                <strong>Copy now (shown once):</strong>
                <code className="token-code">{revealedToken}</code>
              </div>
              <button
                type="button"
                className="btn-primary"
                onClick={async () => {
                  await navigator.clipboard.writeText(revealedToken);
                  onNotify('Token copied to clipboard');
                }}
              >
                Copy
              </button>
            </div>
          ) : null}

          <form onSubmit={handleCreate} className="dod-add-row">
            <input
              value={tokenName}
              onChange={(e) => setTokenName(e.target.value)}
              placeholder="Token label (e.g. Claude Code MCP)"
              disabled={!currentUser}
            />
            <button
              type="submit"
              className="btn-primary"
              disabled={!currentUser || createTokMut.isPending}
            >
              Generate token
            </button>
          </form>
        </div>

        {(tokensQuery.data ?? []).map((t) => (
          <div key={t.id} className="list-row">
            <div className="list-row-main">
              <span className="issue-key">{t.prefix}...</span>
              <span className="list-row-title">{t.name}</span>
            </div>
            <div className="list-row-actions">
              <button
                type="button"
                className="btn-text"
                onClick={() => revokeTokMut.mutate(t.id)}
              >
                Revoke
              </button>
            </div>
          </div>
        ))}
      </section>
    </div>
  );
}
