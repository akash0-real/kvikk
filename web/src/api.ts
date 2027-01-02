export type IssueStatus =
  | 'triage'
  | 'todo'
  | 'in_progress'
  | 'in_review'
  | 'done'
  | 'declined';

export type IssuePriority = 'low' | 'medium' | 'high' | 'urgent';

export type SprintStatus = 'planned' | 'active' | 'completed';

export interface Project {
  id: string;
  key: string;
  name: string;
  next_seq: number;
  created_at: number;
}

export interface Sprint {
  id: string;
  project_id: string;
  name: string;
  goal: string;
  status: SprintStatus;
  start_date: string | null;
  end_date: string | null;
  created_at: number;
}

export interface DodItem {
  id: string;
  issue_id: string;
  label: string;
  checked: boolean;
  proof: string | null;
  position: number;
  created_at: number;
}

export interface Issue {
  id: string;
  project_id: string;
  key: string;
  parent_id: string | null;
  sprint_id: string | null;
  status: IssueStatus;
  priority: IssuePriority;
  title: string;
  description: string;
  tags: string[];
  leased_by: string | null;
  lease_expires_at: number | null;
  assignee_dev: string | null;
  assignee_reviewer: string | null;
  assignee_qa: string | null;
  story_points: number | null;
  poker_revealed: boolean;
  carried_count: number;
  added_mid_sprint: boolean;
  created_at: number;
  updated_at: number;
  dod_total: number;
  dod_done: number;
  subtask_total: number;
  subtask_done: number;
}

export interface IssueComment {
  id: string;
  issue_id: string;
  author: string;
  body: string;
  created_at: number;
}

export interface IssueEvent {
  id: number;
  project_id: string;
  issue_id: string;
  actor: string;
  event_type: string;
  from_value: string | null;
  to_value: string | null;
  occurred_at: number;
}

export interface PokerVote {
  issue_id: string;
  voter: string;
  points: number;
  created_at: number;
}

export interface IssueDetail {
  issue: Issue;
  dod_items: DodItem[];
  subtasks: Issue[];
  comments: IssueComment[];
  poker_votes: PokerVote[];
  events: IssueEvent[];
}

export interface StandupItem {
  key: string;
  title: string;
  status: IssueStatus;
  actor: string | null;
  leased_by: string | null;
}

export interface StandupDigest {
  generated_at: number;
  window_hours: number;
  shipped: StandupItem[];
  in_flight: StandupItem[];
  triage_waiting: number;
  markdown: string;
}

export interface BurndownPoint {
  day: number;
  remaining_issues: number;
  remaining_points: number;
  ideal_issues: number;
  ideal_points: number;
}

export interface SprintBurndown {
  sprint_id: string;
  sprint_name: string;
  total_issues: number;
  completed_issues: number;
  total_points: number;
  completed_points: number;
  points: BurndownPoint[];
}

export interface ImportSummary {
  projects: number;
  sprints: number;
  issues: number;
  dod_items: number;
}

export type RetroColumn = 'went_well' | 'needs_work' | 'action_item';

export interface RetroItem {
  id: string;
  project_id: string;
  sprint_id: string | null;
  column_kind: RetroColumn;
  body: string;
  votes: number;
  converted_issue_key: string | null;
  created_at: number;
}

export interface AgingWipItem {
  key: string;
  title: string;
  status: IssueStatus;
  elapsed_days: number;
  is_aging: boolean;
}

export interface FlowHealth {
  completed_count: number;
  sle_ready: boolean;
  p50_days: number | null;
  p85_days: number | null;
  p95_days: number | null;
  carryover_rate: number;
  aging_wip: AgingWipItem[];
}

async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    headers: { 'Content-Type': 'application/json', ...(init?.headers ?? {}) },
    ...init,
  });
  if (!res.ok) {
    const body = await res.json().catch(() => ({ error: res.statusText }));
    throw new Error(body.error ?? res.statusText);
  }
  if (res.status === 204) return undefined as T;
  return res.json() as Promise<T>;
}

export const api = {
  listProjects: () => req<Project[]>('/api/projects'),
  createProject: (key: string, name: string) =>
    req<Project>('/api/projects', {
      method: 'POST',
      body: JSON.stringify({ key, name }),
    }),

  listSprints: (projectId: string) =>
    req<Sprint[]>(`/api/projects/${encodeURIComponent(projectId)}/sprints`),
  createSprint: (project_id: string, name: string, goal: string) =>
    req<Sprint>('/api/sprints', {
      method: 'POST',
      body: JSON.stringify({ project_id, name, goal }),
    }),
  startSprint: (sprintId: string) =>
    req<Sprint>(`/api/sprints/${encodeURIComponent(sprintId)}/start`, {
      method: 'POST',
    }),
  completeSprint: (sprintId: string) =>
    req<{ rolled_over: number }>(
      `/api/sprints/${encodeURIComponent(sprintId)}/complete`,
      { method: 'POST', body: JSON.stringify({}) },
    ),

  listIssues: (params: {
    project_id: string;
    status?: IssueStatus;
    sprint_id?: string;
    backlog?: boolean;
    q?: string;
  }) => {
    const qs = new URLSearchParams({ project_id: params.project_id });
    if (params.status) qs.set('status', params.status);
    if (params.sprint_id) qs.set('sprint_id', params.sprint_id);
    if (params.backlog) qs.set('backlog', 'true');
    if (params.q) qs.set('q', params.q);
    return req<Issue[]>(`/api/issues?${qs.toString()}`);
  },

  getIssue: (keyOrId: string) =>
    req<IssueDetail>(`/api/issues/${encodeURIComponent(keyOrId)}`),

  createIssue: (body: {
    project_id: string;
    parent_id?: string | null;
    sprint_id?: string | null;
    status?: IssueStatus;
    priority?: IssuePriority;
    title: string;
    description?: string;
    tags?: string[];
    dod_labels?: string[];
    assignee_dev?: string | null;
    assignee_reviewer?: string | null;
    assignee_qa?: string | null;
  }) =>
    req<IssueDetail>('/api/issues', {
      method: 'POST',
      body: JSON.stringify(body),
    }),

  updateIssue: (
    keyOrId: string,
    body: {
      title?: string;
      description?: string;
      status?: IssueStatus;
      priority?: IssuePriority;
      sprint_id?: string | null;
      tags?: string[];
      assignee_dev?: string | null;
      assignee_reviewer?: string | null;
      assignee_qa?: string | null;
      expected_updated_at?: number;
    },
  ) =>
    req<IssueDetail>(`/api/issues/${encodeURIComponent(keyOrId)}`, {
      method: 'PATCH',
      body: JSON.stringify(body),
    }),

  moveIssue: (
    keyOrId: string,
    body: {
      status: IssueStatus;
      sprint_id?: string | null;
      before_issue_id?: string | null;
      after_issue_id?: string | null;
      expected_updated_at?: number;
    },
  ) =>
    req<IssueDetail>(`/api/issues/${encodeURIComponent(keyOrId)}/move`, {
      method: 'POST',
      body: JSON.stringify(body),
    }),

  releaseLease: (keyOrId: string) =>
    req<IssueDetail>(`/api/issues/${encodeURIComponent(keyOrId)}/release`, {
      method: 'POST',
    }),

  deleteIssue: (keyOrId: string) =>
    req<void>(`/api/issues/${encodeURIComponent(keyOrId)}`, {
      method: 'DELETE',
    }),

  addDod: (keyOrId: string, label: string) =>
    req<DodItem>(`/api/issues/${encodeURIComponent(keyOrId)}/dod`, {
      method: 'POST',
      body: JSON.stringify({ label }),
    }),

  toggleDod: (dodId: string, checked: boolean) =>
    req<DodItem>(`/api/dod/${encodeURIComponent(dodId)}`, {
      method: 'PATCH',
      body: JSON.stringify({ checked }),
    }),

  deleteDod: (dodId: string) =>
    req<void>(`/api/dod/${encodeURIComponent(dodId)}`, { method: 'DELETE' }),

  projectHealth: (projectId: string) =>
    req<FlowHealth>(`/api/projects/${encodeURIComponent(projectId)}/health`),

  listRetro: (projectId: string, sprintId?: string | null) => {
    const qs = new URLSearchParams({ project_id: projectId });
    if (sprintId) qs.set('sprint_id', sprintId);
    return req<RetroItem[]>(`/api/retro?${qs.toString()}`);
  },

  createRetro: (body: {
    project_id: string;
    sprint_id?: string | null;
    column_kind: RetroColumn;
    body: string;
  }) =>
    req<RetroItem>('/api/retro', {
      method: 'POST',
      body: JSON.stringify(body),
    }),

  voteRetro: (retroId: string) =>
    req<RetroItem>(`/api/retro/${encodeURIComponent(retroId)}/vote`, {
      method: 'POST',
    }),

  deleteRetro: (retroId: string) =>
    req<void>(`/api/retro/${encodeURIComponent(retroId)}`, {
      method: 'DELETE',
    }),

  convertRetro: (retroId: string) =>
    req<IssueDetail>(`/api/retro/${encodeURIComponent(retroId)}/convert`, {
      method: 'POST',
    }),

  castPokerVote: (keyOrId: string, voter: string, points: number) =>
    req<IssueDetail>(
      `/api/issues/${encodeURIComponent(keyOrId)}/poker/vote`,
      { method: 'POST', body: JSON.stringify({ voter, points }) },
    ),

  setPokerState: (
    keyOrId: string,
    body: { revealed?: boolean; reset?: boolean; apply_points?: number | null },
  ) =>
    req<IssueDetail>(
      `/api/issues/${encodeURIComponent(keyOrId)}/poker/state`,
      { method: 'POST', body: JSON.stringify(body) },
    ),

  projectStandup: (projectId: string, hours = 24) =>
    req<StandupDigest>(
      `/api/projects/${encodeURIComponent(projectId)}/standup?hours=${hours}`,
    ),

  bulkUpdateIssues: (body: {
    keys: string[];
    status?: IssueStatus;
    priority?: IssuePriority;
    sprint_id?: string | null;
  }) =>
    req<{ updated: number }>('/api/issues/bulk', {
      method: 'POST',
      body: JSON.stringify(body),
    }),

  sprintBurndown: (sprintId: string) =>
    req<SprintBurndown>(
      `/api/sprints/${encodeURIComponent(sprintId)}/burndown`,
    ),

  importWorkspace: (dump: unknown) =>
    req<ImportSummary>('/api/import', {
      method: 'POST',
      body: JSON.stringify(dump),
    }),

  addComment: (keyOrId: string, author: string, body: string) =>
    req<IssueComment>(`/api/issues/${encodeURIComponent(keyOrId)}/comments`, {
      method: 'POST',
      body: JSON.stringify({ author, body }),
    }),

  deleteComment: (commentId: string) =>
    req<void>(`/api/comments/${encodeURIComponent(commentId)}`, {
      method: 'DELETE',
    }),

  authStatus: () =>
    req<{
      auth_enabled: boolean;
      authenticated: boolean;
      token_enabled: boolean;
      github_enabled: boolean;
      oidc_enabled: boolean;
      user: { id: string; name: string; email: string | null; provider: string } | null;
    }>('/api/auth/status'),

  authLogin: (token: string) =>
    req<{ authenticated: boolean }>('/api/auth/login', {
      method: 'POST',
      body: JSON.stringify({ token }),
    }),

  authLogout: () =>
    req<{ authenticated: boolean }>('/api/auth/logout', { method: 'POST' }),
};
