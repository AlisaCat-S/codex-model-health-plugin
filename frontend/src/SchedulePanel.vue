<script setup lang="ts">
import { computed, nextTick, onMounted, onScopeDispose, ref, watch } from 'vue'
import { ZButton, ZCard, ZInput, ZInputNumber, ZSelect, ZSegmented, ZSwitch, ZTable, ZTag, ZIconButton } from '@codex-proxy/ui'
import type { TableColumn } from '@codex-proxy/ui'
import {
  Play, RefreshCw, Plus, Copy, Trash2, Pencil, Clock, ShieldAlert, Database,
  FileSearch, RotateCcw, CheckCircle2, X,
} from '@lucide/vue'
import { api } from './api'
import type {
  Catalog, Method, ScheduleOverview, SchedulePolicy, PolicyAccountState,
  CheckLogIndexEntry, CheckLogPage, CheckLogRecord, TargetType, ScheduleMode,
} from './api'
import { methodText, modelTraceChecks, tierText, reasonText } from './presentation'
import {
  formatBytes, formatMinuteOfDay, parseTimeToMinuteOfDay, formatTimezoneOffset, describeSchedule,
  decisionLabel, decisionTone, formatExactTime, problemAccountStatusLabel, problemAccountStatusTone,
  overviewLogSnapshot, loadedLogsSnapshot, shouldRefreshLogsAfterOverview,
  formatLiveCandidateMetric, activeCheckPollDelayMs, estimatePolicyCapacity,
  DEFAULT_MAX_CONCURRENCY, MAX_MAX_CONCURRENCY,
} from './scheduleUtils'
import type { LoadedLogsSnapshot } from './scheduleUtils'
import AttemptTable from './AttemptTable.vue'

const props = defineProps<{ catalog?: Catalog | null }>()

const overview = ref<ScheduleOverview | null>(null)
const loading = ref(true)
const error = ref('')
const notice = ref('')
const busy = ref(false)
const savingPolicy = ref(false)
const modelsLoading = ref(false)
const models = ref<string[]>([])

// Policy editor state
const editingId = ref<string | null>(null)
const formName = ref('')
const formEnabled = ref(true)
const formTargetType = ref<TargetType>('group')
const formTargetId = ref('')
const formMethod = ref<Method>('dubias')
const formKeyId = ref('')
const formRequestModel = ref('')
const formExpectedModel = ref('')
const formTier = ref('fixed')
const formMode = ref<ScheduleMode>('window_interval')
const formMinHours = ref(4)
const formMaxHours = ref(6)
const formStartTime = ref('09:00')
const formEndTime = ref('23:00')
const formTimezoneOffset = ref(-new Date().getTimezoneOffset())
const formJitterMinutes = ref(15)

// Retention, concurrency & deletion confirm
const retentionInput = ref(60)
const concurrencyInput = ref(DEFAULT_MAX_CONCURRENCY)
const confirmDeletePolicy = ref<SchedulePolicy | null>(null)
const confirmEnableAccount = ref<{ account_id: string; account_name: string } | null>(null)

// Selected policy & logs state
const selectedPolicyId = ref<string>('')
const logView = ref<'all' | 'disabled' | 'error'>('all')
const logFilterPolicy = ref('')
const logIncludeClones = ref(true)
const logFilterGroup = ref('')
const logFilterAccount = ref('')
const logPageNum = ref(1)
const logPage = ref<CheckLogPage>({ items: [], total: 0, page: 1, page_size: 20, total_pages: 1 })
const logsLoading = ref(false)
const selectedLog = ref<CheckLogRecord | null>(null)
const logDetailLoading = ref(false)
const logDetailTab = ref<'fingerprint' | 'samples'>('fingerprint')

const editorSectionRef = ref<HTMLElement | null>(null)
const logsSectionRef = ref<HTMLElement | null>(null)
const logDetailSectionRef = ref<HTMLElement | null>(null)

let disposed = false
let modelSeq = 0
let overviewSeq = 0
let logSeq = 0
let lastLoadedLogs: LoadedLogsSnapshot | null = null
let hydratingForm = false
let suppressLogWatch = false
let pollTimer: ReturnType<typeof setTimeout> | undefined

const methodCatalog = computed(() => props.catalog?.methods.find(m => m.method === formMethod.value))
const methodOptions = computed(() => props.catalog?.methods.map(m => ({ value: m.method, label: m.label })) ?? [])
const tierOptions = computed(() =>
  methodCatalog.value?.tiers.map(t => ({
    value: t.id,
    label: `${({ low: '快速', medium: '标准', high: '完整' } as Record<string, string>)[t.id] || t.id} · ${t.count} 题`,
  })) ?? [],
)
const expectedModelOptions = computed(() =>
  methodCatalog.value?.models.map(m => ({ value: m.id, label: m.label || m.id })) ?? [],
)
const groupOptions = computed(() =>
  (overview.value?.groups ?? []).map(g => ({
    value: g.id,
    label: `${g.name}（启用 ${g.enabled_account_count} / 共 ${g.account_count}）${g.enabled ? '' : ' [分组已停用]'}`,
  })),
)
const accountOptions = computed(() =>
  (overview.value?.accounts ?? []).map(a => ({
    value: a.id,
    label: `${a.display_name || a.name || a.id}${a.enabled ? '' : '（已禁用）'}`,
  })),
)
const keyOptions = computed(() =>
  (overview.value?.keys ?? []).map(k => ({ value: k.id, label: k.name })),
)
const presetTimezones = [
  { value: 480, label: 'UTC+8（北京/上海）' },
  { value: 540, label: 'UTC+9（东京/首尔）' },
  { value: 0, label: 'UTC+0（协调世界时）' },
  { value: -300, label: 'UTC-5（美东标准）' },
  { value: -480, label: 'UTC-8（美西标准）' },
  { value: 60, label: 'UTC+1（中欧）' },
]
const timezoneOptions = computed(() => {
  const list = [...presetTimezones]
  for (const offset of [formTimezoneOffset.value, -new Date().getTimezoneOffset()]) {
    if (!list.some(item => item.value === offset)) {
      list.unshift({ value: offset, label: `${formatTimezoneOffset(offset)}（当前时区）` })
    }
  }
  return list
})

const selectedPolicy = computed(() =>
  overview.value?.policies.find(p => p.id === selectedPolicyId.value) ?? null,
)

const activePolicyCount = computed(() =>
  (overview.value?.policies ?? []).filter(p => p.enabled && !p.target_missing).length,
)

const storagePercent = computed(() => {
  const s = overview.value?.storage
  if (!s || s.total_limit_bytes <= 0) return 0
  return Math.min(100, (s.total_bytes / s.total_limit_bytes) * 100)
})

const canSubmitPolicy = computed(() => {
  if (!formName.value.trim() || !formTargetId.value || !formKeyId.value || !formRequestModel.value || !formExpectedModel.value) {
    return false
  }
  if (
    !Number.isInteger(formMinHours.value)
    || !Number.isInteger(formMaxHours.value)
    || !Number.isInteger(formJitterMinutes.value)
    || formMinHours.value < 1
    || formMinHours.value > 720
    || formMaxHours.value < formMinHours.value
    || formMaxHours.value > 720
    || formJitterMinutes.value < 1
    || formJitterMinutes.value > 120
  ) {
    return false
  }
  if (formMode.value === 'window_interval') {
    const start = parseTimeToMinuteOfDay(formStartTime.value)
    const end = parseTimeToMinuteOfDay(formEndTime.value)
    if (start === null || end === null || start === end) return false
  }
  return !savingPolicy.value && !loading.value && !modelsLoading.value
})

const selectedFilterPolicy = computed(() =>
  overview.value?.policies.find(p => p.id === logFilterPolicy.value) ?? null,
)

const selectedLogTraceAnalysis = computed(() => {
  const report = selectedLog.value?.report
  if (!report || report.method !== 'modeltrace') return null
  return report.analysis
})

const selectedLogTraceChecks = computed(() => {
  const report = selectedLog.value?.report
  if (!report || report.method !== 'modeltrace' || report.planned_samples <= 0 || report.valid_samples < report.planned_samples) return []
  return modelTraceChecks(report.analysis)
})

const logDetailCandidates = computed<[string, number][]>(() => {
  const report = selectedLog.value?.report
  if (!report) return []
  if (report.method === 'modeltrace') {
    const analysis = report.analysis
    if (!analysis) return []
    const entries: [string, number][] = analysis.results.map(r => [r.display_name, r.probability])
    if (typeof analysis.unknown_probability === 'number') {
      entries.push(['__unknown_model__', analysis.unknown_probability])
      return entries.sort((a, b) => b[1] - a[1]).slice(0, 5)
    }
    return entries.slice(0, 5)
  }
  if (report.method === 'dubias') {
    const analysis = report.analysis
    if (!analysis || analysis.decision !== 'scored') return []
    return analysis.results
      .filter((r): r is typeof r & { probability: number } => typeof r.probability === 'number')
      .slice(0, 5)
      .map(r => [r.display_name, r.probability])
  }
  return Object.entries(report.matches ?? {}).sort((a, b) => b[1] - a[1]).slice(0, 5)
})

const policyColumns: TableColumn<SchedulePolicy>[] = [
  { key: 'name', label: '策略与目标', kind: 'custom', minWidth: 210 },
  { key: 'model', label: '方法与模型', kind: 'custom', minWidth: 176 },
  { key: 'schedule', label: '调度规则与下次检测', kind: 'custom', minWidth: 210 },
  { key: 'status', label: '状态', kind: 'custom', width: 72, fixedWidth: true, align: 'center' },
  { key: 'actions', label: '操作', kind: 'custom', width: 196, fixedWidth: true, fixed: false, align: 'center' },
]

const memberColumns: TableColumn<PolicyAccountState>[] = [
  { key: 'account_name', label: '账号', kind: 'identity', minWidth: 150 },
  { key: 'host_state', label: '账号状态', kind: 'custom', minWidth: 132 },
  { key: 'last_result', label: '检测状态与结果', kind: 'custom', minWidth: 224 },
  { key: 'next_run_at_ms', label: '下次随机检测', kind: 'custom', minWidth: 156 },
  { key: 'actions', label: '操作', kind: 'custom', width: 196, fixedWidth: true, fixed: false, align: 'right' },
]

const logColumns: TableColumn<CheckLogIndexEntry>[] = [
  { key: 'finished_at', label: '检测时间', kind: 'datetime', minWidth: 164, formatter: v => formatExactTime(Number(v)) },
  { key: 'policy_name', label: '策略 / 分组', kind: 'custom', minWidth: 156 },
  { key: 'account_name', label: '账号', kind: 'identity', minWidth: 148 },
  { key: 'model', label: '方法 / 模型', kind: 'custom', minWidth: 140 },
  { key: 'top', label: '第一候选', kind: 'custom', minWidth: 140 },
  { key: 'result', label: '结论与动作', kind: 'custom', minWidth: 156 },
  { key: 'actions', label: '明细', kind: 'custom', width: 84, fixedWidth: true, fixed: false, align: 'center' },
]

const maxConcurrencyLimit = computed(() =>
  overview.value?.settings.max_concurrency_limit ?? MAX_MAX_CONCURRENCY,
)

const activeChecks = computed(() => {
  if (overview.value?.active_checks?.length) return overview.value.active_checks
  return overview.value?.active_check ? [overview.value.active_check] : []
})

const selectedTargetEnabledCount = computed(() => {
  if (!formTargetId.value) return 0
  if (formTargetType.value === 'group') {
    return overview.value?.groups.find(g => g.id === formTargetId.value)?.enabled_account_count ?? 0
  }
  const acct = overview.value?.accounts.find(a => a.id === formTargetId.value)
  return acct?.enabled ? 1 : 0
})

const formCapacity = computed(() => {
  if (selectedTargetEnabledCount.value <= 0) return null
  return estimatePolicyCapacity(
    selectedTargetEnabledCount.value,
    formMethod.value,
    formMethod.value === 'meow' ? formTier.value : 'fixed',
    {
      mode: formMode.value,
      interval_min_hours: formMinHours.value,
      interval_max_hours: formMaxHours.value,
      window_start_minute: parseTimeToMinuteOfDay(formStartTime.value),
      window_end_minute: parseTimeToMinuteOfDay(formEndTime.value),
      timezone_offset_minutes: formTimezoneOffset.value,
      jitter_minutes: formJitterMinutes.value,
    },
    overview.value?.settings.max_concurrency ?? DEFAULT_MAX_CONCURRENCY,
  )
})

function activeCheckForAccount(policyId: string, accountId: string) {
  return activeChecks.value.find(c => c.policy_id === policyId && c.account_id === accountId) ?? null
}

function errMsg(cause: unknown): string {
  return cause instanceof Error ? cause.message : String(cause)
}

watch(() => props.catalog, () => {
  if (!hydratingForm && !formExpectedModel.value && methodCatalog.value?.models.length) {
    formExpectedModel.value = methodCatalog.value.models[0]!.id
  }
}, { immediate: true })

watch(formMethod, () => {
  if (hydratingForm) return
  formTier.value = formMethod.value === 'meow' ? 'low' : 'fixed'
  const list = methodCatalog.value?.models ?? []
  if (!list.some(m => m.id === formExpectedModel.value)) {
    const matched = list.find(m => m.id === formRequestModel.value)
    formExpectedModel.value = matched ? matched.id : (list[0]?.id ?? '')
  }
})

watch(formRequestModel, value => {
  if (hydratingForm || !value) return
  const list = methodCatalog.value?.models ?? []
  const matched = list.find(m => m.id === value)
  if (matched) formExpectedModel.value = matched.id
})

watch(formTargetType, () => {
  if (!hydratingForm) formTargetId.value = ''
})

watch(formMinHours, val => {
  if (Number.isFinite(val) && formMaxHours.value < val) formMaxHours.value = val
})

async function loadModelsForKey(keyId: string, preserveModel = false) {
  const seq = ++modelSeq
  if (!preserveModel) formRequestModel.value = ''
  models.value = []
  if (!keyId) return
  modelsLoading.value = true
  try {
    const res = await api<{ models: string[] }>('models', { key_id: keyId })
    if (seq === modelSeq) {
      models.value = res.models
      if (preserveModel && !res.models.includes(formRequestModel.value)) {
        formRequestModel.value = ''
      }
    }
  } catch (cause) {
    if (seq === modelSeq) error.value = errMsg(cause)
  } finally {
    if (seq === modelSeq) modelsLoading.value = false
  }
}

watch(formKeyId, (value, old) => {
  if (hydratingForm) return
  if (value !== old) void loadModelsForKey(value, false)
})

async function loadOverview(silent = false): Promise<boolean> {
  const seq = ++overviewSeq
  if (!silent) loading.value = true
  try {
    const res = await api<ScheduleOverview>('schedules/overview')
    if (disposed || seq !== overviewSeq) return false
    const hadOverview = overview.value !== null
    overview.value = res
    if (!silent || !hadOverview) {
      retentionInput.value = res.settings.retention_days
      concurrencyInput.value = res.settings.max_concurrency ?? DEFAULT_MAX_CONCURRENCY
      if (!hadOverview) error.value = ''
    }
    if (selectedPolicyId.value && !res.policies.some(p => p.id === selectedPolicyId.value)) {
      selectedPolicyId.value = res.policies[0]?.id ?? ''
    } else if (!selectedPolicyId.value && res.policies.length > 0) {
      selectedPolicyId.value = res.policies[0]!.id
    }
    if (logFilterPolicy.value && !res.policies.some(p => p.id === logFilterPolicy.value)) {
      logFilterPolicy.value = ''
    }
    if (logFilterGroup.value && !res.groups.some(g => g.id === logFilterGroup.value)) {
      logFilterGroup.value = ''
    }
    if (logFilterAccount.value && !res.accounts.some(a => a.id === logFilterAccount.value)) {
      logFilterAccount.value = ''
    }
    if (!formExpectedModel.value && methodCatalog.value?.models.length) {
      formExpectedModel.value = methodCatalog.value.models[0]!.id
    }
    return true
  } catch (cause) {
    if (!silent && seq === overviewSeq) error.value = errMsg(cause)
    return false
  } finally {
    if (seq === overviewSeq) loading.value = false
  }
}

async function loadLogs(silent = false) {
  const seq = ++logSeq
  if (!silent) logsLoading.value = true
  try {
    const filter: Record<string, unknown> = {
      page: logPageNum.value,
      page_size: 20,
    }
    if (logFilterPolicy.value) {
      filter.policy_id = logFilterPolicy.value
      if (logIncludeClones.value) filter.include_clones = true
    }
    if (logFilterGroup.value) filter.group_id = logFilterGroup.value
    if (logFilterAccount.value) filter.account_id = logFilterAccount.value
    if (logView.value === 'disabled') filter.only_disabled = true
    if (logView.value === 'error') filter.decision = 'error'
    const res = await api<{ logs: CheckLogPage; storage: ScheduleOverview['storage'] }>('schedules/logs', filter)
    if (disposed || seq !== logSeq) return
    logPage.value = res.logs
    logPageNum.value = res.logs.page
    lastLoadedLogs = loadedLogsSnapshot(res.storage)
    if (overview.value) overview.value.storage = res.storage
  } catch (cause) {
    if (!silent && seq === logSeq) error.value = errMsg(cause)
  } finally {
    if (seq === logSeq) logsLoading.value = false
  }
}

async function loadAll() {
  error.value = ''
  await loadOverview(false)
  await loadLogs()
}

function resetEditor() {
  editingId.value = null
  formName.value = ''
  formEnabled.value = true
  formTargetType.value = 'group'
  formTargetId.value = ''
  formMethod.value = 'dubias'
  formKeyId.value = ''
  formRequestModel.value = ''
  formExpectedModel.value = methodCatalog.value?.models[0]?.id ?? ''
  formTier.value = 'fixed'
  formMode.value = 'window_interval'
  formMinHours.value = 4
  formMaxHours.value = 6
  formStartTime.value = '09:00'
  formEndTime.value = '23:00'
  formTimezoneOffset.value = -new Date().getTimezoneOffset()
  formJitterMinutes.value = 15
}

async function editPolicy(p: SchedulePolicy) {
  hydratingForm = true
  try {
    editingId.value = p.id
    formName.value = p.name
    formEnabled.value = p.enabled
    formTargetType.value = p.target_type
    formTargetId.value = p.target_id
    formMethod.value = p.method
    formTier.value = p.tier
    formExpectedModel.value = p.expected_model
    formMode.value = p.schedule.mode
    formMinHours.value = p.schedule.interval_min_hours
    formMaxHours.value = p.schedule.interval_max_hours
    formStartTime.value = formatMinuteOfDay(p.schedule.window_start_minute ?? 540)
    formEndTime.value = formatMinuteOfDay(p.schedule.window_end_minute ?? 1380)
    formTimezoneOffset.value = p.schedule.timezone_offset_minutes
    formJitterMinutes.value = p.schedule.jitter_minutes
    formKeyId.value = p.key_id
    formRequestModel.value = p.request_model
    await nextTick()
  } finally {
    hydratingForm = false
  }
  await loadModelsForKey(p.key_id, true)
  notice.value = `正在编辑策略「${p.name}」`
  editorSectionRef.value?.scrollIntoView({ behavior: 'smooth', block: 'start' })
}

async function submitPolicy() {
  if (!canSubmitPolicy.value) return
  savingPolicy.value = true
  error.value = ''
  notice.value = ''
  try {
    const startMin = parseTimeToMinuteOfDay(formStartTime.value)
    const endMin = parseTimeToMinuteOfDay(formEndTime.value)
    const payload: Record<string, unknown> = {
      name: formName.value.trim(),
      enabled: formEnabled.value,
      target_type: formTargetType.value,
      target_id: formTargetId.value,
      method: formMethod.value,
      key_id: formKeyId.value,
      request_model: formRequestModel.value,
      claimed_model: formMethod.value === 'meow' ? formExpectedModel.value : 'unified',
      expected_model: formExpectedModel.value,
      tier: formMethod.value === 'meow' ? formTier.value : 'fixed',
      schedule: {
        mode: formMode.value,
        interval_min_hours: formMinHours.value,
        interval_max_hours: formMaxHours.value,
        window_start_minute: formMode.value === 'window_interval' ? startMin : null,
        window_end_minute: formMode.value === 'window_interval' ? endMin : null,
        timezone_offset_minutes: formTimezoneOffset.value,
        jitter_minutes: formJitterMinutes.value,
      },
    }
    if (editingId.value) {
      payload.id = editingId.value
      await api('schedules/update', payload)
      notice.value = `策略「${formName.value.trim()}」已更新`
    } else {
      const created = await api<{ policy: SchedulePolicy }>('schedules/create', payload)
      selectedPolicyId.value = created.policy.id
      notice.value = `已创建定时检测策略「${created.policy.name}」，各账号已分配独立随机检测时间`
    }
    resetEditor()
    await loadAll()
  } catch (cause) {
    error.value = errMsg(cause)
  } finally {
    savingPolicy.value = false
  }
}

async function togglePolicy(p: SchedulePolicy, enabled: boolean) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    await api('schedules/toggle', { id: p.id, enabled })
    notice.value = enabled ? `已启用策略「${p.name}」` : `已暂停策略「${p.name}」`
    await syncOverviewAndLogs(true)
  } catch (cause) {
    error.value = errMsg(cause)
  } finally {
    busy.value = false
  }
}

async function duplicatePolicy(p: SchedulePolicy) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    const res = await api<{ policy: SchedulePolicy }>('schedules/duplicate', { id: p.id })
    selectedPolicyId.value = res.policy.id
    notice.value = `已复制策略为「${res.policy.name}」`
    await loadAll()
  } catch (cause) {
    error.value = errMsg(cause)
  } finally {
    busy.value = false
  }
}

async function triggerPolicy(policyId: string, accountId?: string) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    const res = await api<{ triggered: number; staggered?: boolean }>('schedules/trigger', {
      id: policyId,
      ...(accountId ? { account_id: accountId } : {}),
    })
    notice.value = (res.staggered || res.triggered > 1)
      ? `已触发 ${res.triggered} 个启用账号进入巡检队列：首个账号立即开始，其余账号已按随机间隔错开执行`
      : `已触发 ${res.triggered} 个启用账号立即进入后台巡检队列`
    await syncOverviewAndLogs()
  } catch (cause) {
    error.value = errMsg(cause)
  } finally {
    busy.value = false
  }
}

async function confirmDelete() {
  const target = confirmDeletePolicy.value
  if (!target || busy.value) return
  busy.value = true
  error.value = ''
  try {
    const res = await api<{ deleted_logs: number }>('schedules/delete', { id: target.id })
    if (editingId.value === target.id) resetEditor()
    if (selectedLog.value?.policy_id === target.id) selectedLog.value = null
    if (logFilterPolicy.value === target.id) logFilterPolicy.value = ''
    confirmDeletePolicy.value = null
    notice.value = `已删除策略「${target.name}」并自动清理 ${res.deleted_logs} 条关联检测日志`
    await loadAll()
  } catch (cause) {
    error.value = errMsg(cause)
  } finally {
    busy.value = false
  }
}

async function saveRetention() {
  if (busy.value) return
  if (!Number.isInteger(retentionInput.value) || retentionInput.value < 1 || retentionInput.value > 3650) {
    error.value = '日志保留天数必须是 1 到 3650 之间的整数'
    return
  }
  busy.value = true
  error.value = ''
  try {
    const res = await api<{ retention_days: number; pruned_logs: number; storage: ScheduleOverview['storage'] }>(
      'schedules/settings',
      { retention_days: retentionInput.value },
    )
    if (overview.value) {
      overview.value.settings.retention_days = res.retention_days
      overview.value.storage = res.storage
    }
    notice.value = `日志保留周期已设为 ${res.retention_days} 天${res.pruned_logs > 0 ? `，已清理 ${res.pruned_logs} 条过期日志` : ''}`
    await loadLogs()
  } catch (cause) {
    error.value = errMsg(cause)
  } finally {
    busy.value = false
  }
}

async function saveConcurrency(targetValue?: number) {
  if (busy.value) return
  const nextVal = targetValue ?? concurrencyInput.value
  const limit = maxConcurrencyLimit.value
  if (!Number.isInteger(nextVal) || nextVal < 1 || nextVal > limit) {
    error.value = `定时巡检并发数必须是 1 到 ${limit} 之间的整数`
    return
  }
  busy.value = true
  error.value = ''
  try {
    const res = await api<{ max_concurrency: number; max_concurrency_limit?: number; storage: ScheduleOverview['storage'] }>(
      'schedules/settings',
      { max_concurrency: nextVal },
    )
    concurrencyInput.value = res.max_concurrency
    if (overview.value) {
      overview.value.settings.max_concurrency = res.max_concurrency
      if (res.max_concurrency_limit) overview.value.settings.max_concurrency_limit = res.max_concurrency_limit
      overview.value.storage = res.storage
    }
    notice.value = `定时巡检并发数已设为 ${res.max_concurrency}；多并发下各账号启动时刻仍会自动错开，不会在同一时间刻同时开始`
    await loadOverview(true)
  } catch (cause) {
    error.value = errMsg(cause)
  } finally {
    busy.value = false
  }
}

async function confirmEnable() {
  const target = confirmEnableAccount.value
  if (!target || busy.value) return
  busy.value = true
  error.value = ''
  try {
    await api('schedules/accounts/enable', { account_id: target.account_id })
    confirmEnableAccount.value = null
    notice.value = `已手动恢复启用账号「${target.account_name}」，下次巡检将按随机时间重新纳入检测`
    await syncOverviewAndLogs(true)
  } catch (cause) {
    error.value = errMsg(cause)
  } finally {
    busy.value = false
  }
}

async function openLogDetail(id: string) {
  logDetailLoading.value = true
  error.value = ''
  try {
    const res = await api<{ log: CheckLogRecord }>('schedules/logs/get', { id })
    selectedLog.value = res.log
    logDetailTab.value = 'fingerprint'
    await nextTick()
    logDetailSectionRef.value?.scrollIntoView({ behavior: 'smooth', block: 'start' })
  } catch (cause) {
    error.value = errMsg(cause)
  } finally {
    logDetailLoading.value = false
  }
}

async function inspectPolicyLogs(p: SchedulePolicy) {
  selectedPolicyId.value = p.id
  suppressLogWatch = true
  try {
    logFilterPolicy.value = p.id
    logFilterGroup.value = ''
    logFilterAccount.value = ''
    logPageNum.value = 1
    await nextTick()
  } finally {
    suppressLogWatch = false
  }
  void loadLogs()
  logsSectionRef.value?.scrollIntoView({ behavior: 'smooth', block: 'start' })
}

async function inspectAccountLogs(accountId: string, policyId = '') {
  suppressLogWatch = true
  try {
    logFilterPolicy.value = policyId
    logFilterGroup.value = ''
    logFilterAccount.value = accountId
    logPageNum.value = 1
    await nextTick()
  } finally {
    suppressLogWatch = false
  }
  void loadLogs()
  logsSectionRef.value?.scrollIntoView({ behavior: 'smooth', block: 'start' })
}

watch([logView, logFilterPolicy, logIncludeClones, logFilterGroup, logFilterAccount], () => {
  if (suppressLogWatch) return
  logPageNum.value = 1
  void loadLogs()
})

async function syncOverviewAndLogs(silentLogs = true) {
  const prev = overviewLogSnapshot(overview.value)
  const ok = await loadOverview(true)
  if (!ok || disposed) return
  const next = overviewLogSnapshot(overview.value)
  if (shouldRefreshLogsAfterOverview(prev, next, lastLoadedLogs)) {
    await loadLogs(silentLogs)
  }
}

function schedulePoll() {
  clearTimeout(pollTimer)
  if (!disposed && document.visibilityState === 'visible') {
    const delay = activeCheckPollDelayMs(overview.value)
    pollTimer = setTimeout(async () => {
      if (!busy.value && !savingPolicy.value && !loading.value) {
        await syncOverviewAndLogs()
      }
      schedulePoll()
    }, delay)
  }
}

function handleVisibilityChange() {
  clearTimeout(pollTimer)
  if (!disposed && document.visibilityState === 'visible') {
    const run = (!busy.value && !savingPolicy.value && !loading.value)
      ? syncOverviewAndLogs()
      : Promise.resolve()
    void run.finally(() => schedulePoll())
  }
}

onMounted(() => {
  void loadAll().finally(() => schedulePoll())
  document.addEventListener('visibilitychange', handleVisibilityChange)
})
onScopeDispose(() => {
  disposed = true
  clearTimeout(pollTimer)
  document.removeEventListener('visibilitychange', handleVisibilityChange)
})
</script>

<template>
  <section class="flex min-w-0 flex-col gap-5">
    <p v-if="notice" role="status" class="schedule-notice">{{ notice }}</p>
    <div v-if="error" class="error-panel" role="alert">
      <strong>定时巡检操作未完成</strong>
      <p>{{ error }}</p>
      <ZButton size="small" @click="error = ''; loadAll()">重新加载</ZButton>
    </div>

    <!-- Inline confirmations -->
    <div v-if="confirmDeletePolicy" class="confirm-banner" role="alertdialog" aria-label="确认删除策略">
      <div class="flex flex-col gap-1 min-w-0">
        <strong>确认删除策略「{{ confirmDeletePolicy.name }}」？</strong>
        <p class="m-0 text-z-xs">删除策略后将同时自动删除该策略对应的全部检测日志记录，此操作不可撤销。</p>
      </div>
      <div class="flex gap-2">
        <ZButton size="small" :disabled="busy" @click="confirmDeletePolicy = null">取消</ZButton>
        <ZButton size="small" type="danger" :loading="busy" @click="confirmDelete">确认删除策略及日志</ZButton>
      </div>
    </div>

    <div v-if="confirmEnableAccount" class="confirm-banner" role="alertdialog" aria-label="确认手动恢复启用账号">
      <div class="flex flex-col gap-1 min-w-0">
        <strong>确认人工恢复启用账号「{{ confirmEnableAccount.account_name }}」？</strong>
        <p class="m-0 text-z-xs">请先查看下方检测报告确认模型行为正常；恢复启用后将重新参与主服务调度和后续随机巡检。</p>
      </div>
      <div class="flex gap-2">
        <ZButton size="small" :disabled="busy" @click="confirmEnableAccount = null">取消</ZButton>
        <ZButton size="small" type="primary" :loading="busy" @click="confirmEnable">确认恢复启用</ZButton>
      </div>
    </div>

    <!-- Top stats + DB size + retention settings -->
    <ZCard>
      <template #header>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="flex items-center gap-3">
            <span class="section-icon"><Database class="size-5" /></span>
            <div>
              <h2>定时降智巡检与存储状态</h2>
              <p class="subtitle">动态巡检分组或单账号 · 降智/不符自动禁用 · 多账号自动错峰执行</p>
            </div>
          </div>
          <ZIconButton text aria-label="刷新定时巡检状态" :disabled="loading" @click="loadAll"><RefreshCw class="size-4" /></ZIconButton>
        </div>
      </template>
      <template #body>
        <div class="schedule-stats-grid">
          <div class="stat-box">
            <span>启用策略</span>
            <strong>{{ activePolicyCount }} <small>/ {{ overview?.policies.length ?? 0 }}</small></strong>
            <span class="text-z-xs">分组内新增/移除账号动态同步</span>
          </div>
          <div class="stat-box">
            <span>问题 / 已禁用账号</span>
            <strong :class="{ 'text-z-error': (overview?.problem_accounts.length ?? 0) > 0 }">{{ overview?.problem_accounts.length ?? 0 }}</strong>
            <span class="text-z-xs">降智后自动禁用，等待人工恢复</span>
          </div>
          <div class="stat-box">
            <span>当前数据库大小</span>
            <strong>{{ formatBytes(overview?.storage.total_bytes ?? 0) }} <small>/ {{ formatBytes(overview?.storage.total_limit_bytes ?? 25165824) }}</small></strong>
            <progress class="sample-progress my-1" :value="storagePercent" :max="100" aria-label="数据库占用比例" />
            <span class="text-z-xs">
              巡检日志 {{ overview?.storage.logs_records ?? 0 }} 条（{{ formatBytes(overview?.storage.logs_bytes ?? 0) }}）·
              策略 {{ formatBytes(overview?.storage.schedules_bytes ?? 0) }} ·
              手动任务 {{ formatBytes(overview?.storage.runs_bytes ?? 0) }}
            </span>
          </div>
          <div class="stat-box">
            <span>定时巡检并发数（上限 {{ maxConcurrencyLimit }}）</span>
            <div class="flex flex-wrap items-center gap-2 mt-1">
              <ZInputNumber v-model="concurrencyInput" :min="1" :max="maxConcurrencyLimit" unit="并发" size="small" :disabled="busy" />
              <ZButton size="small" :loading="busy" @click="saveConcurrency()">保存并发</ZButton>
            </div>
            <span class="text-z-xs">多并发可同时检测多账号，启动时刻仍会错开，不在同一刻发包</span>
          </div>
          <div class="stat-box">
            <span>日志保留周期（默认 60 天）</span>
            <div class="flex flex-wrap items-center gap-2 mt-1">
              <ZInputNumber v-model="retentionInput" :min="1" :max="3650" unit="天" size="small" :disabled="busy" />
              <ZButton size="small" :loading="busy" @click="saveRetention">保存并清理</ZButton>
            </div>
            <span class="text-z-xs">删除策略或宿主删除账号时自动删除关联记录</span>
          </div>
        </div>

        <div
          v-if="overview?.capacity_summary?.insufficient_concurrency"
          class="capacity-warning-banner mt-4"
          role="alert"
        >
          <div class="flex items-start gap-2.5 min-w-0">
            <ShieldAlert class="size-4 shrink-0 mt-0.5" />
            <div class="flex flex-col gap-0.5 min-w-0">
              <strong class="text-z-sm">
                {{ overview.capacity_summary.exceeds_max_concurrency ? '策略容量超出最高并发上限' : '当前并发数不足以覆盖策略组内全部账号' }}
              </strong>
              <p class="m-0 text-z-xs">{{ overview.capacity_summary.warning }}</p>
            </div>
          </div>
          <ZButton
            v-if="!overview.capacity_summary.exceeds_max_concurrency && overview.capacity_summary.recommended_concurrency > (overview.settings.max_concurrency ?? 1)"
            size="small"
            type="primary"
            :disabled="busy"
            @click="saveConcurrency(overview.capacity_summary.recommended_concurrency)"
          >一键调至 {{ overview.capacity_summary.recommended_concurrency }} 并发</ZButton>
        </div>

        <div v-if="activeChecks.length" class="active-checks-stack mt-4" role="status">
          <div v-if="activeChecks.length > 1" class="flex flex-wrap items-center justify-between gap-2 text-z-xs muted">
            <span><strong>正在并行执行定时巡检：</strong>{{ activeChecks.length }} / {{ overview?.settings.max_concurrency ?? DEFAULT_MAX_CONCURRENCY }} 并发（各账号启动时刻已自动错开）</span>
          </div>
          <div
            v-for="check in activeChecks"
            :key="`${check.slot ?? 0}-${check.policy_id}-${check.account_id}`"
            class="active-check-bar"
          >
            <div class="flex flex-wrap items-center justify-between gap-2 text-z-sm">
              <div class="flex flex-wrap items-center gap-2 min-w-0">
                <span><strong>正在执行定时巡检：</strong>{{ check.policy_name }} · {{ check.account_name }}（{{ methodText(check.method) }} / {{ check.request_model }} → 预期 {{ check.expected_model }}）</span>
                <ZTag v-if="check.inflight" type="primary">请求中…</ZTag>
              </div>
              <span class="font-mono text-z-xs">
                有效样本 {{ check.valid_samples }} / {{ check.planned }}（已尝试 {{ check.attempts }}<template v-if="(check.failed_attempts ?? 0) > 0"> · 失败 {{ check.failed_attempts }}</template>）
              </span>
            </div>
            <progress class="sample-progress mt-2 mb-0" :value="check.valid_samples" :max="Math.max(1, check.planned)" />
            <div class="live-ranking-panel">
              <div class="flex flex-wrap items-center justify-between gap-2">
                <strong class="text-z-xs">当前模型实时排名</strong>
                <span v-if="check.live_ranking?.note" class="muted text-z-xs">{{ check.live_ranking.note }}</span>
              </div>
              <div v-if="check.live_ranking?.candidates?.length" class="live-ranking-grid">
                <div
                  v-for="(cand, idx) in check.live_ranking.candidates"
                  :key="`${cand.model}-${idx}`"
                  class="live-ranking-item"
                >
                  <div class="flex items-center justify-between gap-2 text-z-xs">
                    <div class="flex items-center gap-1.5 min-w-0">
                      <span class="live-ranking-rank">#{{ idx + 1 }}</span>
                      <span class="truncate font-emphasis">{{ cand.display_name }}</span>
                      <ZTag v-if="cand.model === check.expected_model" type="success">预期</ZTag>
                    </div>
                    <span class="font-mono shrink-0">{{ formatLiveCandidateMetric(cand, check.live_ranking!.mode) }}</span>
                  </div>
                  <div
                    v-if="check.live_ranking.mode === 'probability' && cand.probability != null"
                    class="candidate-track"
                  >
                    <div :style="{ width: `${Math.max(0, Math.min(100, cand.probability * 100))}%` }" />
                  </div>
                </div>
              </div>
              <p v-else class="m-0 text-z-xs muted">
                {{ check.live_ranking?.note || '等待首个有效样本返回后计算当前模型排名…' }}
              </p>
            </div>
          </div>
        </div>
      </template>
    </ZCard>

    <!-- Policy Create / Edit Form -->
    <div ref="editorSectionRef">
    <ZCard>
      <template #header>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="flex items-center gap-3">
            <span class="section-icon"><Clock class="size-5" /></span>
            <div>
              <h2>{{ editingId ? '编辑定时检测策略' : '新建定时检测策略' }}</h2>
              <p class="subtitle">选择分组或单账号、检测方法、计量 Key 与预期模型；筛选结果非第一候选或不符时自动禁用该账号</p>
            </div>
          </div>
          <ZButton v-if="editingId" size="small" @click="resetEditor"><X class="size-4" />取消编辑</ZButton>
        </div>
      </template>
      <template #body>
        <div class="form-grid">
          <div class="field">
            <label for="sched-name">策略名称</label>
            <ZInput id="sched-name" v-model="formName" placeholder="例如：月抛分组 GPT 巡检" :maxlength="100" :disabled="savingPolicy" />
          </div>
          <div class="field">
            <label id="sched-target-type-label">检测目标类型</label>
            <ZSegmented
              v-model="formTargetType"
              aria-labelledby="sched-target-type-label"
              aria-label="检测目标类型"
              :options="[{ value: 'group', label: '账号分组（动态）' }, { value: 'account', label: '单个账号' }]"
              :disabled="savingPolicy"
            />
          </div>

          <div class="field">
            <label id="sched-target-label">{{ formTargetType === 'group' ? '目标账号分组' : '目标 OpenAI 账号' }}</label>
            <ZSelect
              v-if="formTargetType === 'group'"
              v-model="formTargetId"
              aria-labelledby="sched-target-label"
              :options="groupOptions"
              placeholder="选择要动态巡检的账号分组"
              filterable
              :disabled="loading || savingPolicy"
            />
            <ZSelect
              v-else
              v-model="formTargetId"
              aria-labelledby="sched-target-label"
              :options="accountOptions"
              placeholder="选择要定期检查的单个账号"
              filterable
              :disabled="loading || savingPolicy"
            />
          </div>

          <div class="field">
            <label id="sched-key-label">计量令牌 Key</label>
            <ZSelect
              v-model="formKeyId"
              aria-labelledby="sched-key-label"
              :options="keyOptions"
              placeholder="选择检测时使用的令牌 Key"
              filterable
              :disabled="loading || savingPolicy"
            />
          </div>

          <div class="field col-span-full">
            <label id="sched-method-label">检测方法</label>
            <ZSegmented
              v-model="formMethod"
              aria-labelledby="sched-method-label"
              aria-label="定时检测方法"
              :options="methodOptions"
              :disabled="loading || savingPolicy"
            />
          </div>

          <div class="field">
            <label id="sched-req-model-label">请求模型</label>
            <ZSelect
              v-model="formRequestModel"
              aria-labelledby="sched-req-model-label"
              :options="models.map(m => ({ value: m, label: m }))"
              :loading="modelsLoading"
              :disabled="!formKeyId || savingPolicy"
              placeholder="先选择计量 Key 再选请求模型"
              filterable
            />
          </div>

          <div class="field">
            <label id="sched-exp-model-label">{{ formMethod === 'meow' ? '对照基线（预期模型）' : '预期第一候选模型' }}</label>
            <ZSelect
              v-model="formExpectedModel"
              aria-labelledby="sched-exp-model-label"
              :options="expectedModelOptions"
              placeholder="选择预期的第一候选模型"
              filterable
              :disabled="loading || savingPolicy"
            />
          </div>

          <div v-if="formMethod === 'meow'" class="field col-span-full">
            <label id="sched-tier-label">Meow 检测档位</label>
            <ZSegmented v-model="formTier" aria-labelledby="sched-tier-label" aria-label="Meow 检测档位" :options="tierOptions" :disabled="savingPolicy" />
          </div>

          <!-- Scheduling rule -->
          <div class="field col-span-full">
            <label id="sched-mode-label">定时触发模式</label>
            <ZSegmented
              v-model="formMode"
              aria-labelledby="sched-mode-label"
              aria-label="定时触发模式"
              :options="[
                { value: 'interval', label: '每隔固定 / 区间小时检测' },
                { value: 'window_interval', label: '指定时间段内间隔检测' },
              ]"
              :disabled="savingPolicy"
            />
          </div>

          <div class="field">
            <label id="sched-min-hours-label">最小检测间隔（小时）</label>
            <ZInputNumber v-model="formMinHours" aria-labelledby="sched-min-hours-label" class="w-full" :min="1" :max="720" unit="小时" :disabled="savingPolicy" />
          </div>
          <div class="field">
            <label id="sched-max-hours-label">最大检测间隔（小时，等于最小值为固定间隔）</label>
            <ZInputNumber v-model="formMaxHours" aria-labelledby="sched-max-hours-label" class="w-full" :min="formMinHours" :max="720" unit="小时" :disabled="savingPolicy" />
          </div>

          <template v-if="formMode === 'window_interval'">
            <div class="field">
              <label for="sched-win-start">允许检测时段 · 开始时间</label>
              <input id="sched-win-start" v-model="formStartTime" type="time" class="time-input" :disabled="savingPolicy" />
            </div>
            <div class="field">
              <label for="sched-win-end">允许检测时段 · 结束时间（支持跨午夜如 22:00–06:00）</label>
              <input id="sched-win-end" v-model="formEndTime" type="time" class="time-input" :disabled="savingPolicy" />
            </div>
            <div class="field">
              <label id="sched-tz-label">时段参考时区</label>
              <ZSelect v-model="formTimezoneOffset" aria-labelledby="sched-tz-label" :options="timezoneOptions" :disabled="savingPolicy" />
            </div>
          </template>

          <div class="field">
            <label id="sched-jitter-label">随机抖动防定时检测（分钟，自动叠加随机秒 0–59s）</label>
            <ZInputNumber v-model="formJitterMinutes" aria-labelledby="sched-jitter-label" class="w-full" :min="1" :max="120" unit="分钟" :disabled="savingPolicy" />
          </div>
        </div>

        <div
          v-if="formCapacity?.insufficient_concurrency"
          class="capacity-warning-banner mt-4"
          role="alert"
        >
          <div class="flex items-start gap-2.5 min-w-0">
            <ShieldAlert class="size-4 shrink-0 mt-0.5" />
            <p class="m-0 text-z-xs">{{ formCapacity.warning }}</p>
          </div>
          <ZButton
            v-if="!formCapacity.exceeds_max_concurrency && formCapacity.recommended_concurrency > (overview?.settings.max_concurrency ?? DEFAULT_MAX_CONCURRENCY)"
            size="small"
            type="primary"
            :disabled="busy"
            @click="saveConcurrency(formCapacity.recommended_concurrency)"
          >调至 {{ formCapacity.recommended_concurrency }} 并发</ZButton>
        </div>

        <div class="start-row">
          <p class="muted text-z-xs m-0">
            规则预览：{{ describeSchedule({
              mode: formMode,
              interval_min_hours: formMinHours,
              interval_max_hours: formMaxHours,
              window_start_minute: parseTimeToMinuteOfDay(formStartTime),
              window_end_minute: parseTimeToMinuteOfDay(formEndTime),
              timezone_offset_minutes: formTimezoneOffset,
              jitter_minutes: formJitterMinutes,
            }) }}<br>
            多账号错峰：同策略内多账号自动错开随机时间，避免同时或连续扎堆检测。<br>
            判定规则：筛选出的第一候选不是 <strong>{{ formExpectedModel || '所选预期模型' }}</strong> 或检测结果不符合（如行为偏移 / 拒绝归因 / 非语言模型）时，自动在项目中禁用该账号，其余账号不受影响，下次检测自动跳过已禁用账号。
          </p>
          <div class="flex items-center gap-3">
            <ZSwitch v-model="formEnabled" active-text="启用" inactive-text="暂停" />
            <ZButton type="primary" :disabled="!canSubmitPolicy" :loading="savingPolicy" @click="submitPolicy">
              <Plus class="size-4" />{{ editingId ? '保存策略' : '创建策略' }}
            </ZButton>
          </div>
        </div>
      </template>
    </ZCard>
    </div>

    <!-- Policies Table -->
    <ZCard>
      <template #header>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2>定时检测策略列表</h2>
            <p class="subtitle">点击策略查看其关联分组/账号的独立巡检计划与日志；支持复制、立即触发与删除</p>
          </div>
          <ZTag>{{ overview?.policies.length ?? 0 }} 条策略</ZTag>
        </div>
      </template>
      <template #body>
        <ZTable
          :columns="policyColumns"
          :data="overview?.policies ?? []"
          :loading="loading"
          empty-text="尚未创建定时检测策略。在上方选择分组或账号、检测方法和调度规则即可创建。"
        >
          <template #name="{ row }">
            <div class="flex flex-col gap-1 min-w-0">
              <div class="flex flex-wrap items-center gap-1.5">
                <button type="button" class="link-btn text-left font-emphasis" @click="inspectPolicyLogs(row)">
                  {{ row.name }}
                </button>
                <ZTag v-if="(row.clone_count ?? 0) > 0">{{ row.clone_count }} 个副本</ZTag>
              </div>
              <div class="flex flex-wrap items-center gap-1.5 text-z-xs">
                <ZTag>{{ row.target_type === 'group' ? '分组' : '单账号' }}</ZTag>
                <span class="muted">{{ row.target_name || row.target_id }}（{{ row.enabled_member_count }}/{{ row.member_count }}）</span>
                <ZTag v-if="row.problem_count > 0" type="danger">问题 {{ row.problem_count }}</ZTag>
                <ZTag v-if="row.enabled && row.capacity?.insufficient_concurrency" type="warning" :title="row.capacity.warning ?? ''">建议 ≥{{ row.capacity.recommended_concurrency }} 并发</ZTag>
                <ZTag v-if="row.target_missing" type="warning">目标已删除</ZTag>
              </div>
              <span v-if="row.cloned_from_policy_name" class="muted text-z-xs">复制自：{{ row.cloned_from_policy_name }}</span>
            </div>
          </template>
          <template #model="{ row }">
            <div class="text-z-xs min-w-0">
              <div><strong>{{ methodText(row.method) }}</strong> · {{ row.key_name }}</div>
              <div class="font-mono muted break-all">{{ row.request_model }} → {{ row.expected_model }} ({{ tierText[row.tier] || row.tier }})</div>
            </div>
          </template>
          <template #schedule="{ row }">
            <div class="flex flex-col gap-0.5 text-z-xs min-w-0">
              <span class="font-mono">{{ row.enabled ? `下次：${formatExactTime(row.next_run_at_ms)}` : '已暂停' }}</span>
              <span class="muted">{{ describeSchedule(row.schedule) }}</span>
            </div>
          </template>
          <template #status="{ row }">
            <ZSwitch
              :model-value="row.enabled"
              size="small"
              :disabled="busy || row.target_missing"
              @update:model-value="val => togglePolicy(row, Boolean(val))"
            />
          </template>
          <template #actions="{ row }">
            <div class="table-actions justify-center">
              <ZIconButton text size="small" title="查看账号与日志" :aria-label="`查看策略 ${row.name} 的账号与日志`" @click="inspectPolicyLogs(row)"><FileSearch class="size-4" /></ZIconButton>
              <ZIconButton text size="small" title="立即执行策略" :aria-label="`立即执行策略 ${row.name}`" :disabled="busy || !row.enabled || row.enabled_member_count === 0" @click="triggerPolicy(row.id)"><Play class="size-4" /></ZIconButton>
              <ZIconButton text size="small" title="复制策略" :aria-label="`复制策略 ${row.name}`" :disabled="busy" @click="duplicatePolicy(row)"><Copy class="size-4" /></ZIconButton>
              <ZIconButton text size="small" title="编辑策略" :aria-label="`编辑策略 ${row.name}`" :disabled="busy" @click="editPolicy(row)"><Pencil class="size-4" /></ZIconButton>
              <ZIconButton text size="small" title="删除策略" :aria-label="`删除策略 ${row.name}`" :disabled="busy" @click="confirmDeletePolicy = row"><Trash2 class="size-4" /></ZIconButton>
            </div>
          </template>
        </ZTable>
      </template>
    </ZCard>

    <!-- Selected Policy Per-Account Schedule Table -->
    <ZCard v-if="selectedPolicy">
      <template #header>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2>策略账号明细 · {{ selectedPolicy.name }}</h2>
            <p class="subtitle">
              {{ selectedPolicy.target_type === 'group' ? `动态分组「${selectedPolicy.target_name}」` : `单账号「${selectedPolicy.target_name}」` }} ·
              每个账号拥有独立的随机巡检时间（精确到秒），同组多账号自动错开执行，禁用账号自动跳过
            </p>
          </div>
          <div class="flex gap-2">
            <ZButton size="small" :disabled="busy || !selectedPolicy.enabled || selectedPolicy.enabled_member_count === 0" @click="triggerPolicy(selectedPolicy.id)">
              <Play class="size-4" />立即巡检全部启用账号
            </ZButton>
          </div>
        </div>
      </template>
      <template #body>
        <ZTable
          row-key="account_id"
          :columns="memberColumns"
          :data="selectedPolicy.accounts"
          empty-text="该策略目标下当前没有 OpenAI 账号。"
        >
          <template #host_state="{ row }">
            <ZTag v-if="row.currently_enabled && row.last_action_taken === 'disable_failed'" type="danger">自动禁用失败（仍处于启用状态）</ZTag>
            <ZTag v-else-if="row.currently_enabled" type="success">已启用</ZTag>
            <ZTag v-else-if="row.auto_disabled" type="danger">已自动禁用 · 等待人工恢复</ZTag>
            <ZTag v-else type="warning">已禁用（跳过）</ZTag>
          </template>
          <template #last_result="{ row }">
            <div v-if="activeCheckForAccount(selectedPolicy.id, row.account_id)" class="flex flex-col gap-1 min-w-0">
              <div class="flex flex-wrap items-center gap-1.5">
                <ZTag type="primary">
                  检测中 {{ activeCheckForAccount(selectedPolicy.id, row.account_id)!.valid_samples }}/{{ activeCheckForAccount(selectedPolicy.id, row.account_id)!.planned }}
                </ZTag>
                <span v-if="activeCheckForAccount(selectedPolicy.id, row.account_id)!.inflight" class="muted text-z-xs">请求中…</span>
              </div>
              <div
                v-if="activeCheckForAccount(selectedPolicy.id, row.account_id)!.live_ranking?.candidates?.length"
                class="member-live-ranking"
              >
                <div
                  v-for="(cand, idx) in activeCheckForAccount(selectedPolicy.id, row.account_id)!.live_ranking!.candidates.slice(0, 3)"
                  :key="`${cand.model}-${idx}`"
                  class="flex items-center justify-between gap-2 text-z-xs"
                >
                  <span class="truncate"><span class="live-ranking-rank">#{{ idx + 1 }}</span> {{ cand.display_name }}</span>
                  <span class="font-mono shrink-0">{{ formatLiveCandidateMetric(cand, activeCheckForAccount(selectedPolicy.id, row.account_id)!.live_ranking!.mode) }}</span>
                </div>
              </div>
              <span v-else class="muted text-z-xs">
                {{ activeCheckForAccount(selectedPolicy.id, row.account_id)!.live_ranking?.note || '等待首个有效样本返回…' }}
              </span>
              <span v-if="row.last_decision" class="muted text-z-xs">
                上次：{{ decisionLabel(row.last_decision, row.last_action_taken ?? (row.auto_disabled ? 'disabled' : 'none')) }}
              </span>
            </div>
            <div v-else class="flex flex-col gap-0.5 min-w-0">
              <div class="flex flex-wrap items-center gap-1.5">
                <ZTag :type="decisionTone(row.last_decision, row.last_action_taken ?? (row.auto_disabled ? 'disabled' : 'none'))">
                  {{ decisionLabel(row.last_decision, row.last_action_taken ?? (row.auto_disabled ? 'disabled' : 'none')) }}
                </ZTag>
                <span v-if="row.last_top_model" class="font-mono text-z-xs">
                  #1 {{ row.last_top_model }}<template v-if="row.last_top_probability != null"> ({{ (row.last_top_probability * 100).toFixed(1) }}%)</template>
                </span>
              </div>
              <span v-if="row.last_run_at_ms" class="muted text-z-xs">{{ formatExactTime(row.last_run_at_ms) }}</span>
            </div>
          </template>
          <template #next_run_at_ms="{ row }">
            <span v-if="activeCheckForAccount(selectedPolicy.id, row.account_id)" class="text-z-xs font-emphasis">正在检测中…</span>
            <span v-else-if="!row.currently_enabled" class="muted text-z-xs">已跳过（等待人工恢复）</span>
            <span v-else-if="!selectedPolicy.enabled" class="muted text-z-xs">策略已暂停</span>
            <span v-else class="font-mono text-z-xs">{{ formatExactTime(row.next_run_at_ms) }}</span>
          </template>
          <template #actions="{ row }">
            <div class="table-actions justify-end">
              <ZButton size="small" @click="inspectAccountLogs(row.account_id, selectedPolicy.id)">日志</ZButton>
              <ZButton
                v-if="row.currently_enabled && selectedPolicy.enabled"
                size="small"
                :disabled="busy || !!activeCheckForAccount(selectedPolicy.id, row.account_id)"
                @click="triggerPolicy(selectedPolicy.id, row.account_id)"
              >{{ activeCheckForAccount(selectedPolicy.id, row.account_id) ? '检测中' : '立即测' }}</ZButton>
              <ZButton
                v-if="!row.currently_enabled"
                size="small"
                type="primary"
                :disabled="busy"
                @click="confirmEnableAccount = { account_id: row.account_id, account_name: row.account_name }"
              ><RotateCcw class="size-3.5" />恢复启用</ZButton>
            </div>
          </template>
        </ZTable>
      </template>
    </ZCard>

    <!-- Problem Accounts Summary Card -->
    <ZCard v-if="(overview?.problem_accounts.length ?? 0) > 0">
      <template #header>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="flex items-center gap-3">
            <span class="section-icon section-icon-danger"><ShieldAlert class="size-5" /></span>
            <div>
              <h2>问题账号（降智自动禁用记录）</h2>
              <p class="subtitle">这些账号在定时巡检中未匹配预期第一候选模型或结果异常；请人工核对检测日志后再决定是否恢复启用</p>
            </div>
          </div>
          <ZTag type="danger">{{ overview?.problem_accounts.length ?? 0 }} 个问题账号</ZTag>
        </div>
      </template>
      <template #body>
        <div class="flex flex-col gap-3">
          <div v-for="item in overview?.problem_accounts ?? []" :key="`${item.policy_id}-${item.account_id}`" class="problem-row">
            <div class="flex flex-col gap-1 min-w-0">
              <div class="flex flex-wrap items-center gap-2">
                <strong>{{ item.account_name }}</strong>
                <ZTag :type="problemAccountStatusTone(item)">
                  {{ problemAccountStatusLabel(item) }}
                </ZTag>
                <ZTag>{{ item.policy_name }}</ZTag>
                <ZTag v-if="item.group_name">{{ item.group_name }}</ZTag>
              </div>
              <p class="m-0 text-z-xs muted">
                {{ methodText(item.method) }} · 请求 {{ item.request_model }} · 预期 {{ item.expected_model }}
                <template v-if="item.last_top_model"> · 实际 #1 {{ item.last_top_model }}<template v-if="item.last_top_probability != null"> ({{ (item.last_top_probability * 100).toFixed(1) }}%)</template></template>
                · {{ formatExactTime(item.auto_disabled_at_ms || item.last_run_at_ms) }}
              </p>
              <p v-if="item.last_reason" class="m-0 text-z-xs">{{ item.last_reason }}</p>
            </div>
            <div class="flex flex-wrap items-center gap-2 shrink-0">
              <ZButton v-if="item.last_log_id" size="small" @click="openLogDetail(item.last_log_id)">查看判定报告</ZButton>
              <ZButton size="small" @click="inspectAccountLogs(item.account_id, item.policy_id)">全部日志</ZButton>
              <ZButton
                v-if="!item.currently_enabled"
                size="small"
                type="primary"
                :disabled="busy"
                @click="confirmEnableAccount = { account_id: item.account_id, account_name: item.account_name }"
              ><RotateCcw class="size-3.5" />手动恢复启用</ZButton>
            </div>
          </div>
        </div>
      </template>
    </ZCard>

    <!-- Check Logs & Auxiliary Judgment Card -->
    <div ref="logsSectionRef">
    <ZCard>
      <template #header>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2>定时巡检日志记录</h2>
            <p class="subtitle">保留最近 {{ overview?.settings.retention_days ?? 60 }} 天 · 可按策略（含副本）、分组、账号筛选，点击明细辅助人工判断</p>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <ZSwitch
              v-if="logFilterPolicy && (selectedFilterPolicy?.clone_count ?? 0) > 0"
              v-model="logIncludeClones"
              size="small"
              active-text="含副本策略"
              inactive-text="仅当前策略"
            />
            <ZTag>{{ logPage.total }} 条记录</ZTag>
          </div>
        </div>
      </template>
      <template #body>
        <div class="log-filter-bar mb-4">
          <ZSegmented
            v-model="logView"
            aria-label="日志快捷筛选"
            :options="[
              { value: 'all', label: '全部记录' },
              { value: 'disabled', label: '仅降智禁用' },
              { value: 'error', label: '仅执行异常' },
            ]"
          />
          <ZSelect
            v-model="logFilterPolicy"
            :options="[{ value: '', label: '全部策略' }, ...(overview?.policies ?? []).map(p => ({ value: p.id, label: p.name }))]"
            placeholder="按策略筛选"
            filterable
          />
          <ZSelect
            v-model="logFilterGroup"
            :options="[{ value: '', label: '全部分组' }, ...(overview?.groups ?? []).map(g => ({ value: g.id, label: g.name }))]"
            placeholder="按分组筛选"
            filterable
          />
          <ZSelect
            v-model="logFilterAccount"
            :options="[{ value: '', label: '全部账号' }, ...accountOptions]"
            placeholder="按账号筛选"
            filterable
          />
        </div>

        <ZTable
          :columns="logColumns"
          :data="logPage.items"
          :loading="logsLoading"
          empty-text="当前筛选条件下暂无定时巡检日志。"
        >
          <template #policy_name="{ row }">
            <div class="text-z-xs">
              <div class="font-emphasis">{{ row.policy_name }}</div>
              <div v-if="row.group_name" class="muted">分组：{{ row.group_name }}</div>
            </div>
          </template>
          <template #model="{ row }">
            <div class="text-z-xs">
              <div>{{ methodText(row.method) }}</div>
              <div class="font-mono muted">{{ row.request_model }} → {{ row.expected_model }}</div>
            </div>
          </template>
          <template #top="{ row }">
            <span v-if="row.top_model_name || row.top_model" class="font-mono text-z-xs">
              {{ row.top_model_name || row.top_model }}
              <template v-if="row.top_probability != null"> ({{ (row.top_probability * 100).toFixed(1) }}%)</template>
            </span>
            <span v-else class="muted text-z-xs">—</span>
          </template>
          <template #result="{ row }">
            <div class="flex flex-col gap-0.5">
              <ZTag :type="decisionTone(row.decision, row.action_taken)">
                {{ decisionLabel(row.decision, row.action_taken) }}
              </ZTag>
              <span class="muted text-z-xs">{{ row.valid_samples }}/{{ row.planned_samples }} 样本 · {{ formatBytes(row.byte_size) }}</span>
            </div>
          </template>
          <template #actions="{ row }">
            <ZButton size="small" :loading="logDetailLoading && selectedLog?.id === row.id" @click="openLogDetail(row.id)">详情</ZButton>
          </template>
        </ZTable>

        <div v-if="logPage.total_pages > 1" class="flex items-center justify-between gap-3 mt-4 text-z-xs muted">
          <span>第 {{ logPage.page }} / {{ logPage.total_pages }} 页（共 {{ logPage.total }} 条）</span>
          <div class="flex gap-2">
            <ZButton size="small" :disabled="logPage.page <= 1 || logsLoading" @click="logPageNum = Math.max(1, logPage.page - 1); loadLogs()">上一页</ZButton>
            <ZButton size="small" :disabled="logPage.page >= logPage.total_pages || logsLoading" @click="logPageNum = logPage.page + 1; loadLogs()">下一页</ZButton>
          </div>
        </div>
      </template>
    </ZCard>
    </div>

    <!-- Selected Log Detail Card -->
    <div v-if="selectedLog" ref="logDetailSectionRef">
    <ZCard>
      <template #header>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <div class="flex flex-wrap items-center gap-2">
              <h2>检测日志详情 · {{ selectedLog.account_name }}</h2>
              <ZTag :type="decisionTone(selectedLog.decision, selectedLog.action_taken)">
                {{ decisionLabel(selectedLog.decision, selectedLog.action_taken) }}
              </ZTag>
              <ZTag>{{ methodText(selectedLog.method) }}</ZTag>
            </div>
            <p class="subtitle">
              策略「{{ selectedLog.policy_name }}」<template v-if="selectedLog.group_name"> · 分组「{{ selectedLog.group_name }}」</template>
              · {{ selectedLog.request_model }} → 预期 {{ selectedLog.expected_model }} · Key：{{ selectedLog.key_name }}
            </p>
          </div>
          <ZIconButton text aria-label="关闭日志详情" @click="selectedLog = null"><X class="size-4" /></ZIconButton>
        </div>
      </template>
      <template #body>
        <p class="mt-0 mb-4 text-z-sm">
          <CheckCircle2 v-if="selectedLog.decision === 'pass'" class="size-4 inline mr-1.5 text-z-success" />
          <ShieldAlert v-else class="size-4 inline mr-1.5 text-z-error" />
          {{ selectedLog.decision_reason }}
        </p>
        <div class="flex flex-wrap justify-between items-center gap-3 mb-4">
          <ZSegmented
            v-model="logDetailTab"
            aria-label="日志详情视图"
            :options="[{ value: 'fingerprint', label: '指纹报告' }, { value: 'samples', label: '请求明细' }]"
          />
          <span class="muted text-z-xs">
            开始 {{ formatExactTime(selectedLog.started_at) }} · 结束 {{ formatExactTime(selectedLog.finished_at) }} ·
            有效样本 {{ selectedLog.valid_samples }}/{{ selectedLog.planned_samples }}（失败 {{ selectedLog.failed_attempts }}）
          </span>
        </div>

        <div v-if="logDetailTab === 'fingerprint'" class="report-grid">
          <div>
            <p class="text-z-sm font-emphasis mt-0 mb-3">前 5 候选匹配结果</p>
            <p v-if="!logDetailCandidates.length" class="muted text-z-sm mb-3">本次检测未产生候选排名（可能为执行异常或序列形态异常）。</p>
            <div v-for="[name, value] in logDetailCandidates" :key="name" class="candidate">
              <div class="flex justify-between gap-3 text-z-sm">
                <span class="break-all">{{ name === 'other_known_external' ? '其他 / 未建模行为' : name === '__unknown_model__' ? '未知 / 库外模型' : name }}</span>
                <span class="font-mono">{{ (value * 100).toFixed(1) }}%</span>
              </div>
              <div class="candidate-track"><div :style="{ width: `${Math.max(0, Math.min(100, value * 100))}%` }" /></div>
            </div>
          </div>
          <div class="report-note">
            <strong>{{ selectedLog.verdict }}</strong>
            <p v-if="selectedLogTraceAnalysis?.reject_reason_zh && selectedLog.planned_samples > 0 && selectedLog.valid_samples >= selectedLog.planned_samples">{{ selectedLogTraceAnalysis.reject_reason_zh }}</p>
            <p v-else-if="selectedLog.report?.reasons?.length">{{ selectedLog.report.reasons.map(r => reasonText[r] || r).join('，') }}</p>
            <ul v-if="selectedLogTraceChecks.length" class="decision-checks">
              <li v-for="item in selectedLogTraceChecks" :key="item.label">
                <span>{{ item.label }}</span>
                <span :class="item.passed ? 'decision-check-pass' : 'decision-check-fail'">{{ item.detail }}</span>
              </li>
            </ul>
            <p v-if="selectedLog.disable_error">禁用接口返回异常：{{ selectedLog.disable_error }}</p>
            <p class="text-z-xs mb-1">
              {{ methodText(selectedLog.method) }} · 档位 {{ tierText[selectedLog.tier] || selectedLog.tier }}
              <template v-if="selectedLog.baseline_version"> · 基线 {{ selectedLog.baseline_version }}</template>
            </p>
            <code v-if="selectedLog.baseline_hash" class="baseline-hash">{{ selectedLog.baseline_hash }}</code>
          </div>
        </div>
        <AttemptTable v-else :attempts="selectedLog.attempts" />
      </template>
    </ZCard>
    </div>
  </section>
</template>
