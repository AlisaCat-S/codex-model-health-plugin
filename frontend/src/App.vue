<script setup lang="ts">
import { computed, onMounted, onScopeDispose, ref, watch } from 'vue'
import { ZButton, ZCard, ZSelect, ZSegmented, ZTable, ZTag, ZIconButton, ZConfigProvider } from '@codex-proxy/ui'
import type { TableColumn } from '@codex-proxy/ui'
import { zhHans } from '@codex-proxy/ui/locale'
import { Play, Pause, Square, RefreshCw, FlaskConical, ArrowRight, Check, Fingerprint, ShieldCheck } from '@lucide/vue'
import { api } from './api'
import type { Bootstrap, Run, History, Method } from './api'
import { accountDisplayName } from './accountDisplay'
import { formatTime, methodText, modelTraceChecks, runStatusText, tierText, verdict, tone, reasonText } from './presentation'
import SourceUpdates from './SourceUpdates.vue'
import AttemptTable from './AttemptTable.vue'
import SchedulePanel from './SchedulePanel.vue'

const preview = import.meta.env.DEV && new URLSearchParams(location.search).get('preview') === '1'
const panel = ref<'schedules' | 'manual'>(new URLSearchParams(location.search).get('panel') === 'manual' ? 'manual' : 'schedules')
const bootstrap = ref<Bootstrap | null>(null), history = ref<History[]>([]), run = ref<Run | null>(null)
const loading = ref(true), error = ref(''), action = ref(false), connectionError = ref(''), modelsLoading = ref(false), starting = ref(false)
const account = ref(''), key = ref(''), model = ref(''), claimed = ref(''), tier = ref('low'), models = ref<string[]>([])
const method = ref<Method>('meow')
const catalog = computed(() => bootstrap.value?.catalog.methods.find(c => c.method === method.value))
const methodOptions = computed(() => bootstrap.value?.catalog.methods.map(c => ({value:c.method,label:c.label})) ?? [])
watch(method, value => { const unified = value === 'modeltrace' || value === 'dubias'; tier.value = unified ? 'fixed' : 'low'; claimed.value = unified ? 'unified' : '' })
const reportView = ref('fingerprint')
let disposed = false, modelSequence = 0, viewVersion = 0, polling = false
let pollTimer: ReturnType<typeof setTimeout> | undefined
const tierOptions = computed(() => catalog.value?.tiers.map(t => ({value:t.id,label:`${({low:'快速',medium:'标准',high:'完整'} as Record<string,string>)[t.id]} · ${t.count} 题`})) ?? [])
const count = computed(() => catalog.value?.tiers.find(t => t.id === tier.value)?.count ?? 0)
const finished = computed(() => run.value?.status === 'completed' || run.value?.status === 'stopped')
const valid = computed(() => run.value?.attempts.filter(a => a.status === 'ok').length ?? 0)
const failures = computed(() => run.value?.attempts.filter(a => a.status === 'error').length ?? 0)
const canStart = computed(() => account.value && key.value && model.value && claimed.value && !loading.value && !modelsLoading.value && !action.value && !error.value)
const lastError = computed(() => run.value?.task_error || [...(run.value?.attempts ?? [])].reverse().find(a => a.status === 'error')?.error)
const enqueued = computed(() => run.value?.background && run.value.queued_at != null)
const traceReport = computed(() => run.value?.report.method === 'modeltrace' ? run.value.report : null)
const traceChecks = computed(() => traceReport.value && traceReport.value.planned_samples > 0 && traceReport.value.valid_samples >= traceReport.value.planned_samples ? modelTraceChecks(traceReport.value.analysis) : [])
const dubiasReport = computed(() => run.value?.report.method === 'dubias' ? run.value.report : null)
const traceOpenSet = computed(() => traceReport.value?.analysis?.unknown_probability != null)
const dubiasPartial = computed(() => dubiasReport.value?.analysis?.decision === 'partial')
const dubiasPartialCandidates = computed<[string, number][]>(() => {
  const analysis = dubiasReport.value?.analysis
  if (!analysis || analysis.decision !== 'partial') return []
  return analysis.results.slice(0, 5).map(r => [r.display_name, r.score])
})
const dubiasFamilies = computed(() => {
  const list = dubiasReport.value?.family_probabilities ?? []
  const significant = list.filter(f => f.probability >= 0.001).slice(0, 6)
  return significant.length ? significant : list.slice(0, 1)
})
const candidates = computed<[string, number][]>(() => {
  const report = run.value?.report
  if (report?.method === 'modeltrace') {
    const analysis = report.analysis
    if (!analysis) return []
    const entries: [string, number][] = analysis.results.map(r => [r.display_name, r.probability])
    if (typeof analysis.unknown_probability === 'number') {
      entries.push(['__unknown_model__', analysis.unknown_probability])
      return entries.sort((a, b) => b[1] - a[1]).slice(0, 5)
    }
    return entries.slice(0, 5)
  }
  if (report?.method === 'dubias') {
    const analysis = report.analysis
    if (!analysis || analysis.decision !== 'scored') return []
    return analysis.results.filter((r): r is typeof r & {probability: number} => typeof r.probability === 'number').slice(0, 5).map(r => [r.display_name, r.probability])
  }
  return Object.entries(report?.matches ?? {}).sort((a, b) => b[1] - a[1])
})
const historyColumns: TableColumn<History>[] = [{key:'created_at',label:'检测时间',kind:'datetime',formatter:value=>formatTime(Number(value))},{key:'account_name',label:'账号',kind:'identity',size:'xl'},{key:'method',label:'检测方法',size:'lg',formatter:value=>methodText(value as Method | undefined)},{key:'request_model',label:'请求模型',kind:'mono',size:'lg'},{key:'tier',label:'检测档位',size:'lg',formatter:value=>tierText[String(value)]},{key:'result',label:'检测结果',kind:'custom',size:'xl'},{key:'actions',label:'操作',kind:'custom',width:72,fixedWidth:true,fixed:false,align:'center'}]
const accountOptions = computed(() => bootstrap.value?.accounts.map(a => ({value:a.id,label:accountDisplayName(a)})) ?? [])

function message(cause: unknown) { return cause instanceof Error ? cause.message : String(cause) }
async function loadHistory() { history.value = (await api<{runs: History[]}>('runs')).runs }
async function load() {
  loading.value = true; error.value = ''
  try { bootstrap.value = await api<Bootstrap>('bootstrap'); await loadHistory(); if (key.value) await loadModels(key.value) }
  catch (cause) { error.value = message(cause) }
  finally { loading.value = false }
}
async function loadModels(value: string) {
  const sequence = ++modelSequence
  model.value = ''; models.value = []; error.value = ''
  if (!value) return
  modelsLoading.value = true
  try { const result = await api<{models: string[]}>('models', {key_id:value}); if (sequence === modelSequence) models.value = result.models }
  catch (cause) { if (sequence === modelSequence) error.value = message(cause) }
  finally { if (sequence === modelSequence) modelsLoading.value = false }
}
watch(key, value => { void loadModels(value) })
async function operate(fn: () => Promise<void>) {
  if (action.value) return
  ++viewVersion
  action.value = true; error.value = ''
  try { await fn() } catch (cause) { error.value = message(cause) }
  finally { action.value = false }
}
function schedulePoll(delay = 2000) {
  clearTimeout(pollTimer)
  if (!disposed && document.visibilityState === 'visible') pollTimer = setTimeout(() => void refreshStatus(), delay)
}
async function refreshStatus() {
  if (polling || disposed || document.visibilityState !== 'visible') return
  if (action.value || loading.value) { schedulePoll(); return }
  polling = true
  const version = viewVersion, id = run.value?.id
  try {
    const [listResult, detailResult] = await Promise.allSettled([
      api<{runs: History[]}>('runs'),
      id ? api<{run: Run}>('runs/get', {id}) : Promise.resolve(null),
    ])
    if (listResult.status === 'rejected') throw listResult.reason
    if (!disposed && version === viewVersion && !action.value) {
      history.value = listResult.value.runs
      if (id && !history.value.some(r => r.id === id)) {
        run.value = null // selected finished record left the 16-slot retention window
      } else {
        if (detailResult.status === 'rejected') throw detailResult.reason
        if (detailResult.value && run.value?.id === id) run.value = detailResult.value.run
      }
      connectionError.value = ''
    }
  } catch (cause) {
    if (!disposed && version === viewVersion) connectionError.value = `状态连接中断：${message(cause)}。后台任务不受页面连接影响，正在重新连接。`
  } finally { polling = false; schedulePoll(version === viewVersion ? 2000 : 0) }
}
async function start() {
  starting.value = true
  await operate(async () => {
    run.value = (await api<{run: Run}>('runs/start', {background:true,method:method.value,account_id:account.value,key_id:key.value,request_model:model.value,claimed_model:claimed.value,tier:tier.value})).run
    reportView.value = 'fingerprint'
    await loadHistory()
  })
  starting.value = false
  schedulePoll(0)
}
async function control(command: string) {
  if (!run.value) return
  await operate(async () => { run.value = (await api<{run: Run}>('runs/control', {id:run.value!.id,action:command,...(command === 'resume' ? {background:true} : {})})).run; await loadHistory() })
  schedulePoll(0)
}
async function openRun(id: string) { await operate(async () => { run.value = (await api<{run: Run}>('runs/get',{id})).run }) }
function visibility() { ++viewVersion; clearTimeout(pollTimer); if (document.visibilityState === 'visible') schedulePoll(0) }
onMounted(() => { void load().finally(() => schedulePoll()); document.addEventListener('visibilitychange',visibility) })
onScopeDispose(() => { disposed=true; ++viewVersion; clearTimeout(pollTimer); document.removeEventListener('visibilitychange',visibility) })
</script>

<template>
  <ZConfigProvider :locale="zhHans">
  <main class="flex min-w-0 flex-col gap-5 font-sans text-z-text">
    <div v-if="preview" class="preview-note" role="note">独立模拟预览 · 不代表真实账号的检测结果</div>
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="flex flex-wrap items-center gap-3">
        <ZSegmented
          v-model="panel"
          aria-label="功能面板切换"
          :options="[{ value: 'schedules', label: '定时巡检' }, { value: 'manual', label: '手动检测' }]"
        />
        <p class="m-0 text-z-sm text-z-text-secondary">固定账号 · 原生代理链路 · 多方法行为指纹</p>
      </div>
      <ZIconButton v-if="panel === 'manual'" text aria-label="刷新账号和历史" :disabled="loading" @click="load"><RefreshCw class="size-4" /></ZIconButton>
    </div>
    <SchedulePanel v-if="panel === 'schedules'" :catalog="bootstrap?.catalog" />
    <template v-else>
    <p v-if="connectionError" role="status" class="sample-error m-0">{{ connectionError }}</p>
    <div v-if="error" class="error-panel" role="alert"><strong>操作未完成</strong><p>{{ error }}</p><ZButton size="small" @click="error=''; run ? openRun(run.id) : load()">重新读取状态</ZButton></div>
    <div class="setup-grid">
      <ZCard>
        <template #header><div class="flex items-center gap-3"><span class="section-icon"><FlaskConical class="size-5" /></span><div><h2>新建检测</h2><p class="subtitle">使用已有账号，无需填写 API 地址或密钥</p></div></div></template>
        <template #body>
          <p v-if="loading" role="status" class="muted mb-3">正在读取宿主账号与检测基线…</p>
          <p v-else-if="bootstrap && (!bootstrap.accounts.length || !bootstrap.keys.length)" role="status" class="muted mb-3">请先在主项目启用 OpenAI 账号和测试 Key，然后刷新。</p>
          <div class="form-grid">
            <div class="field col-span-full"><label id="method-label">检测方法</label><ZSegmented v-model="method" aria-labelledby="method-label" aria-label="检测方法" :options="methodOptions" :disabled="loading || action" /></div>
            <div class="field"><label id="account-label">检测账号</label><ZSelect v-model="account" aria-labelledby="account-label" :options="accountOptions" :disabled="loading" placeholder="选择已有账号" filterable /></div>
            <div class="field"><label id="key-label">计量 Key</label><ZSelect v-model="key" aria-labelledby="key-label" :options="bootstrap?.keys.map(k=>({value:k.id,label:k.name})) ?? []" :disabled="loading" placeholder="选择用于计量的 Key" filterable /></div>
            <div class="field"><label id="model-label">请求模型</label><ZSelect v-model="model" aria-labelledby="model-label" :options="models.map(m=>({value:m,label:m}))" :loading="modelsLoading" :disabled="!key" placeholder="先选择计量 Key" filterable /></div>
            <div class="field"><label id="claimed-label">对照基线</label><ZSelect v-if="method === 'meow'" v-model="claimed" aria-labelledby="claimed-label" :options="catalog?.models.map(m=>({value:m.id,label:m.label || m.id})) ?? []" :disabled="loading" placeholder="选择要核对的模型" /><ZSelect v-else v-model="claimed" aria-labelledby="claimed-label" :options="[{value:'unified',label:`统一候选库 · ${catalog?.models.length ?? 0} 个模型`}]" disabled /></div>
            <div v-if="method === 'meow'" class="field col-span-full"><label id="tier-label">检测档位</label><ZSegmented v-model="tier" aria-labelledby="tier-label" aria-label="检测档位" :options="tierOptions" :disabled="action" /></div>
            <p v-else-if="method === 'dubias'" class="col-span-full muted text-z-sm m-0">三轮多语言数字选择 · 同时比较 {{ catalog?.family_count ?? 17 }} 个模型家族共 {{ catalog?.models.length ?? 90 }} 个候选</p>
            <p v-else class="col-span-full muted text-z-sm m-0">三轮独立数字选择 · 同时比较 GPT / Claude 家族候选</p>
          </div>
          <div class="start-row"><p class="muted text-z-xs">{{ count }} 个样本 · 最多 {{ count + Math.ceil(count/2) }} 次请求（含重试）<br>真实调用会计入所选 Key 的用量；任务串行排队，离开页面后仍在后台执行。</p><ZButton type="primary" :disabled="!canStart" :loading="starting" @click="start"><Play class="size-4" />开始检测</ZButton></div>
        </template>
      </ZCard>
      <ZCard>
        <template #header><div class="flex items-center gap-2"><Fingerprint class="size-5 text-z-text-secondary" /><h2>如何理解结果</h2></div></template>
        <template #body>
          <div class="explanation"><p>这里比较的是<span class="text-z-text font-emphasis">模型行为指纹</span>，不是智商分数，也不是模型身份认证</p><ul><li><Check class="size-4" /><span>锁定所选账号，由主服务使用其原有代理和凭据发送</span></li><li><Check class="size-4" /><span>错误、拒答和截断不算模型答错，失败后自动暂停</span></li><li><Check class="size-4" /><span>离开页面后仍在后台执行，服务重启后手动继续</span></li></ul><div class="baseline-meta"><span>检测引擎</span><strong>{{ methodText(method) }} {{ catalog?.engine_version ?? '—' }}</strong><span>基线版本</span><strong>{{ catalog?.version ?? '—' }}</strong></div><p v-if="method === 'modeltrace'" class="text-z-xs mb-0">ModelTrace v6 在冻结候选库内执行开集归因，疑似库外模型或置信度不足时自动拒绝归因，不代表真实身份认证</p><p v-else-if="method === 'dubias'" class="text-z-xs mb-0">Dubias 在冻结参考库内执行闭集排序与温度校准，不在库中的模型也会落入最接近候选，不代表真实身份认证</p><p v-else class="text-z-xs mb-0">Meow 使用 GPT 行为基线，检测不会自动调整账号、路由或额度</p></div>
          <SourceUpdates v-if="bootstrap" :sources="bootstrap.sources" />
        </template>
      </ZCard>
    </div>

    <ZCard v-if="run && run.data_error">
      <template #header><div class="flex flex-wrap items-center justify-between gap-3"><div class="flex items-center gap-2"><h2>{{ run.account_name || run.account_id }}</h2><ZTag type="warning">记录异常</ZTag></div><div class="flex gap-2"><ZIconButton text aria-label="刷新当前任务" :disabled="action" @click="openRun(run.id)"><RefreshCw class="size-4" /></ZIconButton><ZButton v-if="!finished" size="small" :disabled="action" @click="control('stop')"><Square class="size-3" />结束检测</ZButton></div></div></template>
      <template #body><p class="sample-error mt-0" role="status">{{ run.data_error }}</p><p class="muted text-z-sm mb-3">{{ formatTime(run.created_at) }} · {{ run.key_name }} · 任务 {{ run.id }}</p><AttemptTable :attempts="run.attempts" /></template>
    </ZCard>
    <ZCard v-else-if="run">
      <template #header><div class="flex flex-wrap items-center justify-between gap-3"><div><div class="flex flex-wrap items-center gap-2"><h2>{{ run.account_name }}</h2><ZTag :type="tone(run.report,run.status)">{{ runStatusText(run) }}</ZTag><ZTag>{{ methodText(run.plan.method) }}</ZTag></div><p class="subtitle">{{ run.plan.request_model }} <span class="mx-1">→</span> {{ run.plan.method === 'modeltrace' || run.plan.method === 'dubias' ? '统一候选库' : run.plan.claimed_model }} · {{ tierText[run.plan.tier] }}</p></div><div class="flex flex-wrap gap-2"><ZIconButton text aria-label="刷新当前任务" :disabled="action" @click="openRun(run.id)"><RefreshCw class="size-4" /></ZIconButton><template v-if="!finished"><ZButton v-if="enqueued" size="small" :disabled="action" @click="control('pause')"><Pause class="size-4" />当前题完成后暂停</ZButton><ZButton v-else size="small" type="primary" :disabled="action || !!run.inflight" @click="control('resume')"><Play class="size-4" />继续检测</ZButton><ZButton size="small" :disabled="action" @click="control('stop')"><Square class="size-3" />结束检测</ZButton></template></div></div></template>
      <template #body>
        <div class="progress-facts"><div><span>有效样本</span><strong>{{ valid }} <small>/ {{ run.plan.jobs.length }}</small></strong></div><div><span>尝试（含中断）</span><strong>{{ run.attempts.length }} <small>/ {{ run.plan.jobs.length + run.plan.retry_budget }}</small></strong></div><div><span>失败 / 中断</span><strong>{{ failures }}</strong></div><div><span>检测结论</span><strong class="verdict-text">{{ verdict(run.report,run.status) }}</strong></div></div>
        <progress class="sample-progress" :value="valid" :max="run.plan.jobs.length" aria-label="有效样本进度" />
        <p v-if="run.inflight" role="status" class="muted text-z-sm mt-2 mb-0">当前题目正在请求中；结束或暂停会保留本题的用量与结果。</p>
        <p v-else-if="enqueued" role="status" class="muted text-z-sm mt-2 mb-0">已加入后台队列，轮到本任务后自动执行；可以离开页面，稍后回来查看。</p>
        <p v-else-if="!finished" class="muted text-z-sm mt-2 mb-0">任务已暂停。点击“继续检测”后继续；服务或插件重启后需要手动继续。</p>
        <p v-if="lastError" class="sample-error" role="status">最近一次异常：{{ lastError }}</p>
        <div class="flex flex-wrap justify-between items-center gap-3 mt-5 mb-4"><ZSegmented v-model="reportView" aria-label="报告视图" :options="[{value:'fingerprint',label:'指纹报告'},{value:'samples',label:'请求明细'}]" /><span class="muted text-z-xs">{{ formatTime(run.updated_at) }} 更新 · {{ run.key_name }}</span></div>
        <div v-if="reportView === 'fingerprint'" class="report-grid">
          <div><p class="text-z-sm font-emphasis mt-0 mb-3">{{ traceReport ? (traceOpenSet ? '前 5 候选 · 开集归因概率' : '前 5 候选 · 库内相对概率') : dubiasReport ? (dubiasPartial ? '前 5 候选 · 部分样本排序（未校准）' : '前 5 候选 · 闭集校准置信度') : '候选相对匹配度' }} <span class="muted font-normal">（不是正确率）</span></p><template v-if="dubiasPartial"><div v-for="[name,score] in dubiasPartialCandidates" :key="name" class="candidate"><div class="flex justify-between gap-3 text-z-sm"><span class="break-all">{{ name }}</span><span class="font-mono">排名分 {{ score.toFixed(2) }}</span></div></div><p class="muted text-z-xs mt-2 mb-0">满 3 个有效样本后计算闭集校准置信度</p></template><template v-else><p v-if="!candidates.length" class="muted mb-3">{{ dubiasReport?.analysis?.decision === 'not_model' ? '序列形态未通过语言模型回答检查，未产生排名' : '还没有有效样本' }}</p><div v-for="[name,value] in candidates" :key="name" class="candidate"><div class="flex justify-between gap-3 text-z-sm"><span class="break-all">{{ name === 'other_known_external' ? '其他 / 未建模行为' : name === '__unknown_model__' ? '未知 / 库外模型' : name }}</span><span class="font-mono">{{ (value*100).toFixed(1) }}%</span></div><div class="candidate-track"><div :style="{width:`${Math.max(0,Math.min(100,value*100))}%`}" /></div><p v-if="run.report.method !== 'modeltrace' && run.report.method !== 'dubias'" class="muted text-z-xs mt-1 mb-0">判定阈值 {{ ((run.report.thresholds[name] ?? 0)*100).toFixed(1) }}%</p></div></template><div v-if="traceReport?.analysis" class="baseline-meta"><template v-for="family in traceReport.analysis.family_probabilities" :key="family.family"><span>{{ family.display_name }} 家族</span><strong>{{ (family.probability*100).toFixed(1) }}%</strong></template><template v-if="traceReport.analysis.unknown_probability != null"><span>未知 / 库外来源</span><strong>{{ (traceReport.analysis.unknown_probability*100).toFixed(1) }}%</strong></template></div><div v-else-if="dubiasFamilies.length" class="baseline-meta"><template v-for="family in dubiasFamilies" :key="family.family"><span>{{ family.display_name }} 家族</span><strong>{{ (family.probability*100).toFixed(1) }}%</strong></template></div></div>
          <div class="report-note"><ShieldCheck class="size-5 mb-3 text-z-text-secondary" /><strong>{{ verdict(run.report,run.status) }}</strong><p v-if="traceReport?.analysis?.reject_reason_zh && run.report.planned_samples > 0 && run.report.valid_samples >= run.report.planned_samples">{{ traceReport.analysis.reject_reason_zh }}</p><p v-else-if="run.report.reasons.length">{{ run.report.reasons.map(r=>reasonText[r] || r).join('，') }}</p><ul v-if="traceChecks.length" class="decision-checks"><li v-for="item in traceChecks" :key="item.label"><span>{{ item.label }}</span><span :class="item.passed ? 'decision-check-pass' : 'decision-check-fail'">{{ item.detail }}</span></li></ul><p v-if="dubiasReport?.analysis?.decision === 'scored' && dubiasReport.analysis.probability != null && dubiasReport.analysis.probability < 0.75">最高候选置信度低于 75%，模型可能不在参考库中或受参数/系统提示词影响</p><p v-if="traceReport">{{ traceReport.analysis?.decision != null ? 'ModelTrace v6 在冻结候选库内执行开集归因，未达显著优势阈值或疑似库外模型时拒绝归因；结果不是模型身份认证' : 'ModelTrace 在冻结的统一候选库内比较，库外模型也会被归到现有候选，结果不是模型身份认证' }}</p><p v-else-if="dubiasReport">Dubias 结果为参考库内的闭集排序与温度校准置信度，库外模型也会归入现有候选，结果不是模型身份认证</p><p v-else-if="!run.report.reasons.length">结果仅针对本次账号、请求模型与冻结的基线，建议同条件复测后再判断是否存在持续偏移</p><p>请求模型可能经过主项目的模型映射或中间件，报告反映这条实际链路的行为</p><p class="text-z-xs mb-1">{{ methodText(run.plan.method) }} · {{ run.plan.version }} · 冻结基线 SHA-256</p><code class="baseline-hash">{{ run.plan.hash }}</code></div>
        </div>
        <AttemptTable v-else :attempts="run.attempts" />
      </template>
    </ZCard>
    <ZCard>
      <template #header><div class="flex flex-wrap justify-between gap-3"><div><h2>任务列表</h2><p class="subtitle">保留最近 16 条记录 · 报告沿用检测时的基线，不重新评分</p></div><ZTag class="self-start">{{ history.length }} 条</ZTag></div></template>
      <template #body><ZTable :columns="historyColumns" :data="history" :loading="loading" empty-text="还没有检测记录。选择账号，开始第一次检测。"><template #result="{row}"><ZTag :type="row.data_error ? 'warning' : tone(row.report,row.status)">{{ row.data_error ? '记录异常' : row.status === 'completed' || row.status === 'stopped' ? verdict(row.report,row.status) : runStatusText(row) }}</ZTag></template><template #actions="{row}"><ZIconButton text :aria-label="`查看 ${row.account_name || row.account_id} 的检测报告`" :disabled="action" @click="openRun(row.id)"><ArrowRight class="size-4" /></ZIconButton></template></ZTable></template>
    </ZCard>
    </template>
  </main>
  </ZConfigProvider>
</template>
