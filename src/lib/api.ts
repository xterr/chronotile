import { invoke as tauriInvoke } from "@tauri-apps/api/core"

let activeRequests = 0
const loadingListeners = new Set<() => void>()

function notifyLoading() {
  for (const listener of loadingListeners) listener()
}

export function subscribeLoading(listener: () => void): () => void {
  loadingListeners.add(listener)
  return () => loadingListeners.delete(listener)
}

export function isLoading(): boolean {
  return activeRequests > 0
}

function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  activeRequests++
  notifyLoading()
  return tauriInvoke<T>(cmd, args).finally(() => {
    activeRequests--
    notifyLoading()
  })
}

/** Emitted by the backend when a service's status, version or sync state changes. */
export const SERVICES_CHANGED_EVENT = "chronotile://services-changed"
/** Emitted (debounced) by the backend after a sync wrote to the cache. */
export const DATA_CHANGED_EVENT = "chronotile://data-changed"
/** Emitted (debounced) by the backend when live token activity was recorded. */
export const LIVE_CHANGED_EVENT = "chronotile://live-changed"
/** Emitted when a session starts or stops waiting on the user. */
export const ATTENTION_CHANGED_EVENT = "chronotile://attention-changed"
/** Sent by the tray popover to the main window; the payload is a `SessionRow`. */
export const OPEN_SESSION_EVENT = "chronotile://open-session"
/** Sent by the tray popover to the main window; the payload is a page id. */
export const OPEN_PAGE_EVENT = "chronotile://open-page"

export type ServiceStatus =
  "online" | "offline" | "unauthorized" | "incompatible"

export interface Service {
  key: string
  name: string
  kind: "local" | "remote"
  auto: boolean
  /** Registration path or URL; never the password. */
  location: string
  status: ServiceStatus
  version: string | null
  syncing: boolean
  progress: { done: number; total: number } | null
  lastSynced: number | null
  /** Cached session count. */
  sessions: number
}

export interface TokenTotals {
  input: number
  output: number
  reasoning: number
  cacheRead: number
  cacheWrite: number
}

export interface RangeArgs {
  services: string[]
  from?: number
  to?: number
  project?: string
}

export interface AddServiceArgs {
  path?: string
  url?: string
  password?: string
}

export interface ProjectOption {
  projectId: string
  name: string
  canonical: string
  iconUrl: string | null
}

export interface Overview {
  cost: number
  cacheSavings: number
  tokens: TokenTotals
  steps: number
  prompts: number
  sessions: number
  activeDays: number
  modelsUsed: number
  toolCalls: number
}

export interface DailyPoint {
  /** yyyy-mm-dd, local date. */
  date: string
  cost: number
  tokens: TokenTotals
  steps: number
  sessions: number
}

export interface GroupStat {
  key: string
  provider: string | null
  variant: string | null
  cost: number
  tokens: TokenTotals
  steps: number
  sessions: number
  firstUsed: number
  lastUsed: number
  p50OutputTps: number | null
  p50TtftMs: number | null
  variants: GroupStat[]
}

export interface GroupDailyPoint {
  date: string
  key: string
  cost: number
}

export interface ProjectStat {
  projectId: string
  name: string
  canonical: string
  iconUrl: string | null
  cost: number
  tokens: TokenTotals
  steps: number
  sessions: number
}

export interface HourlyCell {
  weekday: number
  hour: number
  count: number
}

export interface ToolStat {
  tool: string
  calls: number
  succeeded: number
  failed: number
  unfinished: number
  p50DurationMs: number | null
  p95DurationMs: number | null
  totalDurationMs: number
}

export interface RedundancyStat {
  tool: string
  calls: number
  repeatedCalls: number
  sessions: number
}

export interface SkillStat {
  skill: string
  loads: number
  byAgent: number
  byUser: number
  sessions: number
  projects: number
  firstUsed: number
  lastUsed: number
}

export interface ErrorStat {
  name: string
  count: number
}

export interface ReliabilityReport {
  errors: ErrorStat[]
  compactionsAuto: number
  compactionsManual: number
  compactionsFailed: number
  retries: number
  outcomes: { succeeded: number; failed: number; interrupted: number }
}

export interface ErrorDetail {
  scope: string
  name: string
  message: string
  count: number
}

export interface ContextHealth {
  steps: number
  p50: number
  p95: number
  max: number
  nearLimit: number
  nearLimitFraction: number
}

export interface SessionCostStats {
  sessions: number
  p50: number
  p95: number
  max: number
}

export interface FileStat {
  path: string
  reads: number
  edits: number
  writes: number
  touches: number
}

/** Net lines changed, from the first snapshot of a range to its last. */
export interface Churn {
  files: number
  additions: number
  deletions: number
}

/** Churn summed over root sessions in range. */
export interface ChurnTotals extends Churn {
  sessions: number
}

export interface ProjectAttention {
  projectId: string
  name: string
  permissions: number
  questions: number
  p50WaitMs: number | null
}

/** Recorded live while Chronotile runs; never backfilled. */
export interface AttentionStats {
  permissions: number
  questions: number
  rejected: number
  always: number
  cancelled: number
  p50WaitMs: number | null
  p90WaitMs: number | null
  projects: ProjectAttention[]
}

export interface JobView {
  kind: "shell" | "subagent" | (string & {})
  title: string
  agent: string | null
  started: number
}

export type SessionOutcome = "succeeded" | "failed" | "interrupted"

export interface SessionRow {
  serviceKey: string
  serviceName: string
  id: string
  parentId: string | null
  title: string
  projectId: string
  projectName: string
  directory: string
  agent: string | null
  model: string | null
  cost: number
  tokens: number
  outcome: SessionOutcome | null
  timeCreated: number
  timeUpdated: number
  childCount: number
  /** Null until synced, or when the session changed no files. */
  churn: Churn | null
}

/** A running session in the tray, with what it waits on and its jobs. */
export interface RunningRow extends SessionRow {
  /** Waiting on the user; a permission wins over a question. */
  waiting: "permission" | "question" | null
  /** Retrying a failed provider call: the attempt number. */
  retry: number | null
  jobs: { shells: number; subagents: number; other: number }
}

export interface ListSessionsArgs {
  services: string[]
  from?: number
  project?: string
  search?: string
  parentId?: string
  /** Opaque; pass back the `cursor` of the previous page. */
  cursor?: string
  limit: number
}

export interface SessionPage {
  rows: SessionRow[]
  cursor: string | null
}

export type PartKind =
  "text" | "reasoning" | "tool" | "shell" | "skill" | "compaction" | "notice"

export interface PartView {
  kind: PartKind
  text: string | null
  truncated: boolean
  tool: string | null
  status: string | null
  durationMs: number | null
}

export interface MessageView {
  id: string
  kind: string
  agent: string | null
  model: string | null
  cost: number | null
  tokens: number | null
  error: string | null
  timeCreated: number
  parts: PartView[]
}

export interface SessionMessagesArgs {
  serviceKey: string
  sessionId: string
  cursor?: string
  limit: number
}

export interface MessagePage {
  messages: MessageView[]
  cursor: string | null
}

/** What the tray popover shows; see `get_tray_snapshot`. */
export interface TraySnapshot {
  today: {
    /** Cost since local midnight. */
    cost: number
    tokens: number
    /** Cost from midnight yesterday up to this time yesterday. */
    costSameTimeYesterday: number
    /** 24 entries: cost per local hour of today; future hours are 0. */
    hourly: number[]
  }
  now: {
    /** Waiting sessions first, then newest activity; at most 5. */
    running: RunningRow[]
    /** Every running session across the selected online services. */
    runningCount: number
    /** Running sessions waiting on the user. */
    waitingCount: number
    /** 15 entries, oldest first; the last is the current minute. */
    generatedPerMinute: number[]
  }
  /** Today, "provider/model", cost desc: the top 4 plus "other" if more. */
  models: { key: string; cost: number }[]
  services: { key: string; name: string; status: ServiceStatus }[]
}

export const api = {
  listServices: () => invoke<Service[]>("list_services"),
  addService: (args: AddServiceArgs) =>
    invoke<Service>("add_service", { ...args }),
  removeService: (key: string) => invoke<void>("remove_service", { key }),
  refresh: () => invoke<void>("refresh"),
  rebuildService: (key: string) => invoke<void>("rebuild_service", { key }),

  listProjects: (services: string[]) =>
    invoke<ProjectOption[]>("list_projects", { services }),
  overview: (args: RangeArgs) => invoke<Overview>("get_overview", { ...args }),
  dailySeries: (args: RangeArgs) =>
    invoke<DailyPoint[]>("get_daily_series", { ...args }),
  modelStats: (args: RangeArgs) =>
    invoke<GroupStat[]>("get_model_stats", { ...args }),
  agentStats: (args: RangeArgs) =>
    invoke<GroupStat[]>("get_agent_stats", { ...args }),
  groupDaily: (args: RangeArgs & { groupBy: "model" | "agent" }) =>
    invoke<GroupDailyPoint[]>("get_group_daily", { ...args }),
  projectStats: (args: RangeArgs) =>
    invoke<ProjectStat[]>("get_project_stats", { ...args }),
  hourlyActivity: (args: RangeArgs) =>
    invoke<HourlyCell[]>("get_hourly_activity", { ...args }),
  toolStats: (args: RangeArgs) =>
    invoke<ToolStat[]>("get_tool_stats", { ...args }),
  redundancy: (args: RangeArgs) =>
    invoke<RedundancyStat[]>("get_redundancy", { ...args }),
  skillStats: (args: RangeArgs) =>
    invoke<SkillStat[]>("get_skill_stats", { ...args }),
  reliability: (args: RangeArgs) =>
    invoke<ReliabilityReport>("get_reliability", { ...args }),
  errorDetails: (args: RangeArgs) =>
    invoke<ErrorDetail[]>("get_error_details", { ...args }),
  contextHealth: (args: RangeArgs) =>
    invoke<ContextHealth>("get_context_health", { ...args }),
  sessionCosts: (args: RangeArgs) =>
    invoke<SessionCostStats>("get_session_costs", { ...args }),
  fileStats: (args: RangeArgs) =>
    invoke<FileStat[]>("get_file_stats", { ...args }),
  churnTotals: (args: RangeArgs) =>
    invoke<ChurnTotals>("get_churn_totals", { ...args }),
  attentionStats: (args: RangeArgs) =>
    invoke<AttentionStats>("get_attention_stats", { ...args }),

  listSessions: (args: ListSessionsArgs) =>
    invoke<SessionPage>("list_sessions", { ...args }),
  sessionMessages: (args: SessionMessagesArgs) =>
    invoke<MessagePage>("get_session_messages", { ...args }),
  sessionJobs: (serviceKey: string, sessionId: string) =>
    invoke<JobView[]>("get_session_jobs", { serviceKey, sessionId }),

  traySnapshot: (services: string[]) =>
    invoke<TraySnapshot>("get_tray_snapshot", { services }),
  showMainWindow: () => invoke<void>("show_main_window"),
}
