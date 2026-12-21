import type {
  ActionTaken, CheckDecision, LiveRankingCandidate, LiveRankingSummary,
  Method, PolicyCapacityAssessment, ScheduleConfig, ScheduleOverview, StorageStats,
} from './api'

export const DEFAULT_MAX_CONCURRENCY = 1
export const MAX_MAX_CONCURRENCY = 12

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  if (bytes < 1024) return `${Math.round(bytes)} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`
}

export function formatMinuteOfDay(minute: number | null | undefined): string {
  const clamped = Math.max(0, Math.min(1439, Math.floor(minute ?? 0)))
  const h = Math.floor(clamped / 60)
  const m = clamped % 60
  return `${String(h).padStart(2, '0')}:${String(m).padStart(2, '0')}`
}

export function parseTimeToMinuteOfDay(value: string): number | null {
  const match = /^(\d{1,2}):(\d{2})$/.exec(value.trim())
  if (!match) return null
  const h = Number(match[1])
  const m = Number(match[2])
  if (!Number.isInteger(h) || !Number.isInteger(m) || h < 0 || h > 23 || m < 0 || m > 59) return null
  return h * 60 + m
}

export function formatTimezoneOffset(offsetMinutes: number): string {
  const sign = offsetMinutes >= 0 ? '+' : '-'
  const abs = Math.abs(offsetMinutes)
  const h = Math.floor(abs / 60)
  const m = abs % 60
  return m === 0 ? `UTC${sign}${h}` : `UTC${sign}${h}:${String(m).padStart(2, '0')}`
}

export function describeSchedule(schedule: ScheduleConfig): string {
  const interval = schedule.interval_min_hours === schedule.interval_max_hours
    ? `每隔 ${schedule.interval_min_hours} 小时`
    : `每间隔 ${schedule.interval_min_hours}～${schedule.interval_max_hours} 小时`
  const jitter = schedule.interval_min_hours === schedule.interval_max_hours
    ? `随机抖动 ±${schedule.jitter_minutes} 分钟（随机秒）`
    : `区间内随机时刻（随机秒）`
  if (schedule.mode === 'window_interval') {
    const start = formatMinuteOfDay(schedule.window_start_minute)
    const end = formatMinuteOfDay(schedule.window_end_minute)
    const tz = formatTimezoneOffset(schedule.timezone_offset_minutes)
    return `${start}–${end}（${tz}）· ${interval} · ${jitter}`
  }
  return `全天 · ${interval} · ${jitter}`
}

export function decisionLabel(decision?: CheckDecision | null, actionTaken?: ActionTaken | null): string {
  if (!decision) return '待首次检测'
  if (decision === 'pass') return '正常'
  if (decision === 'degraded') {
    if (actionTaken === 'disabled') return '疑似降智 · 已自动禁用'
    if (actionTaken === 'disable_failed') return '疑似降智 · 禁用失败'
    return '疑似降智'
  }
  return '执行异常'
}

export function decisionTone(decision?: CheckDecision | null, actionTaken?: ActionTaken | null): 'success' | 'danger' | 'warning' | 'primary' {
  if (!decision) return 'primary'
  if (decision === 'pass') return 'success'
  if (decision === 'degraded') return actionTaken === 'disable_failed' ? 'warning' : 'danger'
  return 'warning'
}

export function formatExactTime(ts?: number | null): string {
  if (!ts) return '—'
  return new Date(ts).toLocaleString('zh-CN', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hour12: false,
  })
}

export interface ProblemAccountStatusInput {
  currently_enabled: boolean
  auto_disabled: boolean
  last_action_taken?: ActionTaken | null
}

export function problemAccountStatusLabel(item: ProblemAccountStatusInput): string {
  if (!item.currently_enabled) {
    return item.auto_disabled ? '已自动禁用 · 等待人工恢复' : '已禁用（跳过）'
  }
  if (item.last_action_taken === 'disable_failed') {
    return '自动禁用失败（仍处于启用状态）'
  }
  return '已人工恢复启用'
}

export function problemAccountStatusTone(item: ProblemAccountStatusInput): 'success' | 'danger' | 'warning' {
  if (!item.currently_enabled) {
    return item.auto_disabled ? 'danger' : 'warning'
  }
  if (item.last_action_taken === 'disable_failed') {
    return 'danger'
  }
  return 'success'
}

export interface OverviewLogSyncSnapshot {
  hasActiveCheck: boolean
  logsRecords: number | null
  logsBytes: number | null
}

export interface LoadedLogsSnapshot {
  logsRecords: number
  logsBytes: number
}

export function overviewLogSnapshot(overview: ScheduleOverview | null | undefined): OverviewLogSyncSnapshot | null {
  if (!overview) return null
  return {
    hasActiveCheck: (overview.active_checks?.length ?? 0) > 0 || Boolean(overview.active_check),
    logsRecords: overview.storage?.logs_records ?? null,
    logsBytes: overview.storage?.logs_bytes ?? null,
  }
}

export function loadedLogsSnapshot(storage: StorageStats | null | undefined): LoadedLogsSnapshot | null {
  if (!storage) return null
  return {
    logsRecords: storage.logs_records,
    logsBytes: storage.logs_bytes,
  }
}

export function shouldRefreshLogsAfterOverview(
  prev: OverviewLogSyncSnapshot | null,
  next: OverviewLogSyncSnapshot | null,
  loadedLogs?: LoadedLogsSnapshot | null,
): boolean {
  if (!next) return false
  if (!prev) return true
  if (prev.hasActiveCheck && !next.hasActiveCheck) return true
  if (loadedLogs !== undefined) {
    if (!loadedLogs) return true
    if (loadedLogs.logsRecords !== next.logsRecords) return true
    if (loadedLogs.logsBytes !== next.logsBytes) return true
  }
  if (prev.logsRecords !== next.logsRecords) return true
  if (prev.logsBytes !== next.logsBytes) return true
  return false
}

export function formatLiveCandidateMetric(
  candidate: LiveRankingCandidate,
  mode: LiveRankingSummary['mode'],
): string {
  if (mode === 'probability' && typeof candidate.probability === 'number' && Number.isFinite(candidate.probability)) {
    return `${(candidate.probability * 100).toFixed(1)}%`
  }
  if (mode === 'score' && typeof candidate.score === 'number' && Number.isFinite(candidate.score)) {
    return `排名分 ${candidate.score.toFixed(2)}`
  }
  if (typeof candidate.probability === 'number' && Number.isFinite(candidate.probability)) {
    return `${(candidate.probability * 100).toFixed(1)}%`
  }
  if (typeof candidate.score === 'number' && Number.isFinite(candidate.score)) {
    return `排名分 ${candidate.score.toFixed(2)}`
  }
  return '—'
}

export function activeCheckPollDelayMs(overview: ScheduleOverview | null | undefined): number {
  return ((overview?.active_checks?.length ?? 0) > 0 || Boolean(overview?.active_check)) ? 2000 : 5000
}

export function estimatedCheckDurationSecs(method: Method, tier: string): number {
  if (method === 'dubias' || method === 'modeltrace') return 90
  if (tier === 'high') return 540
  if (tier === 'medium') return 360
  return 180
}

function windowDurationSecs(startMinute: number, endMinute: number): number {
  const startSec = Math.max(0, Math.min(1439, Math.floor(startMinute))) * 60
  const endSec = Math.max(0, Math.min(1439, Math.floor(endMinute))) * 60
  if (startSec < endSec) return endSec - startSec
  return (86_400 - startSec) + endSec
}

function formatBudgetHuman(secs: number): string {
  if (secs >= 3600 && secs % 3600 === 0) return `${secs / 3600} 小时`
  if (secs >= 3600) return `${(secs / 3600).toFixed(1)} 小时`
  return `${Math.ceil(secs / 60)} 分钟`
}

export function estimatePolicyCapacity(
  enabledAccounts: number,
  method: Method,
  tier: string,
  schedule: ScheduleConfig,
  configuredConcurrency: number,
): PolicyCapacityAssessment {
  const configured = Math.max(DEFAULT_MAX_CONCURRENCY, Math.min(MAX_MAX_CONCURRENCY, Math.floor(configuredConcurrency || 1)))
  const estimated_check_secs = estimatedCheckDurationSecs(method, tier)
  const effective_slot_secs = Math.ceil((estimated_check_secs * 5) / 4)
  const minIntervalSecs = Math.max(1, Math.floor(schedule.interval_min_hours || 1)) * 3600
  const cycle_budget_secs = schedule.mode === 'window_interval'
    && schedule.window_start_minute != null
    && schedule.window_end_minute != null
    && schedule.window_start_minute !== schedule.window_end_minute
    ? Math.max(60, Math.min(minIntervalSecs, Math.max(60, windowDurationSecs(schedule.window_start_minute, schedule.window_end_minute))))
    : minIntervalSecs
  const single_concurrency_max_accounts = Math.floor(cycle_budget_secs / effective_slot_secs)
  const current_concurrency_max_accounts = Math.floor((cycle_budget_secs * configured) / effective_slot_secs)
  const maxAtCap = Math.floor((cycle_budget_secs * MAX_MAX_CONCURRENCY) / effective_slot_secs)
  const required_concurrency = enabledAccounts <= 0
    ? 1
    : Math.max(1, Math.ceil((enabledAccounts * effective_slot_secs) / cycle_budget_secs))
  const recommended_concurrency = Math.min(MAX_MAX_CONCURRENCY, required_concurrency)
  const exceeds_single_concurrency = enabledAccounts > single_concurrency_max_accounts
  const insufficient_concurrency = enabledAccounts > current_concurrency_max_accounts
  const exceeds_max_concurrency = required_concurrency > MAX_MAX_CONCURRENCY

  let warning: string | null = null
  if (exceeds_max_concurrency) {
    warning = `当前策略有 ${enabledAccounts} 个启用账号（预估单号约 ${estimated_check_secs}s，周期预算 ${formatBudgetHuman(cycle_budget_secs)}），即使调至最高 ${MAX_MAX_CONCURRENCY} 并发（上限约 ${maxAtCap} 个/周期）仍无法按时覆盖全部账号。建议提高并发至 ${MAX_MAX_CONCURRENCY}，同时拉长最小检测间隔或扩大检测时段。`
  } else if (insufficient_concurrency) {
    if (configured === 1) {
      warning = `当前策略有 ${enabledAccounts} 个启用账号（预估单号约 ${estimated_check_secs}s，周期预算 ${formatBudgetHuman(cycle_budget_secs)}），单并发最多约可覆盖 ${single_concurrency_max_accounts} 个账号，无法满足当前策略组内全部账号的定时巡检。建议将并发数调至至少 ${recommended_concurrency}（多并发下各账号启动时刻仍会自动错开）。`
    } else {
      warning = `当前策略有 ${enabledAccounts} 个启用账号（预估单号约 ${estimated_check_secs}s，周期预算 ${formatBudgetHuman(cycle_budget_secs)}），当前 ${configured} 并发最多约可覆盖 ${current_concurrency_max_accounts} 个账号，仍无法满足全部账号的定时巡检。建议将并发数调至至少 ${recommended_concurrency}（各账号启动时刻仍会自动错开）。`
    }
  }

  return {
    enabled_accounts: enabledAccounts,
    estimated_check_secs,
    effective_slot_secs,
    cycle_budget_secs,
    single_concurrency_max_accounts,
    current_concurrency_max_accounts,
    configured_concurrency: configured,
    required_concurrency,
    recommended_concurrency,
    exceeds_single_concurrency,
    insufficient_concurrency,
    exceeds_max_concurrency,
    warning,
  }
}
