import { useState, type FormEvent } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { api, type AuthStatus } from '../api';

interface AuthScreenProps {
  status: AuthStatus;
}

export function AuthScreen({ status }: AuthScreenProps) {
  const qc = useQueryClient();
  const [mode, setMode] = useState<'login' | 'register' | 'token'>(
    status.has_users ? 'login' : 'register',
  );
  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const [token, setToken] = useState('');
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const onAuthed = () => {
    setErrorMsg(null);
    qc.invalidateQueries({ queryKey: ['auth-status'] });
    qc.invalidateQueries({ queryKey: ['projects'] });
    qc.invalidateQueries({ queryKey: ['users'] });
  };

  const registerMut = useMutation({
    mutationFn: () => api.authRegister(name.trim(), email.trim(), password),
    onSuccess: onAuthed,
    onError: (err: Error) => setErrorMsg(err.message),
  });

  const loginMut = useMutation({
    mutationFn: () => api.authLoginPassword(email.trim(), password),
    onSuccess: onAuthed,
    onError: (err: Error) => setErrorMsg(err.message),
  });

  const tokenMut = useMutation({
    mutationFn: () => api.authLoginToken(token.trim()),
    onSuccess: onAuthed,
    onError: (err: Error) => setErrorMsg(err.message),
  });

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    if (mode === 'register') {
      registerMut.mutate();
    } else if (mode === 'login') {
      loginMut.mutate();
    } else {
      tokenMut.mutate();
    }
  };

  const busy =
    registerMut.isPending || loginMut.isPending || tokenMut.isPending;

  return (
    <div className="auth-stage">
      <section className="auth-aside" aria-label="Workspace overview">
        <div className="auth-brand">
          <img src="/icon.svg" alt="" className="auth-brand-mark" />
          <span className="auth-wordmark">KVIKK</span>
        </div>

        <div className="auth-copy">
          <h1 className="auth-heading">
            Plan sprints, track work, and ship with your team and coding agents.
          </h1>
          <p className="auth-lead">
            Sign in to access your projects, sprint planning backlog, board, retrospectives, and flow health metrics.
          </p>
        </div>

        <dl className="auth-facts">
          <div>
            <dt>Storage</dt>
            <dd>Single binary on SQLite WAL with live VACUUM INTO backups</dd>
          </div>
          <div>
            <dt>Agents</dt>
            <dd>Built-in stdio and HTTP MCP server with atomic ticket leases</dd>
          </div>
          <div>
            <dt>License</dt>
            <dd>GNU GPL v3.0 with zero per-seat pricing or SSO paywalls</dd>
          </div>
        </dl>
      </section>

      <main className="auth-panel">
        <div className="auth-card">
          <div className="auth-tabs" role="tablist" aria-label="Authentication mode">
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'login'}
              onClick={() => {
                setMode('login');
                setErrorMsg(null);
              }}
            >
              Sign in
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'register'}
              onClick={() => {
                setMode('register');
                setErrorMsg(null);
              }}
            >
              {status.has_users ? 'Create account' : 'Setup admin'}
            </button>
            {status.token_enabled ? (
              <button
                type="button"
                role="tab"
                aria-selected={mode === 'token'}
                onClick={() => {
                  setMode('token');
                  setErrorMsg(null);
                }}
              >
                Access token
              </button>
            ) : null}
          </div>

          <div className="auth-card-body">
            <h2 className="auth-form-title">
              {mode === 'register'
                ? status.has_users
                  ? 'Create a workspace account'
                  : 'Create the first workspace admin'
                : mode === 'login'
                  ? 'Sign in to Kvikk'
                  : 'Unlock with workspace token'}
            </h2>

            {!status.has_users && mode === 'register' ? (
              <p className="auth-note">
                This database has no accounts yet. The first account you register becomes the workspace admin.
              </p>
            ) : null}

            {errorMsg ? (
              <div className="auth-error" role="alert">
                {errorMsg}
              </div>
            ) : null}

            <form onSubmit={handleSubmit} className="auth-form">
              {mode === 'register' ? (
                <div className="field">
                  <label htmlFor="auth-name">Full name</label>
                  <input
                    id="auth-name"
                    autoFocus
                    required
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                    placeholder="Akash Bisht"
                    autoComplete="name"
                  />
                </div>
              ) : null}

              {mode !== 'token' ? (
                <>
                  <div className="field">
                    <label htmlFor="auth-email">Work email</label>
                    <input
                      id="auth-email"
                      type="email"
                      autoFocus={mode === 'login'}
                      required
                      value={email}
                      onChange={(e) => setEmail(e.target.value)}
                      placeholder="you@team.dev"
                      autoComplete="email"
                    />
                  </div>

                  <div className="field">
                    <label htmlFor="auth-password">Password</label>
                    <input
                      id="auth-password"
                      type="password"
                      required
                      minLength={mode === 'register' ? 8 : 1}
                      value={password}
                      onChange={(e) => setPassword(e.target.value)}
                      placeholder={
                        mode === 'register'
                          ? 'At least 8 characters'
                          : 'Enter your password'
                      }
                      autoComplete={
                        mode === 'register' ? 'new-password' : 'current-password'
                      }
                    />
                  </div>
                </>
              ) : (
                <div className="field">
                  <label htmlFor="auth-token">Workspace API token</label>
                  <input
                    id="auth-token"
                    type="password"
                    autoFocus
                    required
                    value={token}
                    onChange={(e) => setToken(e.target.value)}
                    placeholder="Enter KVIKK_API_TOKEN"
                  />
                </div>
              )}

              <button
                type="submit"
                className="btn-primary auth-submit"
                disabled={busy}
              >
                {busy
                  ? 'Working...'
                  : mode === 'register'
                    ? status.has_users
                      ? 'Create account'
                      : 'Create admin account'
                    : mode === 'login'
                      ? 'Sign in'
                      : 'Unlock workspace'}
              </button>
            </form>

            {(status.github_enabled || status.oidc_enabled) ? (
              <div className="auth-sso">
                <span className="auth-divider">Or continue with SSO</span>
                {status.github_enabled ? (
                  <a href="/api/auth/github" className="btn-ghost auth-sso-link">
                    Continue with GitHub
                  </a>
                ) : null}
                {status.oidc_enabled ? (
                  <a href="/api/auth/oidc" className="btn-ghost auth-sso-link">
                    Continue with OIDC SSO
                  </a>
                ) : null}
              </div>
            ) : null}
          </div>
        </div>
      </main>
    </div>
  );
}
