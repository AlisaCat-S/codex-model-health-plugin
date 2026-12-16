import { applyTheme, createTheme } from '@codex-proxy/ui/theme'
import type { Catalog, DubiasReport, MethodCatalog, ModelTraceReport, Report, Run, History, UpstreamSource } from './api'
import { accountDisplayName } from './accountDisplay'

const params = new URLSearchParams(location.search)
const sources: UpstreamSource[] = [
  {method:'meow',label:'Meow',url:'https://github.com/chen-006/meow-llm-detector',bundled_commit:'dc608d5c097abf96575d5b34f49952ddbd27c281'},
  {method:'modeltrace',label:'ModelTrace',url:'https://github.com/xqy2006/ModelTrace',bundled_commit:'09a0ae5009d943aa6cb5dd3c914b83b7e70826ac'},
  {method:'dubias',label:'Dubias',url:'https://github.com/Ikaleio/dubias',bundled_commit:'6140828b5d2831af20851305f1dbd5758d2b041a'},
]
const catalog: MethodCatalog = {method:'meow',label:'Meow',engine_version:'4.5.4',id:'meow-gpt-other-cap98',version:'4.5.3-predictive.2',hash:'00846ce198b9366fadbabc0bb4b9c5f002ec84dc49a27cba3d8f9b33218fac3c',models:[{id:'gpt-6-astra'},{id:'gpt-5.6-sol'}],tiers:[{id:'low',count:36},{id:'medium',count:72},{id:'high',count:108}]}
const trace: MethodCatalog = {method:'modeltrace',label:'ModelTrace',engine_version:'09a0ae5',id:'modeltrace-unified',version:'09a0ae5',hash:'77e3a4b469ffdd8de4a546cc790cf71b72caf6e3de777ccb82e2ce9d39b697f7',family_count:2,tiers:[{id:'fixed',count:3}],models:['gpt-5.4','gpt-5.5','gpt-5.6-sol','gpt-5.6-terra','gpt-5.6-luna','gpt-6-astra','gpt-6-sol','gpt-6-luna','gpt-6.1-sol','gpt-6.1-terra','gpt-6.2-astra','gpt-6.2-sol','claude-haiku-4-5-20251001','claude-sonnet-4-6','claude-sonnet-5','claude-opus-4-6','claude-opus-4-7','claude-opus-4-8','claude-opus-5','claude-opus-5-5','claude-sonnet-5-5','claude-haiku-5-5'].map(id=>({id}))}
const dubiasCatalog: MethodCatalog = {method:'dubias',label:'Dubias',engine_version:'6140828',id:'dubias-shared-v2',version:'2026-12-14',hash:'37c2117e6c96658a23affeb43fffe65504aef3ee50e29fc33c998e99c2e1fda7',family_count:16,tiers:[{id:'fixed',count:3}],models:Array.from({length:83},(_,i)=>({id:i===0?'gpt-6-astra':`preview-model-${i}`,label:i===0?'gpt-6-astra/6.1-sol':`preview-model-${i}`}))}
const methods: Catalog = {methods:[catalog,trace,dubiasCatalog]}
const previewAccounts = [
  {id:'demo-a',name:'OPENAI账号',email:'primary@example.com',plan:'pro'},
  {id:'demo-b',name:'OPENAI账号',email:'backup@example.com',plan:'plus'},
  {id:'demo-c',name:'无邮箱账号',email:'   ',plan:'free'},
]
function traceReport(valid: number, reject = false): ModelTraceReport {
  if (!valid) return {method:'modeltrace',verdict:'insufficient',valid_samples:0,planned_samples:3,reasons:['no_valid_samples'],analysis:null}
  if (reject) {
    return {method:'modeltrace',verdict:'insufficient',valid_samples:valid,planned_samples:3,reasons:valid===3?['outside_library_or_incompatible']:['samples_incomplete'],analysis:{prediction_name:'gpt-6.2-sol',family_prediction_name:'GPT',decision:'reject',accepted_model:null,accepted_model_name:'拒绝归因（未达显著优势阈值）',reject_reason:'outside_library_or_incompatible',reject_reason_zh:'未知/库外来源概率过高（P(U) = 99.6%，Top-1 / U = 0.00× < 1.4×），疑似未收录型号或受强系统提示词干扰',unknown_probability:.996,known_total_probability:.004,results:['gpt-6.2-sol','gpt-6-astra','gpt-6-sol','claude-opus-5','gpt-5.5'].map((model,i)=>({model,display_name:model,probability:[.002,.0008,.0005,.0004,.0003][i]!})),family_probabilities:[{family:'gpt',display_name:'GPT',probability:.0035},{family:'claude',display_name:'Claude',probability:.0005}]}}
  }
  return {method:'modeltrace',verdict:valid===3?'attributed':'insufficient',valid_samples:valid,planned_samples:3,reasons:valid===3?[]:['samples_incomplete'],analysis:{prediction_name:'gpt-6-astra',family_prediction_name:'GPT',decision:'accept',accepted_model:'gpt-6-astra',accepted_model_name:'gpt-6-astra',reject_reason:null,reject_reason_zh:null,unknown_probability:.004,known_total_probability:.996,results:['gpt-6-astra','gpt-6-sol','gpt-5.6-sol','claude-opus-5','gpt-5.5'].map((model,i)=>({model,display_name:model,probability:[.84,.08,.03,.025,.021][i]!})),family_probabilities:[{family:'gpt',display_name:'GPT',probability:.971},{family:'claude',display_name:'Claude',probability:.025}]}}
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
