export interface BridgeInput { path: string; method: string; contentType?: string; body?: string }
export interface PluginHost { version: number; request(input: BridgeInput): Promise<{status: number; contentType: string; body: ArrayBuffer}> }
declare global { interface Window { codexProxyPlugin?: PluginHost } }

export async function api<T>(path: string, data?: object): Promise<T> {
  const host = window.codexProxyPlugin
  if (!host || host.version !== 2) throw new Error('请从 Codex Proxy 的插件菜单打开此页')
  const reply = await host.request({ path: `api/${path}`, method: data === undefined ? 'GET' : 'POST', ...(data === undefined ? {} : { contentType: 'application/json', body: JSON.stringify(data) }) })
  if (!reply.contentType.toLowerCase().startsWith('application/json')) throw new Error('插件响应类型错误，请检查安装包资源')
  const body = JSON.parse(new TextDecoder().decode(reply.body))
  if (reply.status < 200 || reply.status >= 300) throw new Error(body.message || body.error?.message || `请求失败（${reply.status}）`)
  return body as T
}

export type Method = 'meow' | 'modeltrace' | 'dubias'
export interface MethodCatalog { method: Method; label: string; engine_version: string; id: string; version: string; hash: string; models: {id: string; label?: string}[]; tiers: {id: string; count: number}[]; family_count?: number }
export interface Catalog { methods: MethodCatalog[] }
export interface UpstreamSource { method: Method; label: string; url: string; bundled_commit: string }
export interface UpstreamCheck { method: Method; status: 'identical' | 'ahead' | 'behind' | 'diverged'; checked_at: number; latest_commit: string; ahead_by: number; behind_by: number; compare_url: string }
export interface Bootstrap { catalog: Catalog; sources: UpstreamSource[]; accounts: {id: string; name: string; email?: string | null; plan: string | null}[]; keys: {id: string; name: string; enabled: boolean}[] }
interface ReportBase { valid_samples: number; planned_samples: number; reasons: string[] }
export interface MeowReport extends ReportBase { method?: 'meow'; verdict: 'match' | 'mismatch' | 'insufficient'; model: string | null; matches: Record<string, number>; thresholds: Record<string, number>; quality_status: string }
export interface ModelTraceReport extends ReportBase { method: 'modeltrace'; verdict: 'attributed' | 'insufficient'; analysis: null | { prediction_name: string; family_prediction_name: string; decision?: 'accept' | 'reject'; accepted_model?: string | null; accepted_model_name?: string; reject_reason?: string | null; reject_reason_zh?: string | null; probability?: number; rival_dominance_ratio?: number; unknown_dominance_ratio?: number; decision_checks?: {tau_abs: boolean; dom_rival: boolean; dom_u: boolean}; thresholds?: {tau_abs: number; dom_rival: number; dom_u: number}; unknown_probability?: number; known_total_probability?: number; in_library_probability?: number; results: {model: string; display_name: string; probability: number; in_library_probability?: number}[]; family_probabilities: {family: string; display_name: string; probability: number}[] } }
export interface DubiasReport extends ReportBase { method: 'dubias'; verdict: 'attributed' | 'insufficient'; family_probabilities: {family: string; display_name: string; probability: number}[]; analysis: null | { decision: 'scored' | 'partial' | 'unscorable' | 'not_model'; prediction: string; prediction_name: string; family_prediction: string; family_prediction_name: string; ranking_score: number | null; probability: number | null; probability_status: 'unavailable' | 'reference_calibrated'; probability_scope: string | null; used_outputs: number; results: {model: string; display_name: string; family: string; family_name: string; score: number; probability: number | null}[]; evidence: {insufficient: boolean; label: string; reason: string; method: string} } }
export type Report = MeowReport | ModelTraceReport | DubiasReport
export interface Attempt { job_id: string; status: string; error?: string | null; error_code?: string; http_status?: number | null; send_state?: 'not_sent' | 'sent' | 'ambiguous'; category?: string; answer?: string; answer_truncated?: boolean; request_id?: string | null; response_id?: string | null; usage?: {input_tokens?: number | null; output_tokens?: number | null} }
export type Status = 'ready' | 'running' | 'paused' | 'completed' | 'stopped'
export interface ExecutionState { background?: boolean; queued_at?: number | null; task_error?: string | null; data_error?: string | null }
export interface Run extends ExecutionState { id: string; created_at: number; updated_at: number; account_id: string; account_name: string; key_name: string; plan: {method?: Method; engine_version: string; id: string; hash: string; version: string; tier: string; claimed_model: string; request_model: string; jobs: {job_id: string}[]; retry_budget: number}; status: Status; attempts: Attempt[]; inflight: string | null; report: Report }
export interface History extends ExecutionState { id: string; method?: Method; created_at: number; account_name: string; account_id: string; key_name: string; request_model: string; claimed_model: string; tier: string; baseline_hash: string; status: Status; attempts: number; planned: number; report: Report }

export type TargetType = 'group' | 'account'
export type ScheduleMode = 'interval' | 'window_interval'
export type CheckDecision = 'pass' | 'degraded' | 'error'
export type ActionTaken = 'none' | 'disabled' | 'disable_failed'

export interface ScheduleConfig {
  mode: ScheduleMode
  interval_min_hours: number
  interval_max_hours: number
  window_start_minute?: number | null
  window_end_minute?: number | null
  timezone_offset_minutes: number
  jitter_minutes: number
}

export interface StorageStats {
  runs_bytes: number
  runs_records: number
  runs_limit_bytes: number
  schedules_bytes: number
  schedules_records: number
  schedules_limit_bytes: number
  logs_bytes: number
  logs_records: number
  logs_limit_bytes: number
  total_bytes: number
  total_records: number
  total_limit_bytes: number
  retention_days: number
}

export interface GroupOption {
  id: string
  name: string
  color: string
  enabled: boolean
  account_count: number
  enabled_account_count: number
}

export interface ScheduleAccountOption {
  id: string
  name: string
  email?: string | null
  display_name: string
  plan: string | null
  enabled: boolean
  group_ids: string[]
}

export interface PolicyAccountState {
  account_id: string
  account_name: string
  currently_enabled: boolean
  next_run_at_ms: number
  last_run_at_ms?: number | null
  last_decision?: CheckDecision | null
  last_action_taken?: ActionTaken | null
  last_log_id?: string | null
  last_verdict?: string | null
  last_top_model?: string | null
  last_top_probability?: number | null
  last_reason?: string | null
  auto_disabled: boolean
  auto_disabled_at_ms?: number | null
}

export interface PolicyCapacityAssessment {
  enabled_accounts: number
  estimated_check_secs: number
  effective_slot_secs: number
  cycle_budget_secs: number
  single_concurrency_max_accounts: number
  current_concurrency_max_accounts: number
  configured_concurrency: number
  required_concurrency: number
  recommended_concurrency: number
  exceeds_single_concurrency: boolean
  insufficient_concurrency: boolean
  exceeds_max_concurrency: boolean
  warning?: string | null
}

export interface GlobalCapacityAssessment {
  configured_concurrency: number
  max_concurrency_limit: number
  active_count: number
  total_enabled_accounts: number
  required_concurrency: number
  recommended_concurrency: number
  insufficient_concurrency: boolean
  exceeds_max_concurrency: boolean
  overloaded_policy_count: number
  warning?: string | null
}

export interface SchedulePolicy {
  id: string
  name: string
  enabled: boolean
  target_type: TargetType
  target_id: string
  target_name: string
  target_missing: boolean
  method: Method
  key_id: string
  key_name: string
  request_model: string
  claimed_model: string
  expected_model: string
  tier: string
  schedule: ScheduleConfig
  cloned_from_policy_id?: string | null
  cloned_from_policy_name?: string | null
  clone_count?: number
  created_at: number
  updated_at: number
  member_count: number
  enabled_member_count: number
  disabled_member_count: number
  problem_count: number
  next_run_at_ms?: number | null
  capacity?: PolicyCapacityAssessment
  accounts: PolicyAccountState[]
}

export interface LiveRankingCandidate {
  model: string
  display_name: string
  probability?: number | null
  score?: number | null
}

export interface LiveRankingSummary {
  mode: 'pending' | 'probability' | 'score' | 'not_model'
  candidates: LiveRankingCandidate[]
  note?: string | null
}

export interface ActiveCheckSummary {
  slot?: number
  policy_id: string
  policy_name: string
  account_id: string
  account_name: string
  method: Method
  request_model: string
  expected_model: string
  started_at: number
  attempts: number
  valid_samples: number
  failed_attempts?: number
  inflight?: string | null
  planned: number
  live_ranking?: LiveRankingSummary | null
}

export interface ProblemAccount {
  policy_id: string
  policy_name: string
  target_type: TargetType
  group_id?: string | null
  group_name?: string | null
  account_id: string
  account_name: string
  currently_enabled: boolean
  auto_disabled: boolean
  auto_disabled_at_ms?: number | null
  last_run_at_ms?: number | null
  last_decision?: CheckDecision | null
  last_action_taken?: ActionTaken | null
  last_verdict?: string | null
  last_top_model?: string | null
  last_top_probability?: number | null
  last_reason?: string | null
  last_log_id?: string | null
  method: Method
  request_model: string
  expected_model: string
}

export interface ScheduleOverview {
  settings: { retention_days: number; max_concurrency?: number; max_concurrency_limit?: number }
  storage: StorageStats
  groups: GroupOption[]
  accounts: ScheduleAccountOption[]
  keys: { id: string; name: string; enabled: boolean }[]
  policies: SchedulePolicy[]
  active_check: ActiveCheckSummary | null
  active_checks?: ActiveCheckSummary[]
  capacity_summary?: GlobalCapacityAssessment | null
  problem_accounts: ProblemAccount[]
}

export interface CheckLogIndexEntry {
  id: string
  policy_id: string
  policy_name: string
  target_type: TargetType
  group_id?: string | null
  group_name?: string | null
  account_id: string
  account_name: string
  method: Method
  request_model: string
  expected_model: string
  tier: string
  started_at: number
  finished_at: number
  decision: CheckDecision
  decision_reason: string
  action_taken: ActionTaken
  disable_error?: string | null
  top_model?: string | null
  top_model_name?: string | null
  top_probability?: number | null
  verdict: string
  valid_samples: number
  planned_samples: number
  attempts_count: number
  failed_attempts: number
  byte_size: number
}

export interface CheckLogPage {
  items: CheckLogIndexEntry[]
  total: number
  page: number
  page_size: number
  total_pages: number
}

export interface CheckLogRecord {
  id: string
  policy_id: string
  policy_name: string
  target_type: TargetType
  group_id?: string | null
  group_name?: string | null
  account_id: string
  account_name: string
  key_id: string
  key_name: string
  method: Method
  request_model: string
  claimed_model: string
  expected_model: string
  tier: string
  baseline_version?: string | null
  baseline_hash?: string | null
  started_at: number
  finished_at: number
  decision: CheckDecision
  decision_reason: string
  action_taken: ActionTaken
  disable_error?: string | null
  top_model?: string | null
  top_model_name?: string | null
  top_probability?: number | null
  verdict: string
  valid_samples: number
  planned_samples: number
  attempts_count: number
  failed_attempts: number
  report: Report | null
  attempts: Attempt[]
}
