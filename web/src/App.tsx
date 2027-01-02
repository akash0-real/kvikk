import { useCallback, useEffect, useMemo, useState, type FormEvent } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  api,
  type IssuePriority,
  type IssueStatus,
  type IssueType,
} from './api';
import { AuthScreen } from './components/AuthScreen';
import { BacklogSprintView } from './components/BacklogSprintView';
import { BoardView } from './components/BoardView';
import { HealthView } from './components/HealthView';
import { IssueDetailModal } from './components/IssueDetailModal';
import { ModalDialog } from './components/ModalDialog';
import { RetroView } from './components/RetroView';
import { TeamView } from './components/TeamView';

type WorkspaceTab = 'backlog' | 'board' | 'triage' | 'retro' | 'health' | 'team';

function useColorSchemeToggle() {
  const getResolved = () => {
    try {
      const saved = localStorage.getItem('color-scheme');
      if (saved === 'light' || saved === 'dark') return saved;
    } catch {
      // Ignore storage errors
    }
    return window.matchMedia('(prefers-color-scheme: dark)').matches
      ? 'dark'
      : 'light';
  };

  const [scheme, setScheme] = useState<'light' | 'dark'>(getResolved);

  const toggle = useCallback(() => {
    const sysDark = window.matchMedia('(prefers-color-scheme: dark)').matches;
    const systemScheme = sysDark ? 'dark' : 'light';
    const target = scheme === 'dark' ? 'light' : 'dark';
    const meta = document.querySelector('meta[name="color-scheme"]');

    try {
      if (target === systemScheme) {
        localStorage.removeItem('color-scheme');
        if (meta) meta.setAttribute('content', 'light dark');
      } else {
        localStorage.setItem('color-scheme', target);
        if (meta) meta.setAttribute('content', target);
      }
    } catch {
      if (meta) meta.setAttribute('content', target);
    }
    setScheme(target);
  }, [scheme]);

  return { scheme, toggle };
}

export function App() {
  const qc = useQueryClient();
  const { scheme, toggle: toggleTheme } = useColorSchemeToggle();

  const [selectedProjectId, setSelectedProjectId] = useState<string>('');
  const [tab, setTab] = useState<WorkspaceTab>('backlog');
  const [sidebarOpen, setSidebarOpen] = useState(false);
  const [activeIssueKey, setActiveIssueKey] = useState<string | null>(null);
  const [createOpen, setCreateOpen] = useState(false);
  const [projectOpen, setProjectOpen] = useState(false);
  const [sprintOpen, setSprintOpen] = useState(false);
  const [standupOpen, setStandupOpen] = useState(false);
  const [searchOpen, setSearchOpen] = useState(false);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [sseConnected, setSseConnected] = useState(false);
  const [searchText, setSearchText] = useState('');
  const [filterPriority, setFilterPriority] = useState<string>('');
  const [filterTag, setFilterTag] = useState<string>('');
  const [filterOwner, setFilterOwner] = useState<string>('');
  const [triageCursor, setTriageCursor] = useState(0);
  const [selectedKeys, setSelectedKeys] = useState<string[]>([]);
  const [toast, setToast] = useState<string | null>(null);

  // Create project form state
  const [projKey, setProjKey] = useState('');
  const [projName, setProjName] = useState('');

  // Create ticket form state
  const [title, setTitle] = useState('');
  const [desc, setDesc] = useState('');
  const [issueType, setIssueType] = useState<IssueType>('story');
  const [createEpicId, setCreateEpicId] = useState('');
  const [createSprintId, setCreateSprintId] = useState('');
  const [priority, setPriority] = useState<IssuePriority>('medium');
  const [createStatus, setCreateStatus] = useState<IssueStatus>('todo');
  const [dodText, setDodText] = useState('');

  // Quick start sprint form state
  const [sprintName, setSprintName] = useState('');
  const [sprintGoal, setSprintGoal] = useState('');

  const notify = useCallback((msg: string) => {
    setToast(msg);
    window.setTimeout(() => {
      setToast((prev) => (prev === msg ? null : prev));
    }, 3200);
  }, []);

  const authQuery = useQuery({
    queryKey: ['auth-status'],
    queryFn: api.authStatus,
    retry: false,
  });

  const logoutMut = useMutation({
    mutationFn: api.authLogout,
    onSuccess: () => {
      qc.clear();
      qc.invalidateQueries({ queryKey: ['auth-status'] });
    },
  });

  const isAuthed = Boolean(
    authQuery.data &&
      (!authQuery.data.auth_enabled || authQuery.data.authenticated),
  );
  const currentUser = authQuery.data?.user ?? null;

  const projectsQuery = useQuery({
    queryKey: ['projects'],
    queryFn: api.listProjects,
    enabled: isAuthed,
  });

  const usersQuery = useQuery({
    queryKey: ['users'],
    queryFn: api.listUsers,
    enabled: isAuthed,
  });

  const projectId =
    selectedProjectId || projectsQuery.data?.[0]?.id || '';

  const sprintsQuery = useQuery({
    queryKey: ['sprints', projectId],
    queryFn: () => api.listSprints(projectId),
    enabled: isAuthed && Boolean(projectId),
  });

  const activeSprint = useMemo(
    () => sprintsQuery.data?.find((s) => s.status === 'active') ?? null,
    [sprintsQuery.data],
  );

  const openSprints = useMemo(
    () =>
      (sprintsQuery.data ?? []).filter(
        (s) => s.status === 'active' || s.status === 'planned',
      ),
    [sprintsQuery.data],
  );

  const issuesQuery = useQuery({
    queryKey: ['issues', projectId],
    queryFn: () => api.listIssues({ project_id: projectId }),
    enabled: isAuthed && Boolean(projectId),
  });

  // Live SSE sync for instant multi-tab and HTTP MCP updates
  useEffect(() => {
    if (!isAuthed) return;
    const es = new EventSource('/api/events');
    es.onopen = () => setSseConnected(true);
    es.onerror = () => setSseConnected(false);
    es.addEventListener('kvikk', () => {
      qc.invalidateQueries({ queryKey: ['projects'] });
      qc.invalidateQueries({ queryKey: ['sprints'] });
      qc.invalidateQueries({ queryKey: ['issues'] });
      qc.invalidateQueries({ queryKey: ['issue'] });
      qc.invalidateQueries({ queryKey: ['retro'] });
      qc.invalidateQueries({ queryKey: ['health'] });
      qc.invalidateQueries({ queryKey: ['burndown'] });
    });
    return () => es.close();
  }, [isAuthed, qc]);

  const createProjectMut = useMutation({
    mutationFn: () => api.createProject(projKey.trim(), projName.trim()),
    onSuccess: (created) => {
      qc.invalidateQueries({ queryKey: ['projects'] });
      setSelectedProjectId(created.id);
      setProjKey('');
      setProjName('');
      setProjectOpen(false);
      notify(`Created project ${created.key}`);
    },
    onError: (err: Error) => notify(err.message),
  });

  const searchQuery = useQuery({
    queryKey: ['search', projectId, searchText],
    queryFn: () => api.listIssues({ project_id: projectId, q: searchText }),
    enabled: isAuthed && Boolean(projectId) && searchOpen,
  });

  const standupQuery = useQuery({
    queryKey: ['standup', projectId],
    queryFn: () => api.projectStandup(projectId, 24),
    enabled: isAuthed && Boolean(projectId) && standupOpen,
  });

  const allIssues = issuesQuery.data ?? [];
  const epics = useMemo(
    () =>
      allIssues.filter(
        (i) => i.issue_type === 'epic' && i.status !== 'declined',
      ),
    [allIssues],
  );
  const epicTitles = useMemo(() => {
    const map = new Map<string, string>();
    for (const ep of epics) map.set(ep.id, ep.title);
    return map;
  }, [epics]);

  const availableTags = useMemo(() => {
    const set = new Set<string>();
    for (const i of allIssues) {
      for (const t of i.tags) set.add(t);
    }
    return [...set].sort();
  }, [allIssues]);

  const matchesFilters = useCallback(
    (i: (typeof allIssues)[number]) => {
      if (filterPriority && i.priority !== filterPriority) return false;
      if (filterTag && !i.tags.includes(filterTag)) return false;
      if (filterOwner) {
        const needle = filterOwner.toLowerCase();
        const owners = [
          i.assignee_dev,
          i.assignee_reviewer,
          i.assignee_qa,
          i.leased_by,
        ]
          .filter(Boolean)
          .join(' ')
          .toLowerCase();
        if (!owners.includes(needle)) return false;
      }
      return true;
    },
    [filterOwner, filterPriority, filterTag],
  );

  const planningIssues = useMemo(
    () =>
      allIssues.filter(
        (i) => i.issue_type === 'epic' || matchesFilters(i),
      ),
    [allIssues, matchesFilters],
  );

  const triageIssues = useMemo(
    () => allIssues.filter((i) => i.status === 'triage' && !i.parent_id),
    [allIssues],
  );
  const backlogCount = useMemo(
    () =>
      allIssues.filter(
        (i) =>
          i.issue_type !== 'epic' &&
          i.status !== 'triage' &&
          i.status !== 'declined' &&
          !i.sprint_id &&
          !i.parent_id,
      ).length,
    [allIssues],
  );
  const boardIssues = useMemo(() => {
    const nonTriage = allIssues.filter(
      (i) =>
        i.issue_type !== 'epic' &&
        i.status !== 'triage' &&
        i.status !== 'declined' &&
        !i.parent_id &&
        matchesFilters(i),
    );
    if (activeSprint) {
      return nonTriage.filter((i) => i.sprint_id === activeSprint.id);
    }
    return nonTriage;
  }, [allIssues, activeSprint, matchesFilters]);

  const createIssueMut = useMutation({
    mutationFn: api.createIssue,
    onSuccess: (created) => {
      qc.invalidateQueries({ queryKey: ['issues', projectId] });
      setTitle('');
      setDesc('');
      setDodText('');
      setCreateEpicId('');
      setCreateSprintId('');
      setCreateOpen(false);
      notify(`Created ${created.issue.key}`);
    },
    onError: (err: Error) => notify(err.message),
  });

  const quickAddMut = useMutation({
    mutationFn: ({ status, title }: { status: IssueStatus; title: string }) =>
      api.createIssue({
        project_id: projectId,
        sprint_id: activeSprint?.id ?? null,
        issue_type: 'task',
        status,
        priority: 'medium',
        title,
      }),
    onSuccess: (created) => {
      qc.invalidateQueries({ queryKey: ['issues', projectId] });
      notify(`Created ${created.issue.key}`);
    },
    onError: (err: Error) => notify(err.message),
  });

  const loadSampleMut = useMutation({
    mutationFn: async () => {
      if (!projectId) return;
      let sprint = activeSprint;
      const today = new Date().toISOString().slice(0, 10);
      const twoWeeks = new Date(Date.now() + 14 * 86_400_000)
        .toISOString()
        .slice(0, 10);
      if (!sprint) {
        const created = await api.createSprint(
          projectId,
          'Sprint 1',
          'Ship auth, SQLite WAL backups, and live sprint telemetry',
          today,
          twoWeeks,
        );
        sprint = await api.startSprint(created.id);
      }

      const nextSprint = await api.createSprint(
        projectId,
        'Sprint 2',
        'Expand MCP agent workflows and CSV burndown exports',
      );

      const coreEpic = await api.createIssue({
        project_id: projectId,
        issue_type: 'epic',
        status: 'in_progress',
        priority: 'high',
        title: 'Core Platform & Security',
        description: 'Foundational storage, authentication, and realtime sync.',
      });

      const doneTicket = await api.createIssue({
        project_id: projectId,
        sprint_id: sprint.id,
        epic_id: coreEpic.issue.id,
        issue_type: 'task',
        status: 'done',
        priority: 'medium',
        title: 'Checkpoint SQLite WAL cleanly on shutdown',
        description:
          'Ensure `PRAGMA wal_checkpoint(TRUNCATE)` runs before the process exits on SIGTERM.',
        tags: ['storage', 'ops'],
        assignee_dev: currentUser?.name ?? 'maya',
        dod_labels: [
          'WAL truncates on SIGTERM',
          'Integration test passes',
        ],
      });
      await api.setPokerState(doneTicket.issue.key, { apply_points: 3 });
      for (const item of doneTicket.dod_items) {
        await api.toggleDod(item.id, true);
      }

      const reviewTicket = await api.createIssue({
        project_id: projectId,
        sprint_id: sprint.id,
        epic_id: coreEpic.issue.id,
        issue_type: 'story',
        status: 'in_review',
        priority: 'high',
        title: 'Enforce CSRF origin check on state-changing routes',
        description: [
          '## Scope',
          'Reject cross-origin `POST`, `PATCH`, and `DELETE` requests when auth is enabled.',
          '',
          '- Validate `Origin` against `KVIKK_PUBLIC_URL`',
          '- Allow same-origin requests on `localhost`',
          '- Reference [OWASP CSRF Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/Cross-Site_Request_Forgery_Prevention_Cheat_Sheet.html)',
          '',
          '```rust',
          'if origin != expected_origin { return StatusCode::FORBIDDEN; }',
          '```',
        ].join('\n'),
        tags: ['security', 'api'],
        assignee_dev: currentUser?.name ?? 'maya',
        assignee_reviewer: 'kenji',
        dod_labels: [
          'Rejects mismatched Origin header',
          'Tests cover localhost and HTTPS origins',
        ],
      });
      await api.setPokerState(reviewTicket.issue.key, { apply_points: 5 });

      const progressTicket = await api.createIssue({
        project_id: projectId,
        sprint_id: sprint.id,
        epic_id: coreEpic.issue.id,
        issue_type: 'story',
        status: 'in_progress',
        priority: 'high',
        title: 'Stream SSE updates on sprint rollover',
        description:
          'Broadcast an event when unfinished tickets roll back to the backlog so open tabs refresh immediately.',
        tags: ['realtime'],
        assignee_dev: 'devon',
        dod_labels: [
          'Reconnects after server restart',
          'No duplicate ticket rows',
        ],
      });
      await api.setPokerState(progressTicket.issue.key, { apply_points: 3 });

      const todoTicket = await api.createIssue({
        project_id: projectId,
        sprint_id: sprint.id,
        issue_type: 'bug',
        status: 'todo',
        priority: 'medium',
        title: 'Prevent duplicate column quick-add on rapid Enter press',
        description:
          'Disable submit while the mutation is in flight so double taps never create twin cards.',
        tags: ['web', 'ux'],
        dod_labels: [
          'Rapid Enter creates one ticket',
          'Typecheck and Vite build pass',
        ],
      });
      await api.setPokerState(todoTicket.issue.key, { apply_points: 2 });

      const plannedTicket = await api.createIssue({
        project_id: projectId,
        sprint_id: nextSprint.id,
        epic_id: coreEpic.issue.id,
        issue_type: 'story',
        status: 'todo',
        priority: 'medium',
        title: 'Export sprint burndown table as CSV',
        description: 'Add a one-click CSV download beside the burndown chart.',
        tags: ['reporting'],
      });
      await api.setPokerState(plannedTicket.issue.key, { apply_points: 5 });

      const backlogTicket = await api.createIssue({
        project_id: projectId,
        sprint_id: null,
        issue_type: 'task',
        status: 'todo',
        priority: 'low',
        title: 'Document systemd hardening profile for Linux VPS',
        description: 'Add copy-paste unit file with DynamicUser and StateDirectory.',
        tags: ['ops', 'docs'],
      });
      await api.setPokerState(backlogTicket.issue.key, { apply_points: 2 });

      await api.createIssue({
        project_id: projectId,
        sprint_id: null,
        issue_type: 'bug',
        status: 'triage',
        priority: 'urgent',
        title: 'Agent report: slow search query on 5k issues',
        description:
          'Full-table `LIKE` scan on description takes 180ms at 5,000 rows. Evaluate FTS5 index.',
        tags: ['perf', 'sqlite'],
      });

      await api.createIssue({
        project_id: projectId,
        sprint_id: null,
        issue_type: 'story',
        status: 'triage',
        priority: 'medium',
        title: 'Map OIDC group claims to workspace roles',
        description: 'Allow read-only viewers alongside editors via OIDC claims.',
        tags: ['auth'],
      });

      await api.createRetro({
        project_id: projectId,
        sprint_id: sprint.id,
        column_kind: 'went_well',
        body: 'Single-binary SQLite setup cut local onboarding to under 30 seconds.',
      });
      await api.createRetro({
        project_id: projectId,
        sprint_id: sprint.id,
        column_kind: 'needs_work',
        body: 'Review queue backed up on Friday afternoon before release.',
      });
      await api.createRetro({
        project_id: projectId,
        sprint_id: sprint.id,
        column_kind: 'action_item',
        body: 'Cap In review column to 3 tickets per engineer.',
      });
    },
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ['sprints', projectId] });
      qc.invalidateQueries({ queryKey: ['issues', projectId] });
      qc.invalidateQueries({ queryKey: ['retro'] });
      qc.invalidateQueries({ queryKey: ['health'] });
      qc.invalidateQueries({ queryKey: ['burndown'] });
      notify('Loaded sample sprint');
    },
    onError: (err: Error) => notify(err.message),
  });

  const moveIssueMut = useMutation({
    mutationFn: (args: {
      key: string;
      status: IssueStatus;
      before_issue_id?: string | null;
      after_issue_id?: string | null;
      expected_updated_at: number;
    }) =>
      api.moveIssue(args.key, {
        status: args.status,
        before_issue_id: args.before_issue_id,
        after_issue_id: args.after_issue_id,
        expected_updated_at: args.expected_updated_at,
      }),
    onSuccess: () => qc.invalidateQueries({ queryKey: ['issues', projectId] }),
    onError: (err: Error) => {
      qc.invalidateQueries({ queryKey: ['issues', projectId] });
      notify(err.message);
    },
  });

  const quickUpdateMut = useMutation({
    mutationFn: ({
      key,
      patch,
    }: {
      key: string;
      patch: Parameters<typeof api.updateIssue>[1];
    }) => api.updateIssue(key, patch),
    onSuccess: () => qc.invalidateQueries({ queryKey: ['issues', projectId] }),
    onError: (err: Error) => notify(err.message),
  });

  const bulkMut = useMutation({
    mutationFn: api.bulkUpdateIssues,
    onSuccess: (res) => {
      setSelectedKeys([]);
      qc.invalidateQueries({ queryKey: ['issues', projectId] });
      notify(`Updated ${res.updated} ticket(s)`);
    },
    onError: (err: Error) => notify(err.message),
  });

  const importMut = useMutation({
    mutationFn: api.importWorkspace,
    onSuccess: (res) => {
      qc.invalidateQueries({ queryKey: ['projects'] });
      qc.invalidateQueries({ queryKey: ['sprints'] });
      qc.invalidateQueries({ queryKey: ['issues'] });
      notify(`Imported ${res.issues} ticket(s), ${res.projects} project(s)`);
    },
    onError: (err: Error) => notify(err.message),
  });

  const toggleSelectKey = (key: string) => {
    setSelectedKeys((prev) =>
      prev.includes(key) ? prev.filter((k) => k !== key) : [...prev, key],
    );
  };

  const createSprintMut = useMutation({
    mutationFn: async () => {
      const created = await api.createSprint(projectId, sprintName, sprintGoal);
      return api.startSprint(created.id);
    },
    onSuccess: (sprint) => {
      qc.invalidateQueries({ queryKey: ['sprints', projectId] });
      setSprintName('');
      setSprintGoal('');
      setSprintOpen(false);
      notify(`Started ${sprint.name}`);
    },
    onError: (err: Error) => notify(err.message),
  });

  const completeSprintMut = useMutation({
    mutationFn: (id: string) => api.completeSprint(id),
    onSuccess: (res) => {
      qc.invalidateQueries({ queryKey: ['sprints', projectId] });
      qc.invalidateQueries({ queryKey: ['issues', projectId] });
      notify(
        res.rolled_over > 0
          ? `Sprint completed. ${res.rolled_over} unfinished tickets returned to backlog.`
          : 'Sprint completed with zero carryover.',
      );
    },
  });

  // Global keyboard shortcuts (C create, Cmd/Ctrl+K search, 1-6 views, J/K + A/D triage)
  useEffect(() => {
    if (!isAuthed) return;
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const typing =
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT' ||
          target.isContentEditable);

      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setSearchOpen(true);
        return;
      }

      if (
        typing ||
        createOpen ||
        projectOpen ||
        sprintOpen ||
        standupOpen ||
        searchOpen ||
        activeIssueKey
      ) {
        return;
      }

      if (e.key === '?') {
        e.preventDefault();
        setShortcutsOpen((prev) => !prev);
        return;
      }

      if (shortcutsOpen) {
        return;
      }

      if (e.key.toLowerCase() === 'c') {
        e.preventDefault();
        setCreateStatus(tab === 'triage' ? 'triage' : 'todo');
        setCreateSprintId(tab === 'board' && activeSprint ? activeSprint.id : '');
        setCreateOpen(true);
      } else if (e.key === '/') {
        e.preventDefault();
        setSearchOpen(true);
      } else if (e.key === '1') {
        setTab('backlog');
      } else if (e.key === '2') {
        setTab('board');
      } else if (e.key === '3') {
        setTab('triage');
      } else if (e.key === '4') {
        setTab('retro');
      } else if (e.key === '5') {
        setTab('health');
      } else if (e.key === '6') {
        setTab('team');
      } else if (tab === 'triage' && triageIssues.length > 0) {
        const clamped = Math.min(triageCursor, triageIssues.length - 1);
        const current = triageIssues[clamped];
        if (e.key.toLowerCase() === 'j') {
          setTriageCursor(Math.min(clamped + 1, triageIssues.length - 1));
        } else if (e.key.toLowerCase() === 'k') {
          setTriageCursor(Math.max(clamped - 1, 0));
        } else if (e.key.toLowerCase() === 'a' && current) {
          quickUpdateMut.mutate({
            key: current.key,
            patch: {
              status: 'todo',
              sprint_id: activeSprint?.id ?? null,
              expected_updated_at: current.updated_at,
            },
          });
          notify(`Accepted ${current.key}`);
        } else if (e.key.toLowerCase() === 'd' && current) {
          quickUpdateMut.mutate({
            key: current.key,
            patch: {
              status: 'declined',
              expected_updated_at: current.updated_at,
            },
          });
          notify(`Declined ${current.key}`);
        }
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    activeIssueKey,
    activeSprint,
    createOpen,
    isAuthed,
    notify,
    projectOpen,
    quickUpdateMut,
    searchOpen,
    shortcutsOpen,
    sprintOpen,
    standupOpen,
    tab,
    triageCursor,
    triageIssues,
  ]);

  const handleCreateSubmit = (e: FormEvent) => {
    e.preventDefault();
    if (!title.trim() || !projectId) return;
    const dod_labels = dodText
      .split('\n')
      .map((s) => s.trim())
      .filter(Boolean);
    createIssueMut.mutate({
      project_id: projectId,
      sprint_id:
        createStatus === 'triage' || issueType === 'epic'
          ? null
          : createSprintId || null,
      epic_id: issueType === 'epic' ? null : createEpicId || null,
      issue_type: issueType,
      status: createStatus,
      priority,
      title: title.trim(),
      description: desc.trim(),
      dod_labels,
    });
  };

  if (authQuery.isLoading) {
    return (
      <div className="auth-loading">
        <img src="/icon.svg" alt="" className="brand-mark" />
        <span className="issue-key">Checking session...</span>
      </div>
    );
  }

  if (authQuery.data?.auth_enabled && !authQuery.data.authenticated) {
    return <AuthScreen status={authQuery.data} />;
  }

  const selectTab = (next: WorkspaceTab) => {
    setTab(next);
    setSidebarOpen(false);
  };

  return (
    <div className="workspace-shell">
      {sidebarOpen ? (
        <div
          className="sidebar-backdrop"
          onClick={() => setSidebarOpen(false)}
          aria-hidden="true"
        />
      ) : null}

      <aside
        className={`sidebar ${sidebarOpen ? 'is-open' : ''}`}
        aria-label="Workspace navigation"
      >
        <div className="sidebar-head">
          <a
            href="/"
            className="sidebar-brand"
            onClick={(e) => {
              e.preventDefault();
              selectTab('backlog');
            }}
          >
            <img src="/icon.svg" alt="" className="brand-mark" />
            <span>KVIKK</span>
          </a>
          <button
            type="button"
            className="btn-text mobile-close-btn"
            onClick={() => setSidebarOpen(false)}
            aria-label="Close navigation"
          >
            Close
          </button>
        </div>

        <div className="sidebar-project">
          <label htmlFor="sidebar-project-select">Project</label>
          <select
            id="sidebar-project-select"
            value={projectId}
            onChange={(e) => {
              if (e.target.value === '__new__') {
                setProjectOpen(true);
              } else {
                setSelectedProjectId(e.target.value);
              }
            }}
          >
            {(projectsQuery.data ?? []).map((p) => (
              <option key={p.id} value={p.id}>
                {p.name} ({p.key})
              </option>
            ))}
            <option value="__new__">+ New project</option>
          </select>
        </div>

        <nav className="sidebar-nav" aria-label="Views">
          <button
            type="button"
            className="nav-item"
            aria-current={tab === 'backlog' ? 'page' : undefined}
            onClick={() => selectTab('backlog')}
          >
            <span>Backlog &amp; Sprints</span>
            <span className="count-num">{backlogCount}</span>
          </button>
          <button
            type="button"
            className="nav-item"
            aria-current={tab === 'board' ? 'page' : undefined}
            onClick={() => selectTab('board')}
          >
            <span>Active Board</span>
            <span className="count-num">{boardIssues.length}</span>
          </button>
          <button
            type="button"
            className="nav-item"
            aria-current={tab === 'triage' ? 'page' : undefined}
            onClick={() => selectTab('triage')}
          >
            <span>Triage Inbox</span>
            <span className="count-num">{triageIssues.length}</span>
          </button>
          <button
            type="button"
            className="nav-item"
            aria-current={tab === 'retro' ? 'page' : undefined}
            onClick={() => selectTab('retro')}
          >
            <span>Retrospective</span>
          </button>
          <button
            type="button"
            className="nav-item"
            aria-current={tab === 'health' ? 'page' : undefined}
            onClick={() => selectTab('health')}
          >
            <span>Flow Health</span>
          </button>
          <button
            type="button"
            className="nav-item"
            aria-current={tab === 'team' ? 'page' : undefined}
            onClick={() => selectTab('team')}
          >
            <span>Team &amp; Tokens</span>
            <span className="count-num">{usersQuery.data?.length ?? 0}</span>
          </button>
        </nav>

        <div className="sidebar-foot">
          <div className="sidebar-user">
            <span className="sidebar-user-name">
              {currentUser?.name ?? 'Local mode'}
            </span>
            <span className="issue-key">
              {currentUser ? currentUser.role : 'no-auth'}
            </span>
          </div>
          {authQuery.data?.auth_enabled ? (
            <button
              type="button"
              className="btn-ghost"
              onClick={() => logoutMut.mutate()}
            >
              Sign out
            </button>
          ) : null}
        </div>
      </aside>

      <div className="workspace-content">
        <header className="topbar">
          <div className="topbar-left">
            <button
              type="button"
              className="btn-ghost mobile-menu-btn"
              onClick={() => setSidebarOpen(true)}
            >
              Menu
            </button>
            <div className="topbar-crumb">
              <h1 className="subbar-title">
                {tab === 'backlog'
                  ? 'Backlog & sprint planning'
                  : tab === 'board'
                    ? activeSprint
                      ? activeSprint.name
                      : 'Active board'
                    : tab === 'triage'
                      ? 'Triage inbox'
                      : tab === 'retro'
                        ? 'Sprint retrospective'
                        : tab === 'health'
                          ? 'Flow health'
                          : 'Team & API tokens'}
              </h1>
              {tab === 'board' && activeSprint?.goal ? (
                <span className="subbar-meta">{activeSprint.goal}</span>
              ) : null}
              {tab === 'triage' ? (
                <span className="subbar-meta">
                  J/K navigate · A accept · D decline
                </span>
              ) : null}
            </div>
          </div>

          <div className="topbar-right">
            <button
              type="button"
              className="btn-ghost"
              onClick={() => setStandupOpen(true)}
            >
              Standup
            </button>
            {tab === 'board' && !activeSprint ? (
              <button
                type="button"
                className="btn-ghost"
                onClick={() => setSprintOpen(true)}
              >
                Start sprint
              </button>
            ) : null}
            {tab === 'board' && activeSprint ? (
              <button
                type="button"
                className="btn-ghost"
                onClick={() => completeSprintMut.mutate(activeSprint.id)}
              >
                Complete sprint
              </button>
            ) : null}
            <button
              type="button"
              className="btn-ghost"
              onClick={() => setSearchOpen(true)}
            >
              Search<span className="kbd">⌘K</span>
            </button>
            <button
              type="button"
              className="btn-ghost"
              onClick={toggleTheme}
              aria-label={`Switch to ${scheme === 'dark' ? 'light' : 'dark'} theme`}
            >
              {scheme === 'dark' ? 'Light' : 'Dark'}
            </button>
            <button
              type="button"
              className="btn-primary"
              onClick={() => {
                setCreateStatus(tab === 'triage' ? 'triage' : 'todo');
                setCreateSprintId(
                  tab === 'board' && activeSprint ? activeSprint.id : '',
                );
                setCreateOpen(true);
              }}
            >
              New ticket<span className="kbd">C</span>
            </button>
          </div>
        </header>

        {(tab === 'board' || tab === 'backlog') ? (
          <div className="filter-bar" aria-label="Filter tickets">
            <select
              aria-label="Filter by priority"
              value={filterPriority}
              onChange={(e) => setFilterPriority(e.target.value)}
            >
              <option value="">All priorities</option>
              <option value="urgent">Urgent</option>
              <option value="high">High</option>
              <option value="medium">Medium</option>
              <option value="low">Low</option>
            </select>

            <select
              aria-label="Filter by tag"
              value={filterTag}
              onChange={(e) => setFilterTag(e.target.value)}
            >
              <option value="">All tags</option>
              {availableTags.map((t) => (
                <option key={t} value={t}>
                  #{t}
                </option>
              ))}
            </select>

            <input
              aria-label="Filter by owner or agent"
              value={filterOwner}
              onChange={(e) => setFilterOwner(e.target.value)}
              placeholder="Filter owner / agent..."
            />

            {(filterPriority || filterTag || filterOwner) ? (
              <button
                type="button"
                className="btn-text"
                onClick={() => {
                  setFilterPriority('');
                  setFilterTag('');
                  setFilterOwner('');
                }}
              >
                Clear filters
              </button>
            ) : null}
          </div>
        ) : null}

        <main className="workspace-main">
          {projectId && !issuesQuery.isLoading && allIssues.length === 0 ? (
            <div className="sample-banner">
              <div className="sample-banner-copy">
                <strong>This project has no tickets yet.</strong>
                <span>
                  Load a sample sprint with an Epic, planned sprint, DoD checklists, and Triage items to explore the full workflow.
                </span>
              </div>
              <button
                type="button"
                className="btn-primary"
                disabled={loadSampleMut.isPending}
                onClick={() => loadSampleMut.mutate()}
              >
                {loadSampleMut.isPending
                  ? 'Loading sample...'
                  : 'Load sample sprint'}
              </button>
            </div>
          ) : null}

          {tab === 'board' && !activeSprint && allIssues.length > 0 ? (
            <div className="sample-banner">
              <div className="sample-banner-copy">
                <strong>No active sprint running.</strong>
                <span>
                  Plan tickets in Backlog &amp; Sprints and start a sprint to focus this board.
                </span>
              </div>
              <button
                type="button"
                className="btn-primary"
                onClick={() => setTab('backlog')}
              >
                Go to Sprint Planning
              </button>
            </div>
          ) : null}

          {tab === 'backlog' && projectId ? (
            <BacklogSprintView
              projectId={projectId}
              sprints={sprintsQuery.data ?? []}
              allIssues={planningIssues}
              selectedKeys={selectedKeys}
              onToggleSelectKey={toggleSelectKey}
              onClearSelected={() => setSelectedKeys([])}
              onSelectIssue={setActiveIssueKey}
              onNotify={notify}
            />
          ) : null}

          {tab === 'board' ? (
            <BoardView
              issues={boardIssues}
              epicTitles={epicTitles}
              onSelectIssue={setActiveIssueKey}
              onMoveIssue={(args) => moveIssueMut.mutate(args)}
              onQuickAdd={(status, quickTitle) =>
                quickAddMut.mutate({ status, title: quickTitle })
              }
            />
          ) : null}

          {tab === 'triage' ? (
            <div className="list-panel">
              {selectedKeys.length > 0 ? (
                <div className="bulk-bar">
                  <span className="issue-key">
                    {selectedKeys.length} selected
                  </span>
                  <div className="list-row-actions">
                    <button
                      type="button"
                      className="btn-primary"
                      onClick={() =>
                        bulkMut.mutate({
                          keys: selectedKeys,
                          status: 'todo',
                          sprint_id: activeSprint?.id ?? null,
                        })
                      }
                    >
                      Accept selected
                    </button>
                    <button
                      type="button"
                      className="btn-ghost"
                      onClick={() =>
                        bulkMut.mutate({
                          keys: selectedKeys,
                          status: 'declined',
                        })
                      }
                    >
                      Decline selected
                    </button>
                    <button
                      type="button"
                      className="btn-text"
                      onClick={() => setSelectedKeys([])}
                    >
                      Clear
                    </button>
                  </div>
                </div>
              ) : null}
              {triageIssues.length === 0 ? (
                <p className="empty-state">
                  Triage inbox is clear. Items filed via kvikk mcp or kvikk triage appear here.
                </p>
              ) : (
                triageIssues.map((issue, idx) => (
                  <div
                    key={issue.id}
                    className={`list-row ${idx === Math.min(triageCursor, triageIssues.length - 1) ? 'is-selected' : ''}`}
                  >
                    <input
                      type="checkbox"
                      checked={selectedKeys.includes(issue.key)}
                      onChange={() => toggleSelectKey(issue.key)}
                      aria-label={`Select ${issue.key}`}
                    />
                    <button
                      type="button"
                      className="list-row-main"
                      onClick={() => setActiveIssueKey(issue.key)}
                    >
                      <span className="type-code" data-type={issue.issue_type}>
                        {(issue.issue_type || 'task').toUpperCase()}
                      </span>
                      <span className="issue-key">{issue.key}</span>
                      <span className="list-row-title">{issue.title}</span>
                      <span
                        className="priority-text"
                        data-priority={issue.priority}
                      >
                        {issue.priority}
                      </span>
                    </button>
                    <div className="list-row-actions">
                      <button
                        type="button"
                        className="btn-primary"
                        onClick={() => {
                          quickUpdateMut.mutate({
                            key: issue.key,
                            patch: {
                              status: 'todo',
                              sprint_id: activeSprint?.id ?? null,
                              expected_updated_at: issue.updated_at,
                            },
                          });
                          notify(`Accepted ${issue.key}`);
                        }}
                      >
                        Accept
                      </button>
                      <button
                        type="button"
                        className="btn-ghost"
                        onClick={() => {
                          quickUpdateMut.mutate({
                            key: issue.key,
                            patch: {
                              status: 'declined',
                              expected_updated_at: issue.updated_at,
                            },
                          });
                          notify(`Declined ${issue.key}`);
                        }}
                      >
                        Decline
                      </button>
                    </div>
                  </div>
                ))
              )}
            </div>
          ) : null}

          {tab === 'retro' && projectId ? (
            <RetroView
              projectId={projectId}
              sprintId={activeSprint?.id ?? null}
              onSelectIssue={setActiveIssueKey}
              onNotify={notify}
            />
          ) : null}

          {tab === 'health' && projectId ? (
            <HealthView
              projectId={projectId}
              activeSprintId={activeSprint?.id ?? null}
              onSelectIssue={setActiveIssueKey}
            />
          ) : null}

          {tab === 'team' ? (
            <TeamView currentUser={currentUser} onNotify={notify} />
          ) : null}
        </main>

        <footer className="statusbar">
          <span className="statusbar-left">
            C new ticket · / search · 1-6 views ·{' '}
            <button
              type="button"
              className="statusbar-btn"
              onClick={() => setShortcutsOpen(true)}
            >
              ? shortcuts
            </button>
          </span>
          <span>
            SQLite WAL · {sseConnected ? 'SSE live' : 'SSE reconnecting'} · MCP /mcp ·{' '}
            <a
              href="/api/export"
              download="kvikk-export.json"
              style={{ color: 'inherit' }}
            >
              Export JSON
            </a>
            {' · '}
            <label className="import-link">
              Import JSON
              <input
                type="file"
                accept="application/json"
                hidden
                onChange={async (e) => {
                  const file = e.target.files?.[0];
                  if (!file) return;
                  try {
                    const parsed = JSON.parse(await file.text());
                    importMut.mutate(parsed);
                  } catch {
                    notify('Invalid JSON file');
                  }
                  e.target.value = '';
                }}
              />
            </label>
          </span>
        </footer>
      </div>

      {/* Create Ticket Modal */}
      <ModalDialog
        open={createOpen}
        title="New ticket"
        onClose={() => setCreateOpen(false)}
        footer={
          <>
            <button
              type="button"
              className="btn-ghost"
              onClick={() => setCreateOpen(false)}
            >
              Cancel
            </button>
            <button
              type="submit"
              form="create-ticket-form"
              className="btn-primary"
              disabled={createIssueMut.isPending}
            >
              Create ticket
            </button>
          </>
        }
      >
        <form
          id="create-ticket-form"
          onSubmit={handleCreateSubmit}
          className="field"
        >
          <div className="field">
            <label htmlFor="new-title">Title</label>
            <input
              id="new-title"
              autoFocus
              required
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              placeholder="Ship SQLite WAL backup command"
            />
          </div>

          <div className="field-row">
            <div className="field">
              <label htmlFor="new-type">Type</label>
              <select
                id="new-type"
                value={issueType}
                onChange={(e) => setIssueType(e.target.value as IssueType)}
              >
                <option value="story">Story</option>
                <option value="bug">Bug</option>
                <option value="task">Task</option>
                <option value="epic">Epic</option>
              </select>
            </div>
            <div className="field">
              <label htmlFor="new-status">Status</label>
              <select
                id="new-status"
                value={createStatus}
                onChange={(e) => setCreateStatus(e.target.value as IssueStatus)}
              >
                <option value="todo">Todo</option>
                <option value="triage">Triage inbox</option>
                <option value="in_progress">In progress</option>
              </select>
            </div>
            <div className="field">
              <label htmlFor="new-priority">Priority</label>
              <select
                id="new-priority"
                value={priority}
                onChange={(e) => setPriority(e.target.value as IssuePriority)}
              >
                <option value="low">Low</option>
                <option value="medium">Medium</option>
                <option value="high">High</option>
                <option value="urgent">Urgent</option>
              </select>
            </div>
          </div>

          {issueType !== 'epic' ? (
            <div className="field-row">
              <div className="field">
                <label htmlFor="new-sprint">Sprint</label>
                <select
                  id="new-sprint"
                  value={createSprintId}
                  onChange={(e) => setCreateSprintId(e.target.value)}
                >
                  <option value="">Backlog</option>
                  {openSprints.map((s) => (
                    <option key={s.id} value={s.id}>
                      {s.name} ({s.status})
                    </option>
                  ))}
                </select>
              </div>
              <div className="field">
                <label htmlFor="new-epic">Epic</label>
                <select
                  id="new-epic"
                  value={createEpicId}
                  onChange={(e) => setCreateEpicId(e.target.value)}
                >
                  <option value="">No epic</option>
                  {epics.map((ep) => (
                    <option key={ep.id} value={ep.id}>
                      {ep.key} {ep.title}
                    </option>
                  ))}
                </select>
              </div>
            </div>
          ) : null}

          <div className="field">
            <label htmlFor="new-desc">Description (Markdown)</label>
            <textarea
              id="new-desc"
              value={desc}
              onChange={(e) => setDesc(e.target.value)}
              placeholder="Context, edge cases, or implementation notes"
            />
          </div>

          <div className="field">
            <label htmlFor="new-dod">
              Definition of done (one item per line)
            </label>
            <textarea
              id="new-dod"
              value={dodText}
              onChange={(e) => setDodText(e.target.value)}
              placeholder={'Unit tests pass\nDocs updated'}
            />
          </div>
        </form>
      </ModalDialog>

      {/* Create Project Modal */}
      <ModalDialog
        open={projectOpen}
        title="New project"
        onClose={() => setProjectOpen(false)}
        footer={
          <>
            <button
              type="button"
              className="btn-ghost"
              onClick={() => setProjectOpen(false)}
            >
              Cancel
            </button>
            <button
              type="submit"
              form="create-project-form"
              className="btn-primary"
              disabled={createProjectMut.isPending}
            >
              Create project
            </button>
          </>
        }
      >
        <form
          id="create-project-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (projKey.trim() && projName.trim()) createProjectMut.mutate();
          }}
          className="field"
        >
          <div className="field">
            <label htmlFor="proj-key">Key (1-8 chars)</label>
            <input
              id="proj-key"
              autoFocus
              required
              maxLength={8}
              value={projKey}
              onChange={(e) => setProjKey(e.target.value.toUpperCase())}
              placeholder="API"
            />
          </div>
          <div className="field">
            <label htmlFor="proj-name">Project name</label>
            <input
              id="proj-name"
              required
              value={projName}
              onChange={(e) => setProjName(e.target.value)}
              placeholder="Backend Platform"
            />
          </div>
        </form>
      </ModalDialog>

      {/* Start Sprint Modal */}
      <ModalDialog
        open={sprintOpen}
        title="Start a sprint"
        onClose={() => setSprintOpen(false)}
        footer={
          <>
            <button
              type="button"
              className="btn-ghost"
              onClick={() => setSprintOpen(false)}
            >
              Cancel
            </button>
            <button
              type="submit"
              form="create-sprint-form"
              className="btn-primary"
            >
              Start sprint
            </button>
          </>
        }
      >
        <form
          id="create-sprint-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (sprintName.trim()) createSprintMut.mutate();
          }}
          className="field"
        >
          <div className="field">
            <label htmlFor="sprint-name">Sprint name</label>
            <input
              id="sprint-name"
              autoFocus
              required
              value={sprintName}
              onChange={(e) => setSprintName(e.target.value)}
              placeholder="Sprint 1"
            />
          </div>
          <div className="field">
            <label htmlFor="sprint-goal">Goal</label>
            <input
              id="sprint-goal"
              value={sprintGoal}
              onChange={(e) => setSprintGoal(e.target.value)}
              placeholder="Ship local board and MCP tools"
            />
          </div>
        </form>
      </ModalDialog>

      {/* Async Standup Digest Modal */}
      <ModalDialog
        open={standupOpen}
        title="Daily standup digest (24h)"
        onClose={() => setStandupOpen(false)}
        footer={
          <>
            <button
              type="button"
              className="btn-ghost"
              onClick={() => setStandupOpen(false)}
            >
              Close
            </button>
            <button
              type="button"
              className="btn-primary"
              disabled={!standupQuery.data}
              onClick={async () => {
                if (!standupQuery.data) return;
                await navigator.clipboard.writeText(standupQuery.data.markdown);
                notify('Copied standup Markdown');
              }}
            >
              Copy Markdown
            </button>
          </>
        }
      >
        {standupQuery.isLoading || !standupQuery.data ? (
          <p className="empty-state">Generating digest from issue_events...</p>
        ) : (
          <pre className="standup-pre">{standupQuery.data.markdown}</pre>
        )}
      </ModalDialog>

      {/* Search / Command Palette Modal */}
      <ModalDialog
        open={searchOpen}
        title="Search tickets"
        onClose={() => {
          setSearchOpen(false);
          setSearchText('');
        }}
      >
        <div className="field">
          <input
            autoFocus
            value={searchText}
            onChange={(e) => setSearchText(e.target.value)}
            placeholder="Search by key (KVK-1), title, or description..."
            aria-label="Search tickets"
          />
        </div>
        <div className="list-panel">
          {(searchQuery.data ?? []).length === 0 ? (
            <p className="empty-state">No matching tickets.</p>
          ) : (
            (searchQuery.data ?? []).map((issue) => (
              <div key={issue.id} className="list-row">
                <button
                  type="button"
                  className="list-row-main"
                  onClick={() => {
                    setSearchOpen(false);
                    setSearchText('');
                    setActiveIssueKey(issue.key);
                  }}
                >
                  <span className="type-code" data-type={issue.issue_type}>
                    {(issue.issue_type || 'task').toUpperCase()}
                  </span>
                  <span className="issue-key">{issue.key}</span>
                  <span className="list-row-title">{issue.title}</span>
                  <span className="priority-text">
                    {issue.status.replace('_', ' ')}
                  </span>
                </button>
              </div>
            ))
          )}
        </div>
      </ModalDialog>

      {/* Keyboard Shortcuts Modal */}
      <ModalDialog
        open={shortcutsOpen}
        title="Keyboard shortcuts"
        onClose={() => setShortcutsOpen(false)}
      >
        <div className="shortcut-grid">
          <div className="shortcut-row">
            <span className="shortcut-keys">
              <kbd className="shortcut-key">C</kbd>
            </span>
            <span>New ticket</span>
          </div>
          <div className="shortcut-row">
            <span className="shortcut-keys">
              <kbd className="shortcut-key">/</kbd>
              <kbd className="shortcut-key">Cmd+K</kbd>
            </span>
            <span>Search tickets</span>
          </div>
          <div className="shortcut-row">
            <span className="shortcut-keys">
              <kbd className="shortcut-key">1</kbd>
              <kbd className="shortcut-key">6</kbd>
            </span>
            <span>
              Switch views (Backlog, Board, Triage, Retro, Health, Team)
            </span>
          </div>
          <div className="shortcut-row">
            <span className="shortcut-keys">
              <kbd className="shortcut-key">J</kbd>
              <kbd className="shortcut-key">K</kbd>
            </span>
            <span>Move triage selection down or up</span>
          </div>
          <div className="shortcut-row">
            <span className="shortcut-keys">
              <kbd className="shortcut-key">A</kbd>
              <kbd className="shortcut-key">D</kbd>
            </span>
            <span>Accept or decline selected triage ticket</span>
          </div>
          <div className="shortcut-row">
            <span className="shortcut-keys">
              <kbd className="shortcut-key">?</kbd>
            </span>
            <span>Toggle keyboard shortcuts</span>
          </div>
        </div>
      </ModalDialog>

      <IssueDetailModal
        issueKey={activeIssueKey}
        sprints={sprintsQuery.data ?? []}
        epics={epics}
        users={usersQuery.data ?? []}
        currentUser={currentUser}
        onClose={() => setActiveIssueKey(null)}
        onNotify={notify}
      />

      {toast ? (
        <div className="toast" role="status" aria-live="polite">
          {toast}
        </div>
      ) : null}
    </div>
  );
}
