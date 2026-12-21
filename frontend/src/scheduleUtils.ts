import type { ActionTaken, CheckDecision, ScheduleConfig, ScheduleOverview, StorageStats } from './api'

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
    hasActiveCheck: Boolean(overview.active_check),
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
