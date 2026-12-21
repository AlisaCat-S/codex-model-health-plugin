import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import ts from 'typescript'
import { createTheme, createThemeVars, getThemeVarName } from '@codex-proxy/ui/theme'

const source = readFileSync(new URL('../src/scheduleUtils.ts', import.meta.url), 'utf8')
const { outputText } = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2024 },
})
const {
  formatBytes,
  formatMinuteOfDay,
  parseTimeToMinuteOfDay,
  formatTimezoneOffset,
  describeSchedule,
  decisionLabel,
  decisionTone,
  formatExactTime,
  problemAccountStatusLabel,
  problemAccountStatusTone,
  overviewLogSnapshot,
  loadedLogsSnapshot,
  shouldRefreshLogsAfterOverview,
  formatLiveCandidateMetric,
  activeCheckPollDelayMs,
  estimatePolicyCapacity,
} = await import(`data:text/javascript;base64,${Buffer.from(outputText).toString('base64')}`)

test('formatBytes formats bytes, kilobytes, and megabytes cleanly', () => {
  assert.equal(formatBytes(0), '0 B')
  assert.equal(formatBytes(-5), '0 B')
  assert.equal(formatBytes(512), '512 B')
  assert.equal(formatBytes(1536), '1.5 KB')
  assert.equal(formatBytes(2 * 1024 * 1024), '2.00 MB')
})

test('minute-of-day formatting and parsing reject invalid times', () => {
  assert.equal(formatMinuteOfDay(540), '09:00')
  assert.equal(formatMinuteOfDay(1385), '23:05')
  assert.equal(parseTimeToMinuteOfDay('09:00'), 540)
  assert.equal(parseTimeToMinuteOfDay('23:59'), 1439)
  assert.equal(parseTimeToMinuteOfDay('24:00'), null)
  assert.equal(parseTimeToMinuteOfDay('12:60'), null)
  assert.equal(parseTimeToMinuteOfDay('invalid'), null)
})

test('describeSchedule covers interval, range interval, and window interval with random seconds', () => {
  assert.equal(formatTimezoneOffset(480), 'UTC+8')
  assert.equal(formatTimezoneOffset(-300), 'UTC-5')
  assert.equal(formatTimezoneOffset(330), 'UTC+5:30')

  const fixed = describeSchedule({
    mode: 'interval',
    interval_min_hours: 4,
    interval_max_hours: 4,
    timezone_offset_minutes: 480,
    jitter_minutes: 15,
  })
  assert.match(fixed, /每隔 4 小时/)
  assert.match(fixed, /随机秒/)

  const windowRange = describeSchedule({
    mode: 'window_interval',
    interval_min_hours: 4,
    interval_max_hours: 6,
    window_start_minute: 540,
    window_end_minute: 1380,
    timezone_offset_minutes: 480,
    jitter_minutes: 15,
  })
  assert.match(windowRange, /09:00–23:00/)
  assert.match(windowRange, /每间隔 4～6 小时/)
  assert.match(windowRange, /随机秒/)
})

test('decisionLabel and decisionTone distinguish pass, degraded auto-disable, and error', () => {
  assert.equal(decisionLabel('pass', 'none'), '正常')
  assert.equal(decisionTone('pass', 'none'), 'success')
  assert.equal(decisionLabel('degraded', 'disabled'), '疑似降智 · 已自动禁用')
  assert.equal(decisionTone('degraded', 'disabled'), 'danger')
  assert.equal(decisionLabel('degraded', 'disable_failed'), '疑似降智 · 禁用失败')
  assert.equal(decisionTone('degraded', 'disable_failed'), 'warning')
  assert.equal(decisionLabel('error', 'none'), '执行异常')
  assert.equal(decisionTone('error', 'none'), 'warning')
  assert.equal(formatExactTime(null), '—')
  assert.match(formatExactTime(1767225645000), /\d{2}:\d{2}:\d{2}/)
})

test('problemAccountStatusLabel and tone distinguish auto-disabled, disable-failed, disabled-skipped, and manually recovered', () => {
  assert.equal(
    problemAccountStatusLabel({ currently_enabled: false, auto_disabled: true, last_action_taken: 'disabled' }),
    '已自动禁用 · 等待人工恢复',
  )
  assert.equal(
    problemAccountStatusTone({ currently_enabled: false, auto_disabled: true, last_action_taken: 'disabled' }),
    'danger',
  )

  assert.equal(
    problemAccountStatusLabel({ currently_enabled: true, auto_disabled: false, last_action_taken: 'disable_failed' }),
    '自动禁用失败（仍处于启用状态）',
  )
  assert.equal(
    problemAccountStatusTone({ currently_enabled: true, auto_disabled: false, last_action_taken: 'disable_failed' }),
    'danger',
  )

  assert.equal(
    problemAccountStatusLabel({ currently_enabled: false, auto_disabled: false, last_action_taken: 'disable_failed' }),
    '已禁用（跳过）',
  )
  assert.equal(
    problemAccountStatusTone({ currently_enabled: false, auto_disabled: false, last_action_taken: 'disable_failed' }),
    'warning',
  )

  assert.equal(
    problemAccountStatusLabel({ currently_enabled: true, auto_disabled: false, last_action_taken: 'none' }),
    '已人工恢复启用',
  )
  assert.equal(
    problemAccountStatusTone({ currently_enabled: true, auto_disabled: false, last_action_taken: 'none' }),
    'success',
  )
})

test('shouldRefreshLogsAfterOverview triggers on active check completion or storage log changes', () => {
  const base = overviewLogSnapshot({
    active_check: null,
    storage: { logs_records: 5, logs_bytes: 4096 },
  })
  assert.equal(shouldRefreshLogsAfterOverview(null, base), true)
  assert.equal(shouldRefreshLogsAfterOverview(base, null), false)
  assert.equal(shouldRefreshLogsAfterOverview(base, { ...base }), false)

  // Fast check completed within poll interval (active_check stayed null, logs_records increased).
  assert.equal(
    shouldRefreshLogsAfterOverview(base, { hasActiveCheck: false, logsRecords: 6, logsBytes: 4096 }),
    true,
  )
  // Storage bytes changed while record count remained identical (e.g., prune + append).
  assert.equal(
    shouldRefreshLogsAfterOverview(base, { hasActiveCheck: false, logsRecords: 5, logsBytes: 4321 }),
    true,
  )
  // Active check transitioned from running to finished.
  assert.equal(
    shouldRefreshLogsAfterOverview(
      { hasActiveCheck: true, logsRecords: 5, logsBytes: 4096 },
      { hasActiveCheck: false, logsRecords: 5, logsBytes: 4096 },
    ),
    true,
  )
  // Active check just started without log changes -> no need to reload logs yet.
  assert.equal(
    shouldRefreshLogsAfterOverview(
      { hasActiveCheck: false, logsRecords: 5, logsBytes: 4096 },
      { hasActiveCheck: true, logsRecords: 5, logsBytes: 4096 },
      loadedLogsSnapshot({ logs_records: 5, logs_bytes: 4096 }),
    ),
    false,
  )
  // Transient loadLogs failure (or overview-only update) left loadedLogs behind overview -> MUST retry refresh!
  assert.equal(
    shouldRefreshLogsAfterOverview(
      { hasActiveCheck: false, logsRecords: 6, logsBytes: 4500 },
      { hasActiveCheck: false, logsRecords: 6, logsBytes: 4500 },
      loadedLogsSnapshot({ logs_records: 5, logs_bytes: 4096 }),
    ),
    true,
  )
  // When loadedLogs is null (initial loadLogs failed), next overview MUST trigger loadLogs even if overview didn't change.
  assert.equal(
    shouldRefreshLogsAfterOverview(base, { ...base }, null),
    true,
  )
  // When loadedLogs matches overview and active_check did not finish, no refresh needed.
  assert.equal(
    shouldRefreshLogsAfterOverview(
      base,
      { ...base },
      loadedLogsSnapshot({ logs_records: 5, logs_bytes: 4096 }),
    ),
    false,
  )
})

test('SchedulePanel uses valid UI theme tokens without legacy cp namespace', () => {
  const variables = createThemeVars(createTheme().tokens)
  variables[getThemeVarName('font-family-code')] = 'monospace'
  const panelSource = readFileSync(new URL('../src/SchedulePanel.vue', import.meta.url), 'utf8')
  assert.doesNotMatch(panelSource, /(?:--|text-)cp-/u)
  for (const [, name] of panelSource.matchAll(/var\((--z-[\w-]+)/gu)) {
    assert.ok(name in variables, `SchedulePanel.vue: unknown theme variable ${name}`)
  }
})

test('formatLiveCandidateMetric and activeCheckPollDelayMs handle probability, score, and active polling', () => {
  assert.equal(
    formatLiveCandidateMetric({ model: 'gpt-6-astra', display_name: 'gpt-6-astra', probability: 0.834, score: null }, 'probability'),
    '83.4%',
  )
  assert.equal(
    formatLiveCandidateMetric({ model: 'gpt-6-astra', display_name: 'gpt-6-astra/6.1-sol', probability: null, score: 3.824 }, 'score'),
    '排名分 3.82',
  )
  assert.equal(
    formatLiveCandidateMetric({ model: 'gpt-6-astra', display_name: 'gpt-6-astra', probability: null, score: null }, 'pending'),
    '—',
  )
  assert.equal(activeCheckPollDelayMs(null), 5000)
  assert.equal(activeCheckPollDelayMs({ active_check: null }), 5000)
  assert.equal(activeCheckPollDelayMs({ active_check: { policy_id: 'p1' } }), 2000)
  assert.equal(activeCheckPollDelayMs({ active_check: null, active_checks: [{ policy_id: 'p1' }] }), 2000)
})

test('estimatePolicyCapacity warns when single concurrency overflows and recommends higher concurrency', () => {
  const schedule = {
    mode: 'interval',
    interval_min_hours: 1,
    interval_max_hours: 2,
    timezone_offset_minutes: 480,
    jitter_minutes: 15,
  }
  const fits = estimatePolicyCapacity(20, 'dubias', 'fixed', schedule, 1)
  assert.equal(fits.insufficient_concurrency, false)
  assert.equal(fits.warning, null)

  const warn = estimatePolicyCapacity(40, 'dubias', 'fixed', schedule, 1)
  assert.equal(warn.exceeds_single_concurrency, true)
  assert.equal(warn.insufficient_concurrency, true)
  assert.equal(warn.recommended_concurrency, 2)
  assert.match(warn.warning, /单并发/)

  const satisfied = estimatePolicyCapacity(40, 'dubias', 'fixed', schedule, 2)
  assert.equal(satisfied.insufficient_concurrency, false)
  assert.equal(satisfied.warning, null)

  const huge = estimatePolicyCapacity(500, 'dubias', 'fixed', schedule, 12)
  assert.equal(huge.exceeds_max_concurrency, true)
  assert.equal(huge.insufficient_concurrency, true)
  assert.equal(huge.recommended_concurrency, 12)
  assert.match(huge.warning, /最高/)
})
