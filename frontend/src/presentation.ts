import type { Method, ModelTraceReport, Report, Status } from './api'
export function methodText(method?: Method) { return method === 'dubias' ? 'Dubias' : method === 'modeltrace' ? 'ModelTrace' : 'Meow' }
export const statusText: Record<Status, string> = {ready: '等待继续', running: '检测中', paused: '已暂停', completed: '已完成', stopped: '已结束'}
export const tierText: Record<string, string> = {low: '快速检测', medium: '标准检测', high: '完整检测', fixed: '三轮检测'}
export function verdict(report: Report, status: Status) {
  if (status !== 'completed' && status !== 'stopped') return '检测尚未结束'
  if (report.method === 'modeltrace') {
    if (report.verdict === 'attributed' && report.analysis) return `更接近 ${report.analysis.accepted_model_name || report.analysis.prediction_name}`
    if (report.analysis?.decision === 'reject' && report.valid_samples >= report.planned_samples) return '未匹配（拒绝归因）'
    return '证据不足'
  }
  if (report.method === 'dubias') {
    if (report.verdict === 'attributed' && report.analysis) return `更接近 ${report.analysis.prediction_name || report.analysis.prediction}`
    if (report.analysis?.decision === 'not_model' && report.valid_samples >= report.planned_samples) return '不像语言模型回答'
    return '证据不足'
  }
  return {match: '行为与基线匹配', mismatch: '行为偏离所选基线', insufficient: '证据不足'}[report.verdict]
}
export function tone(report: Report, status: Status): 'success' | 'danger' | 'warning' | 'primary' {
  if (status !== 'completed' && status !== 'stopped') return 'primary'
  if (report.method === 'modeltrace' || report.method === 'dubias') return report.verdict === 'attributed' ? 'primary' : 'warning'
  return {match: 'success', mismatch: 'danger', insufficient: 'warning'}[report.verdict] as 'success' | 'danger' | 'warning'
}
export const reasonText: Record<string, string> = {samples_incomplete: '各题组有效样本未达到基线要求', no_valid_samples: '还没有有效样本', no_threshold: '没有候选超过判定阈值', multiple_thresholds: '候选结果存在歧义', uncalibrated: '基线校准不匹配', unknown_claimed_model: '所选基线不包含该模型', baseline_cell_missing: '基线缺少题组', samples_exceed_plan: '样本数量超过计划', outside_library_or_incompatible: '首选与未知来源的概率比未达到阈值，无法据此断定模型在库外', insufficient_margin_over_rival: '领先次优候选的优势未达到显著阈值', below_absolute_probability_floor: '最高候选绝对概率未达到归因阈值', single_model_bank: '单模型候选库无法进行成对显著性检验', attribution_rejected: '未达到显著优势归因阈值', not_model_reply: '相邻数字变化特征不像语言模型回答（如程序生成、排序或打乱序列），未给出排名和置信度', unscorable: '有效样本不足或无法完成评分'}
export function formatTime(value: number) { return new Date(value).toLocaleString('zh-CN', {hour12: false}) }

export interface DecisionCheckItem {
  label: string
  passed: boolean
  detail: string
}

function formatRatio(value?: number) {
  if (typeof value !== 'number' || !Number.isFinite(value) || value < 0) return null
  if (value >= 1000) return '> 999 倍'
  if (value > 0 && value < 0.1) return `${value.toFixed(3)} 倍`
  return value >= 100 ? `${value.toFixed(1)} 倍` : `${value.toFixed(2)} 倍`
}

function formatThresholdNumber(value?: number) {
  if (typeof value !== 'number' || !Number.isFinite(value) || value < 0) return null
  return `${Number(value.toFixed(4))}`
}

function formatCheckDetail(metric: string | null, passed: boolean) {
  const verdictLabel = passed ? '通过' : '未通过'
  return metric ? `${metric} · ${verdictLabel}` : verdictLabel
}

export function modelTraceChecks(analysis: ModelTraceReport['analysis'] | null | undefined): DecisionCheckItem[] {
  const checks = analysis?.decision_checks
  if (!checks) return []
  const thresholds = analysis.thresholds
  const topProb = typeof analysis.probability === 'number' && Number.isFinite(analysis.probability) && analysis.probability >= 0
    ? analysis.probability
    : analysis.results?.[0]?.probability
  const probText = typeof topProb === 'number' && Number.isFinite(topProb) && topProb >= 0 ? `${(topProb * 100).toFixed(1)}%` : null
  const tauText = thresholds && typeof thresholds.tau_abs === 'number' && Number.isFinite(thresholds.tau_abs) && thresholds.tau_abs >= 0
    ? `${Number((thresholds.tau_abs * 100).toFixed(4))}%`
    : null
  const rivalText = formatRatio(analysis.rival_dominance_ratio)
  const rivalMin = formatThresholdNumber(thresholds?.dom_rival)
  const unknownText = formatRatio(analysis.unknown_dominance_ratio)
  const unknownMin = formatThresholdNumber(thresholds?.dom_u)
  const items: DecisionCheckItem[] = []
  if (typeof checks.tau_abs === 'boolean') {
    items.push({
      label: '首选概率',
      passed: checks.tau_abs,
      detail: formatCheckDetail(probText && tauText ? `${probText}（需 ≥ ${tauText}）` : probText, checks.tau_abs),
    })
  }
  if (typeof checks.dom_rival === 'boolean') {
    items.push({
      label: '相对次选优势',
      passed: checks.dom_rival,
      detail: formatCheckDetail(rivalText && rivalMin ? `${rivalText}（需 ≥ ${rivalMin} 倍）` : rivalText, checks.dom_rival),
    })
  }
  if (typeof checks.dom_u === 'boolean') {
    items.push({
      label: '相对未知来源',
      passed: checks.dom_u,
      detail: formatCheckDetail(unknownText && unknownMin ? `${unknownText}（需 ≥ ${unknownMin} 倍）` : unknownText, checks.dom_u),
    })
  }
  return items
}

export function runStatusText(run: {status: Status; background?: boolean; queued_at?: number | null}) {
  return run.status === 'ready' && run.background && run.queued_at != null ? '排队中' : statusText[run.status]
}
