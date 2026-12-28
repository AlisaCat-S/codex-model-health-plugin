import { applyTheme, createTheme } from '@codex-proxy/ui/theme'
import type { ActiveCheckSummary, Catalog, CheckLogRecord, DubiasReport, MethodCatalog, ModelTraceReport, Report, Run, History, SchedulePolicy, UpstreamSource } from './api'
import { accountDisplayName } from './accountDisplay'

const params = new URLSearchParams(location.search)
const sources: UpstreamSource[] = [
  {method:'meow',label:'Meow',url:'https://github.com/chen-006/meow-llm-detector',bundled_commit:'dc608d5c097abf96575d5b34f49952ddbd27c281'},
  {method:'modeltrace',label:'ModelTrace',url:'https://github.com/xqy2006/ModelTrace',bundled_commit:'9dfc8ae9e6a162b5a7f27e088bf7db7e2ecca6ab'},
  {method:'dubias',label:'Dubias',url:'https://github.com/Ikaleio/dubias',bundled_commit:'faad7e4c3a79715b81864e075ca0a0aa17c3681a'},
]
const catalog: MethodCatalog = {method:'meow',label:'Meow',engine_version:'4.5.4',id:'meow-gpt-other-cap98',version:'4.5.3-predictive.2',hash:'00846ce198b9366fadbabc0bb4b9c5f002ec84dc49a27cba3d8f9b33218fac3c',models:[{id:'gpt-6-astra'},{id:'gpt-5.6-sol'}],tiers:[{id:'low',count:36},{id:'medium',count:72},{id:'high',count:108}]}
const trace: MethodCatalog = {method:'modeltrace',label:'ModelTrace',engine_version:'9dfc8ae',id:'modeltrace-unified',version:'9dfc8ae',hash:'8d5484b9e67df606d9bf00e59525be43c03386760176a13c42d92d37f723334a',family_count:2,tiers:[{id:'fixed',count:3}],models:['gpt-5.4','gpt-5.5','gpt-5.6-sol','gpt-5.6-terra','gpt-5.6-luna','gpt-6-astra','gpt-6-sol','gpt-6-luna','gpt-6.1-sol','gpt-6.1-terra','gpt-6.2-astra','gpt-6.2-sol','gpt-6.3-astra','claude-haiku-4-5-20251001','claude-sonnet-4-6','claude-sonnet-5','claude-opus-4-6','claude-opus-4-7','claude-opus-4-8','claude-opus-5','claude-opus-5-5','claude-sonnet-5-5','claude-haiku-5-5'].map(id=>({id}))}
const dubiasCatalog: MethodCatalog = {method:'dubias',label:'Dubias',engine_version:'faad7e4',id:'dubias-shared-v2',version:'2026-12-27',hash:'687a5804fc184ea7f714825363e85f2e4a94cd57f0d0d59c41dcc11ecf275512',family_count:17,tiers:[{id:'fixed',count:3}],models:Array.from({length:90},(_,i)=>({id:i===0?'gpt-6-astra':`preview-model-${i}`,label:i===0?'gpt-6-astra/6.1-sol':`preview-model-${i}`}))}
const methods: Catalog = {methods:[catalog,trace,dubiasCatalog]}
const previewAccounts = [
  {id:'demo-a',name:'OPENAI账号',email:'primary@example.com',plan:'pro'},
  {id:'demo-b',name:'OPENAI账号',email:'backup@example.com',plan:'plus'},
  {id:'demo-c',name:'无邮箱账号',email:'   ',plan:'free'},
]
function traceReport(valid: number, reject = false): ModelTraceReport {
  if (!valid) return {method:'modeltrace',verdict:'insufficient',valid_samples:0,planned_samples:3,reasons:['no_valid_samples'],analysis:null}
  if (reject) {
    return {method:'modeltrace',verdict:'insufficient',valid_samples:valid,planned_samples:3,reasons:valid===3?['outside_library_or_incompatible']:['samples_incomplete'],analysis:{prediction_name:'gpt-6.2-sol',family_prediction_name:'GPT',decision:'reject',accepted_model:null,accepted_model_name:'拒绝归因（未达显著优势阈值）',reject_reason:'outside_library_or_incompatible',reject_reason_zh:'首选与未知来源的概率比约为 0.002 倍，未达到 1.4 倍。无法据此断定模型在库外',probability:.002,rival_dominance_ratio:2.5,unknown_dominance_ratio:.002,decision_checks:{tau_abs:false,dom_rival:true,dom_u:false},thresholds:{tau_abs:.46,dom_rival:1.65,dom_u:1.4},unknown_probability:.996,known_total_probability:.004,results:['gpt-6.2-sol','gpt-6-astra','gpt-6-sol','claude-opus-5','gpt-5.5'].map((model,i)=>({model,display_name:model,probability:[.002,.0008,.0005,.0004,.0003][i]!})),family_probabilities:[{family:'gpt',display_name:'GPT',probability:.0035},{family:'claude',display_name:'Claude',probability:.0005}]}}
  }
  return {method:'modeltrace',verdict:valid===3?'attributed':'insufficient',valid_samples:valid,planned_samples:3,reasons:valid===3?[]:['samples_incomplete'],analysis:{prediction_name:'gpt-6-astra',family_prediction_name:'GPT',decision:'accept',accepted_model:'gpt-6-astra',accepted_model_name:'gpt-6-astra',reject_reason:null,reject_reason_zh:null,probability:.84,rival_dominance_ratio:10.5,unknown_dominance_ratio:210,decision_checks:{tau_abs:true,dom_rival:true,dom_u:true},thresholds:{tau_abs:.46,dom_rival:1.65,dom_u:1.4},unknown_probability:.004,known_total_probability:.996,results:['gpt-6-astra','gpt-6-sol','gpt-5.6-sol','claude-opus-5','gpt-5.5'].map((model,i)=>({model,display_name:model,probability:[.84,.08,.03,.025,.021][i]!})),family_probabilities:[{family:'gpt',display_name:'GPT',probability:.971},{family:'claude',display_name:'Claude',probability:.025}]}}
}
function dubiasReport(valid: number, notModel = false): DubiasReport {
  if (!valid) return {method:'dubias',verdict:'insufficient',valid_samples:0,planned_samples:3,reasons:['no_valid_samples'],family_probabilities:[],analysis:null}
  if (notModel) {
    return {method:'dubias',verdict:'insufficient',valid_samples:valid,planned_samples:3,reasons:valid===3?['not_model_reply']:['not_model_reply','samples_incomplete'],family_probabilities:[],analysis:{decision:'not_model',prediction:'',prediction_name:'Not a model reply',family_prediction:'',family_prediction_name:'',ranking_score:null,probability:null,probability_status:'unavailable',probability_scope:null,used_outputs:valid,results:[],evidence:{insufficient:true,label:'Not like a language model reply',reason:'Consecutive numbers change differently from the language-model replies in the reference bank.',method:'sequence-shape'}}}
  }
  const top = [
    {model:'gpt-6-astra',display_name:'gpt-6-astra/6.1-sol',family:'gpt',family_name:'GPT',score:3.82,probability:.91},
    {model:'gpt-6.2-astra',display_name:'gpt-6.2-astra',family:'gpt',family_name:'GPT',score:2.94,probability:.05},
    {model:'gpt-6.3-astra',display_name:'gpt-6.3-astra',family:'gpt',family_name:'GPT',score:2.41,probability:.02},
    {model:'gpt-6-sol',display_name:'gpt-6-sol',family:'gpt',family_name:'GPT',score:1.95,probability:.012},
    {model:'claude-opus-5',display_name:'claude-opus-5',family:'claude',family_name:'Claude',score:1.4,probability:.008},
  ]
  if (valid < 3) {
    return {method:'dubias',verdict:'insufficient',valid_samples:valid,planned_samples:3,reasons:['samples_incomplete'],family_probabilities:[],analysis:{decision:'partial',prediction:'gpt-6-astra',prediction_name:'gpt-6-astra/6.1-sol',family_prediction:'gpt',family_prediction_name:'GPT',ranking_score:3.82,probability:null,probability_status:'unavailable',probability_scope:null,used_outputs:valid,results:top.map(r=>({...r,probability:null})),evidence:{insufficient:true,label:'Partial sample ranking',reason:'Confidence requires three valid samples.',method:'partial-sample-ranking'}}}
  }
  return {method:'dubias',verdict:'attributed',valid_samples:3,planned_samples:3,reasons:[],family_probabilities:[{family:'gpt',display_name:'GPT',probability:.992},{family:'claude',display_name:'Claude',probability:.008}],analysis:{decision:'scored',prediction:'gpt-6-astra',prediction_name:'gpt-6-astra/6.1-sol',family_prediction:'gpt',family_prediction_name:'GPT',ranking_score:3.82,probability:.91,probability_status:'reference_calibrated',probability_scope:'reference-closed-set',used_outputs:3,results:top,evidence:{insufficient:true,label:'Calibrated ranking',reason:'Confidence is a closed-set probability within the reference bank.',method:'reference-calibrated-ranking'}}}
}
function report(valid: number, total: number): Report { return {verdict:valid >= total*.6 ? 'match' : 'insufficient',model:valid>=total*.6 ? 'gpt-6-astra':null,valid_samples:valid,planned_samples:total,matches:{'gpt-6-astra':valid ? .987 : .333,'gpt-5.6-sol':valid ? .011 : .333,'other_known_external':valid ? .002 : .334},thresholds:{'gpt-6-astra':.92,'gpt-5.6-sol':.94,'other_known_external':.98},reasons:valid>=total*.6?[]:['samples_incomplete'],quality_status:valid>=total*.6?'sufficient':'insufficient_valid_samples'} }
function example(id: string, total = 36): Run {return {id,created_at:Date.now()-3600000,updated_at:Date.now()-3500000,account_id:'demo-a',account_name:'主账号 A · 固定代理',key_name:'模型体检专用',status:'completed',inflight:null,plan:{engine_version:'4.5.4',id:catalog.id,version:catalog.version,hash:catalog.hash,tier:'low',claimed_model:'gpt-6-astra',request_model:'gpt-6-astra',jobs:Array.from({length:total},(_,i)=>({job_id:`probe-${i%6}:${Math.floor(i/6)}`})),retry_budget:Math.ceil(total/2)},attempts:Array.from({length:total},(_,i)=>({job_id:`probe-${i%6}:${Math.floor(i/6)}`,status:'ok',category:'cat',answer:'cat',request_id:`preview-request-${i+1}`})),report:report(total,total)}}
function summary(r: Run): History {return {id:r.id,method:r.plan.method,created_at:r.created_at,account_name:r.account_name,account_id:r.account_id,key_name:r.key_name,request_model:r.plan.request_model,claimed_model:r.plan.claimed_model,tier:r.plan.tier,baseline_hash:r.plan.hash,status:r.status,attempts:r.attempts.length,planned:r.plan.jobs.length,report:r.report,background:r.background,queued_at:r.queued_at,task_error:r.task_error}}

export function installPreview() {
  applyTheme(document.documentElement,createTheme({scheme:params.get('theme') === 'dark' ? 'dark' : 'light'}))
  document.body.style.background='var(--z-color-bg-layout)'
  document.body.style.padding='24px'
  const runs: Run[] = params.get('scenario') === 'empty' ? [] : [example('0-1')]
  let retentionDays = 60
  let maxConcurrency = params.get('scenario') === 'concurrent' ? 3 : 1
  const previewAccountStates = [
    { id: 'demo-a', name: 'OPENAI账号', email: 'primary@example.com', display_name: 'primary@example.com', plan: 'pro', enabled: true, group_ids: ['grp-monthly'] },
    { id: 'demo-b', name: 'OPENAI账号', email: 'backup@example.com', display_name: 'backup@example.com', plan: 'plus', enabled: false, group_ids: ['grp-monthly'] },
    { id: 'demo-c', name: '无邮箱账号', email: '   ', display_name: '无邮箱账号', plan: 'free', enabled: true, group_ids: ['grp-stable'] },
    ...Array.from({ length: 40 }, (_, i) => ({
      id: `demo-pool-${i + 1}`,
      name: `号池账号 ${i + 1}`,
      email: `pool-${i + 1}@example.com`,
      display_name: `pool-${i + 1}@example.com`,
      plan: 'plus',
      enabled: true,
      group_ids: ['grp-large'],
    })),
  ]
  const previewGroups = [
    { id: 'grp-monthly', name: '月抛账号分组', color: '#FF8800FF', enabled: true },
    { id: 'grp-stable', name: '主力账号分组', color: '#00AA88FF', enabled: true },
    { id: 'grp-large', name: '大号池分组（40 号）', color: '#4477FFFF', enabled: true },
  ]
  const previewLogs: CheckLogRecord[] = params.get('scenario') === 'empty' ? [] : [
    {
      id: 'log-preview-1',
      policy_id: 'pol-preview-1',
      policy_name: '月抛账号分组定时巡检',
      target_type: 'group',
      group_id: 'grp-monthly',
      group_name: '月抛账号分组',
      account_id: 'demo-b',
      account_name: 'backup@example.com',
      key_id: 'demo-k',
      key_name: '模型体检专用',
      method: 'dubias',
      request_model: 'gpt-6-astra',
      claimed_model: 'unified',
      expected_model: 'gpt-6-astra',
      tier: 'fixed',
      baseline_version: '2026-12-27',
      baseline_hash: dubiasCatalog.hash,
      started_at: Date.now() - 1800_000,
      finished_at: Date.now() - 1785_000,
      decision: 'degraded',
      decision_reason: 'Dubias 判定输出不像语言模型回答（序列形态异常），不符合预期模型 gpt-6-astra；已在项目中自动禁用该账号，等待人工恢复',
      action_taken: 'disabled',
      disable_error: null,
      top_model: null,
      top_model_name: null,
      top_probability: null,
      verdict: '不像语言模型回答',
      valid_samples: 3,
      planned_samples: 3,
      attempts_count: 3,
      failed_attempts: 0,
      report: dubiasReport(3, true),
      attempts: [1, 2, 3].map(i => ({ job_id: `dubias-${i}`, status: 'ok', answer: '1, 2, 3, 4, 5, 6, 7…', answer_truncated: true, request_id: `preview-sched-${i}` })),
    },
    {
      id: 'log-preview-2',
      policy_id: 'pol-preview-1',
      policy_name: '月抛账号分组定时巡检',
      target_type: 'group',
      group_id: 'grp-monthly',
      group_name: '月抛账号分组',
      account_id: 'demo-a',
      account_name: 'primary@example.com',
      key_id: 'demo-k',
      key_name: '模型体检专用',
      method: 'dubias',
      request_model: 'gpt-6-astra',
      claimed_model: 'unified',
      expected_model: 'gpt-6-astra',
      tier: 'fixed',
      baseline_version: '2026-12-27',
      baseline_hash: dubiasCatalog.hash,
      started_at: Date.now() - 5400_000,
      finished_at: Date.now() - 5380_000,
      decision: 'pass',
      decision_reason: 'Dubias 归因一致，第一候选为 gpt-6-astra/6.1-sol（91.0%）',
      action_taken: 'none',
      disable_error: null,
      top_model: 'gpt-6-astra',
      top_model_name: 'gpt-6-astra/6.1-sol',
      top_probability: 0.91,
      verdict: '更接近 gpt-6-astra/6.1-sol',
      valid_samples: 3,
      planned_samples: 3,
      attempts_count: 3,
      failed_attempts: 0,
      report: dubiasReport(3, false),
      attempts: [1, 2, 3].map(i => ({ job_id: `dubias-${i}`, status: 'ok', answer: '147, 23, 311, 88…', answer_truncated: true, request_id: `preview-ok-${i}` })),
    },
  ]
  let previewActiveChecks: ActiveCheckSummary[] = params.get('scenario') === 'concurrent' ? [
    {
      slot: 0,
      policy_id: 'pol-preview-1',
      policy_name: '月抛账号分组定时巡检',
      account_id: 'demo-a',
      account_name: 'primary@example.com',
      method: 'dubias',
      request_model: 'gpt-6-astra',
      expected_model: 'gpt-6-astra',
      started_at: Date.now() - 42_000,
      attempts: 1,
      valid_samples: 1,
      failed_attempts: 0,
      inflight: 'dubias-2',
      planned: 3,
      live_ranking: {
        mode: 'score',
        note: '部分样本实时排序分（满 3 个有效样本后计算闭集校准概率）',
        candidates: [
          { model: 'gpt-6-astra', display_name: 'gpt-6-astra/6.1-sol', probability: null, score: 3.82 },
          { model: 'gpt-6.2-astra', display_name: 'gpt-6.2-astra', probability: null, score: 2.94 },
        ],
      },
    },
    {
      slot: 1,
      policy_id: 'pol-preview-1',
      policy_name: '月抛账号分组定时巡检',
      account_id: 'demo-c',
      account_name: '无邮箱账号',
      method: 'modeltrace',
      request_model: 'gpt-6-astra',
      expected_model: 'gpt-6-astra',
      started_at: Date.now() - 18_000,
      attempts: 1,
      valid_samples: 1,
      failed_attempts: 0,
      inflight: 'trace-2',
      planned: 3,
      live_ranking: {
        mode: 'probability',
        note: '基于已完成有效样本的实时归因排名（满 3 样本后得出最终结论）',
        candidates: [
          { model: 'gpt-6-astra', display_name: 'gpt-6-astra', probability: 0.78, score: null },
          { model: 'gpt-6-sol', display_name: 'gpt-6-sol', probability: 0.14, score: null },
        ],
      },
    },
  ] : params.get('scenario') === 'active-check' ? [{
    slot: 0,
    policy_id: 'pol-preview-1',
    policy_name: '月抛账号分组定时巡检',
    account_id: 'demo-a',
    account_name: 'primary@example.com',
    method: 'dubias',
    request_model: 'gpt-6-astra',
    expected_model: 'gpt-6-astra',
    started_at: Date.now() - 18_000,
    attempts: 1,
    valid_samples: 1,
    failed_attempts: 0,
    inflight: 'dubias-2',
    planned: 3,
    live_ranking: {
      mode: 'score',
      note: '部分样本实时排序分（满 3 个有效样本后计算闭集校准概率）',
      candidates: [
        { model: 'gpt-6-astra', display_name: 'gpt-6-astra/6.1-sol', probability: null, score: 3.82 },
        { model: 'gpt-6.2-astra', display_name: 'gpt-6.2-astra', probability: null, score: 2.94 },
        { model: 'gpt-6.3-astra', display_name: 'gpt-6.3-astra', probability: null, score: 2.41 },
        { model: 'gpt-6-sol', display_name: 'gpt-6-sol', probability: null, score: 1.95 },
        { model: 'claude-opus-5', display_name: 'claude-opus-5', probability: null, score: 1.40 },
      ],
    },
  }] : []
  const previewPolicies: SchedulePolicy[] = params.get('scenario') === 'empty' ? [] : [
    {
      id: 'pol-preview-1',
      name: '月抛账号分组定时巡检',
      enabled: true,
      target_type: 'group',
      target_id: 'grp-monthly',
      target_name: '月抛账号分组',
      target_missing: false,
      method: 'dubias',
      key_id: 'demo-k',
      key_name: '模型体检专用',
      request_model: 'gpt-6-astra',
      claimed_model: 'unified',
      expected_model: 'gpt-6-astra',
      tier: 'fixed',
      schedule: { mode: 'window_interval', interval_min_hours: 4, interval_max_hours: 6, window_start_minute: 540, window_end_minute: 1380, timezone_offset_minutes: 480, jitter_minutes: 15 },
      cloned_from_policy_id: null,
      cloned_from_policy_name: null,
      created_at: Date.now() - 86400_000,
      updated_at: Date.now() - 1785_000,
      member_count: 2,
      enabled_member_count: 1,
      disabled_member_count: 1,
      problem_count: 1,
      next_run_at_ms: Date.now() + 9731_000,
      accounts: [
        { account_id: 'demo-b', account_name: 'backup@example.com', currently_enabled: false, next_run_at_ms: Date.now() + 14823_000, last_run_at_ms: Date.now() - 1785_000, last_decision: 'degraded', last_action_taken: 'disabled', last_log_id: 'log-preview-1', last_verdict: '不像语言模型回答', last_top_model: null, last_top_probability: null, last_reason: 'Dubias 判定输出不像语言模型回答，已自动禁用', auto_disabled: true, auto_disabled_at_ms: Date.now() - 1785_000 },
        { account_id: 'demo-a', account_name: 'primary@example.com', currently_enabled: true, next_run_at_ms: Date.now() + 9731_000, last_run_at_ms: Date.now() - 5380_000, last_decision: 'pass', last_action_taken: 'none', last_log_id: 'log-preview-2', last_verdict: '更接近 gpt-6-astra/6.1-sol', last_top_model: 'gpt-6-astra', last_top_probability: 0.91, last_reason: 'Dubias 归因一致', auto_disabled: false, auto_disabled_at_ms: null },
      ],
    },
  ]
  function previewStorage() {
    const runsBytes = new TextEncoder().encode(JSON.stringify(runs)).length
    const schedBytes = new TextEncoder().encode(JSON.stringify(previewPolicies)).length
    const logsBytes = new TextEncoder().encode(JSON.stringify(previewLogs)).length
    return { runs_bytes: runsBytes, runs_records: runs.length, runs_limit_bytes: 4194304, schedules_bytes: schedBytes, schedules_records: previewPolicies.length + 1, schedules_limit_bytes: 4194304, logs_bytes: logsBytes, logs_records: previewLogs.length, logs_limit_bytes: 16777216, total_bytes: runsBytes + schedBytes + logsBytes, total_records: runs.length + previewPolicies.length + previewLogs.length, total_limit_bytes: 25165824, retention_days: retentionDays }
  }
  function refreshPreviewPolicies() {
    for (const p of previewPolicies) {
      for (const a of p.accounts) {
        const live = previewAccountStates.find(x => x.id === a.account_id)
        a.currently_enabled = live?.enabled ?? false
      }
      p.member_count = p.accounts.length
      p.enabled_member_count = p.accounts.filter(a => a.currently_enabled).length
      p.disabled_member_count = p.accounts.filter(a => !a.currently_enabled).length
      p.problem_count = p.accounts.filter(a => a.auto_disabled || a.last_decision === 'degraded' || a.last_action_taken === 'disable_failed').length
      p.clone_count = previewPolicies.filter(other => other.cloned_from_policy_id === p.id).length
    }
  }
  let draining = false
  async function sample(r: Run) {
    const job = r.plan.jobs.find(j=>!r.attempts.some(a=>a.job_id===j.job_id)) ?? r.plan.jobs.find(j=>!r.attempts.some(a=>a.job_id===j.job_id && a.status==='ok'))
    if (!job) { r.status='completed'; r.queued_at=null; return }
    const i=r.attempts.length
    r.status='running'; r.inflight=job.job_id
    r.attempts.push({job_id:job.job_id,status:'pending'})
    await new Promise(resolve=>setTimeout(resolve,700))
    const numeric=r.plan.method==='modeltrace' || r.plan.method==='dubias'
    const failed=numeric && params.get('scenario')==='short-answer' && i===0
    r.attempts[i]={job_id:job.job_id,status:failed?'error':'ok',error:failed?'insufficient_numbers':null,answer:numeric?'147, 23, 311, 88, 204, 17, 265, 134…':'cat',answer_truncated:numeric,request_id:`preview-request-${i+1}`}
    r.inflight=null
    const valid=r.attempts.filter(a=>a.status==='ok').length
    r.report=r.plan.method==='dubias'?dubiasReport(valid, params.get('scenario')==='not-model'):r.plan.method==='modeltrace'?traceReport(valid, params.get('scenario')==='reject'):report(valid,r.plan.jobs.length); r.updated_at=Date.now()
    if (r.queued_at != null) {
      r.status=failed?'paused':valid===r.plan.jobs.length?'completed':'ready'
      if (r.status!=='ready') r.queued_at=null
    }
  }
  async function drain() {
    if (draining) return
    draining=true
    try {
      while (true) {
        const next=runs.filter(r=>r.queued_at!=null && r.status==='ready').sort((a,b)=>a.queued_at!-b.queued_at!)[0]
        if (!next) break
        await sample(next)
      }
    } finally { draining=false }
  }
  window.codexProxyPlugin = {version:2,async request(input) {
    await new Promise(resolve => setTimeout(resolve,params.get('scenario') === 'loading' ? 12000 : 80))
    const data = input.body ? JSON.parse(input.body) : {}
    const respond=(value: unknown,status=200)=>({status,contentType:'application/json',body:new TextEncoder().encode(JSON.stringify(value)).buffer})
    if (params.get('scenario') === 'error') return respond({message:'模拟：宿主账号目录读取失败，请重试'},503)
    if (input.path === 'api/bootstrap') return respond({catalog:methods,sources,accounts:params.get('scenario')==='empty'?[]:previewAccounts,keys:[{id:'demo-k',name:'模型体检专用',enabled:true}]})
    if (input.path === 'api/upstreams/check') {
      const source = sources.find(s=>s.method===data.method)!
      const scenario = params.get('updates')
      if (scenario === 'slow') await new Promise(resolve=>setTimeout(resolve,2000))
      if (scenario === 'error' && source.method === 'meow') return respond({message:'GitHub 暂时拒绝检查（HTTP 403，可能触发限流），请稍后重试'},502)
      const status = scenario === 'ahead' || scenario === 'behind' || scenario === 'diverged' ? scenario : 'identical'
      const latest = status === 'identical' ? source.bundled_commit : 'a'.repeat(40)
      return respond({check:{method:source.method,status,checked_at:Date.now(),latest_commit:latest,ahead_by:status==='ahead'||status==='diverged'?2:0,behind_by:status==='behind'||status==='diverged'?1:0,compare_url:`${source.url}/compare/${source.bundled_commit}...${latest}`}})
    }
    if (input.path === 'api/models') return respond({models:['gpt-6-astra','gpt-5.6-sol']})
    if (input.path === 'api/schedules/overview') {
      refreshPreviewPolicies()
      const groups = previewGroups.map(g => {
        const members = previewAccountStates.filter(a => a.group_ids.includes(g.id))
        return { ...g, account_count: members.length, enabled_account_count: members.filter(a => a.enabled).length }
      })
      const problem_accounts = previewPolicies.flatMap(p => p.accounts.filter(a => a.auto_disabled || a.last_decision === 'degraded' || a.last_action_taken === 'disable_failed').map(a => ({
        policy_id: p.id, policy_name: p.name, target_type: p.target_type, group_id: p.target_type === 'group' ? p.target_id : null, group_name: p.target_type === 'group' ? p.target_name : null,
        account_id: a.account_id, account_name: a.account_name, currently_enabled: a.currently_enabled, auto_disabled: a.auto_disabled, auto_disabled_at_ms: a.auto_disabled_at_ms,
        last_run_at_ms: a.last_run_at_ms, last_decision: a.last_decision, last_action_taken: a.last_action_taken ?? null, last_verdict: a.last_verdict, last_top_model: a.last_top_model, last_top_probability: a.last_top_probability, last_reason: a.last_reason, last_log_id: a.last_log_id,
        method: p.method, request_model: p.request_model, expected_model: p.expected_model,
      })))
      let totalEnabled = 0
      let totalLoad = 0
      let maxReq = 1
      let overloaded = 0
      for (const p of previewPolicies) {
        const est = p.method === 'meow' ? (p.tier === 'high' ? 540 : p.tier === 'medium' ? 360 : 180) : 90
        const slot = Math.ceil((est * 5) / 4)
        const budget = Math.max(60, p.schedule.interval_min_hours * 3600)
        const singleMax = Math.floor(budget / slot)
        const curMax = Math.floor((budget * maxConcurrency) / slot)
        const req = p.enabled_member_count <= 0 ? 1 : Math.max(1, Math.ceil((p.enabled_member_count * slot) / budget))
        const insufficient = p.enabled_member_count > curMax
        const rec = Math.min(12, req)
        p.capacity = {
          enabled_accounts: p.enabled_member_count,
          estimated_check_secs: est,
          effective_slot_secs: slot,
          cycle_budget_secs: budget,
          single_concurrency_max_accounts: singleMax,
          current_concurrency_max_accounts: curMax,
          configured_concurrency: maxConcurrency,
          required_concurrency: req,
          recommended_concurrency: rec,
          exceeds_single_concurrency: p.enabled_member_count > singleMax,
          insufficient_concurrency: insufficient,
          exceeds_max_concurrency: req > 12,
          warning: insufficient ? `当前策略有 ${p.enabled_member_count} 个启用账号，建议将并发数调至至少 ${rec}（启动时刻仍会自动错开）。` : null,
        }
        if (p.enabled && !p.target_missing) {
          totalEnabled += p.enabled_member_count
          totalLoad += (p.enabled_member_count * slot) / budget
          maxReq = Math.max(maxReq, req)
          if (insufficient) overloaded++
        }
      }
      const globalReq = Math.max(1, maxReq, Math.ceil(totalLoad))
      const globalRec = Math.min(12, globalReq)
      const globalInsuff = globalReq > maxConcurrency || overloaded > 0
      const capacity_summary = {
        configured_concurrency: maxConcurrency,
        max_concurrency_limit: 12,
        active_count: previewActiveChecks.length,
        total_enabled_accounts: totalEnabled,
        required_concurrency: globalReq,
        recommended_concurrency: globalRec,
        insufficient_concurrency: globalInsuff,
        exceeds_max_concurrency: globalReq > 12,
        overloaded_policy_count: overloaded,
        warning: globalInsuff ? `当前并发数（${maxConcurrency}）不足以按周期覆盖全部 ${totalEnabled} 个启用账号，建议调至至少 ${globalRec} 并发；多并发下启动时刻仍会自动错开。` : null,
      }
      return respond({
        settings: { retention_days: retentionDays, max_concurrency: maxConcurrency, max_concurrency_limit: 12 },
        storage: previewStorage(),
        groups,
        accounts: previewAccountStates,
        keys: [{ id: 'demo-k', name: '模型体检专用', enabled: true }],
        policies: previewPolicies,
        active_check: previewActiveChecks[0] ?? null,
        active_checks: previewActiveChecks,
        capacity_summary,
        problem_accounts,
      })
    }
    if (input.path === 'api/schedules/create' || input.path === 'api/schedules/update') {
      const targetName = data.target_type === 'group' ? (previewGroups.find(g => g.id === data.target_id)?.name ?? data.target_id) : (previewAccountStates.find(a => a.id === data.target_id)?.display_name ?? data.target_id)
      const members = data.target_type === 'group' ? previewAccountStates.filter(a => a.group_ids.includes(data.target_id)) : previewAccountStates.filter(a => a.id === data.target_id)
      const now = Date.now()
      const policy: SchedulePolicy = {
        id: data.id || `pol-preview-${now}`, name: data.name, enabled: data.enabled ?? true, target_type: data.target_type, target_id: data.target_id, target_name: targetName, target_missing: false,
        method: data.method, key_id: data.key_id, key_name: '模型体检专用', request_model: data.request_model, claimed_model: data.claimed_model || 'unified', expected_model: data.expected_model, tier: data.tier || 'fixed',
        schedule: data.schedule, cloned_from_policy_id: null, cloned_from_policy_name: null, created_at: now, updated_at: now,
        member_count: members.length, enabled_member_count: members.filter(m => m.enabled).length, disabled_member_count: members.filter(m => !m.enabled).length, problem_count: 0, next_run_at_ms: now + 371_000,
        accounts: members.map((m, i) => ({ account_id: m.id, account_name: m.display_name, currently_enabled: m.enabled, next_run_at_ms: now + (120 + i * 73) * 1000, last_action_taken: null, auto_disabled: false })),
      }
      const idx = previewPolicies.findIndex(p => p.id === policy.id)
      if (idx >= 0) previewPolicies[idx] = policy; else previewPolicies.unshift(policy)
      return respond({ policy, storage: previewStorage() })
    }
    if (input.path === 'api/schedules/duplicate') {
      const orig = previewPolicies.find(p => p.id === data.id)
      if (!orig) return respond({ message: '模拟策略不存在' }, 404)
      const now = Date.now()
      const freshAccounts = orig.accounts.map((a, i) => ({
        account_id: a.account_id,
        account_name: a.account_name,
        currently_enabled: a.currently_enabled,
        next_run_at_ms: now + (120 + i * 73) * 1000,
        last_run_at_ms: null,
        last_decision: null,
        last_action_taken: null,
        last_log_id: null,
        last_verdict: null,
        last_top_model: null,
        last_top_probability: null,
        last_reason: null,
        auto_disabled: false,
        auto_disabled_at_ms: null,
      }))
      const cloned: SchedulePolicy = {
        ...structuredClone(orig),
        id: `pol-preview-${now}`,
        name: data.name || `${orig.name}（副本）`,
        cloned_from_policy_id: orig.id,
        cloned_from_policy_name: orig.name,
        clone_count: 0,
        problem_count: 0,
        created_at: now,
        updated_at: now,
        accounts: freshAccounts,
      }
      previewPolicies.unshift(cloned)
      refreshPreviewPolicies()
      return respond({ policy: cloned, storage: previewStorage() })
    }
    if (input.path === 'api/schedules/toggle') {
      const p = previewPolicies.find(x => x.id === data.id)
      if (!p) return respond({ message: '模拟策略不存在' }, 404)
      p.enabled = !!data.enabled
      return respond({ policy: p })
    }
    if (input.path === 'api/schedules/trigger') {
      const p = previewPolicies.find(x => x.id === data.id)
      const now = Date.now()
      let triggered = 1
      let staggered = false
      if (p) {
        const targets = data.account_id
          ? p.accounts.filter(a => a.account_id === data.account_id && a.currently_enabled)
          : p.accounts.filter(a => a.currently_enabled)
        triggered = Math.max(1, targets.length)
        staggered = targets.length > 1
        targets.forEach((acct, idx) => {
          acct.next_run_at_ms = idx === 0 ? now : now + idx * 215_000
        })
        if (targets[0]) {
          previewActiveChecks = [{
            slot: 0,
            policy_id: p.id,
            policy_name: p.name,
            account_id: targets[0].account_id,
            account_name: targets[0].account_name,
            method: p.method,
            request_model: p.request_model,
            expected_model: p.expected_model,
            started_at: now,
            attempts: 1,
            valid_samples: 1,
            failed_attempts: 0,
            inflight: `${p.method}-2`,
            planned: p.method === 'meow' ? 36 : 3,
            live_ranking: {
              mode: p.method === 'dubias' ? 'score' : 'probability',
              note: p.method === 'dubias'
                ? '部分样本实时排序分（满 3 个有效样本后计算闭集校准概率）'
                : '基于已完成有效样本的实时归因排名（非最终结论）',
              candidates: p.method === 'dubias'
                ? [
                    { model: 'gpt-6-astra', display_name: 'gpt-6-astra/6.1-sol', probability: null, score: 3.82 },
                    { model: 'gpt-6.2-astra', display_name: 'gpt-6.2-astra', probability: null, score: 2.94 },
                    { model: 'gpt-6-sol', display_name: 'gpt-6-sol', probability: null, score: 1.95 },
                  ]
                : [
                    { model: 'gpt-6-astra', display_name: 'gpt-6-astra', probability: 0.72, score: null },
                    { model: 'gpt-6-sol', display_name: 'gpt-6-sol', probability: 0.18, score: null },
                    { model: 'gpt-5.6-sol', display_name: 'gpt-5.6-sol', probability: 0.08, score: null },
                  ],
            },
          }]
        }
      }
      return respond({ triggered, staggered, policy_id: data.id })
    }
    if (input.path === 'api/schedules/delete') {
      const idx = previewPolicies.findIndex(p => p.id === data.id)
      if (idx >= 0) previewPolicies.splice(idx, 1)
      let removed = 0
      for (let i = previewLogs.length - 1; i >= 0; i--) {
        if (previewLogs[i]!.policy_id === data.id) { previewLogs.splice(i, 1); removed++ }
      }
      return respond({ deleted: true, policy_id: data.id, deleted_logs: removed, storage: previewStorage() })
    }
    if (input.path === 'api/schedules/settings') {
      if (data.retention_days != null) retentionDays = Number(data.retention_days) || 60
      if (data.max_concurrency != null) maxConcurrency = Math.max(1, Math.min(12, Number(data.max_concurrency) || 1))
      return respond({ retention_days: retentionDays, max_concurrency: maxConcurrency, max_concurrency_limit: 12, pruned_logs: 0, storage: previewStorage() })
    }
    if (input.path === 'api/schedules/logs') {
      let allowedPolicyIds: Set<string> | null = null
      if (data.policy_id) {
        allowedPolicyIds = new Set([String(data.policy_id)])
        if (data.include_clones) {
          let grew = true
          while (grew) {
            grew = false
            for (const p of previewPolicies) {
              if (p.cloned_from_policy_id && allowedPolicyIds.has(p.cloned_from_policy_id) && !allowedPolicyIds.has(p.id)) {
                allowedPolicyIds.add(p.id)
                grew = true
              }
            }
          }
        }
      }
      const items = previewLogs
        .filter(l => (!allowedPolicyIds || allowedPolicyIds.has(l.policy_id)) && (!data.group_id || l.group_id === data.group_id) && (!data.account_id || l.account_id === data.account_id) && (!data.decision || l.decision === data.decision) && (!data.only_disabled || l.action_taken === 'disabled' || l.action_taken === 'disable_failed'))
        .map(l => ({ ...l, byte_size: new TextEncoder().encode(JSON.stringify(l)).length }))
      return respond({ logs: { items, total: items.length, page: 1, page_size: 20, total_pages: 1 }, storage: previewStorage() })
    }
    if (input.path === 'api/schedules/logs/get') {
      const log = previewLogs.find(l => l.id === data.id)
      return log ? respond({ log }) : respond({ message: '模拟日志不存在' }, 404)
    }
    if (input.path === 'api/schedules/accounts/enable') {
      const acct = previewAccountStates.find(a => a.id === data.account_id)
      if (acct) acct.enabled = true
      for (const p of previewPolicies) {
        const st = p.accounts.find(a => a.account_id === data.account_id)
        if (st) {
          st.auto_disabled = false
          st.auto_disabled_at_ms = null
          st.currently_enabled = true
          if (st.last_action_taken) st.last_action_taken = 'none'
        }
      }
      return respond({ account_id: data.account_id, enabled: true })
    }
    if (input.path === 'api/runs') return respond({runs:runs.map(summary)})
    if (input.path === 'api/runs/start') {
      const selected = methods.methods.find(m=>m.method===data.method)!
      const selectedAccount = previewAccounts.find(account=>account.id===data.account_id) ?? previewAccounts[0]!
      const r=example(`1-${Date.now()}`,selected.tiers.find(t=>t.id===data.tier)!.count)
      Object.assign(r,{created_at:Date.now(),updated_at:Date.now(),status:'ready',background:true,queued_at:Date.now(),attempts:[],report:data.method==='dubias'?dubiasReport(0):data.method==='modeltrace'?traceReport(0):report(0,r.plan.jobs.length)})
      r.account_id = selectedAccount.id
      r.account_name = accountDisplayName(selectedAccount)
      Object.assign(r.plan,{method:data.method,engine_version:selected.engine_version,id:selected.id,hash:selected.hash,version:selected.version,tier:data.tier,claimed_model:data.claimed_model,request_model:data.request_model})
      runs.unshift(r); void drain(); return respond({run:r})
    }
    const r=runs.find(r=>r.id===data.id)
    if (!r) return respond({message:'模拟记录不存在'},404)
    if (input.path === 'api/runs/get') return respond({run:r,busy:false})
    if (input.path === 'api/runs/control') {
      if (data.action === 'resume' && r.inflight) return respond({message:'当前题目尚在完成，请稍后刷新'},400)
      r.status=data.action==='pause'?'paused':data.action==='stop'?'stopped':'ready'
      r.queued_at=data.action==='resume'?Date.now():null
      r.task_error=null
      void drain(); return respond({run:r})
    }
    if (input.path === 'api/runs/step') {
      if (r.background) return respond({message:'后台托管任务不能手动逐题执行'},400)
      await sample(r)
      return respond({run:r})
    }
    return respond({message:'未实现的模拟接口'},404)
  }}
}
