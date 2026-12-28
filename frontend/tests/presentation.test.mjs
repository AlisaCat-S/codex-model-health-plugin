import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import ts from 'typescript'

const source=readFileSync(new URL('../src/presentation.ts',import.meta.url),'utf8')
const {outputText}=ts.transpileModule(source,{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2024}})
const {verdict,tone,methodText,modelTraceChecks,runStatusText}=await import(`data:text/javascript;base64,${Buffer.from(outputText).toString('base64')}`)
test('partial results never claim completed identity verification',()=>{for (const status of ['ready','running','paused']) {assert.equal(verdict({verdict:'match'},status),'检测尚未结束');assert.equal(tone({verdict:'mismatch'},status),'primary')}})
test('insufficient samples are distinct from mismatch',()=>{assert.equal(verdict({verdict:'insufficient'},'completed'),'证据不足');assert.equal(verdict({verdict:'mismatch'},'completed'),'行为偏离所选基线')})
test('legacy reports remain Meow and methods are distinguishable',()=>{assert.equal(methodText(),'Meow');assert.equal(methodText('modeltrace'),'ModelTrace');assert.equal(methodText('dubias'),'Dubias')})
test('ModelTrace reports relative attribution, v6 open-set rejection, and incomplete runs',()=>{
  const legacy={method:'modeltrace',verdict:'attributed',valid_samples:3,planned_samples:3,analysis:{prediction_name:'candidate'}}
  assert.equal(verdict(legacy,'completed'),'更接近 candidate')
  assert.equal(tone(legacy,'completed'),'primary')
  assert.equal(verdict(legacy,'ready'),'检测尚未结束')
  assert.equal(verdict({...legacy,verdict:'insufficient',valid_samples:1},'stopped'),'证据不足')
  const v6Accept={method:'modeltrace',verdict:'attributed',valid_samples:3,planned_samples:3,analysis:{prediction_name:'gpt-6-astra',accepted_model_name:'gpt-6-astra',decision:'accept'}}
  assert.equal(verdict(v6Accept,'completed'),'更接近 gpt-6-astra')
  assert.equal(tone(v6Accept,'completed'),'primary')
  const v6Reject={method:'modeltrace',verdict:'insufficient',valid_samples:3,planned_samples:3,analysis:{prediction_name:'gpt-6.2-sol',decision:'reject',reject_reason:'outside_library_or_incompatible'}}
  assert.equal(verdict(v6Reject,'completed'),'未匹配（拒绝归因）')
  assert.equal(tone(v6Reject,'completed'),'warning')
  assert.equal(verdict({...v6Reject,valid_samples:2},'stopped'),'证据不足')
})

test('Dubias reports calibrated attribution, not_model rejection, and incomplete runs',()=>{
  const accept={method:'dubias',verdict:'attributed',valid_samples:3,planned_samples:3,analysis:{decision:'scored',prediction:'gpt-6-astra',prediction_name:'gpt-6-astra/6.1-sol'}}
  assert.equal(verdict(accept,'completed'),'更接近 gpt-6-astra/6.1-sol')
  assert.equal(tone(accept,'completed'),'primary')
  assert.equal(verdict(accept,'running'),'检测尚未结束')
  const notModel={method:'dubias',verdict:'insufficient',valid_samples:3,planned_samples:3,analysis:{decision:'not_model',prediction_name:'Not a model reply'}}
  assert.equal(verdict(notModel,'completed'),'不像语言模型回答')
  assert.equal(tone(notModel,'completed'),'warning')
  assert.equal(verdict({...notModel,valid_samples:2},'stopped'),'证据不足')
})

test('queued background tasks are distinct from legacy ready and paused tasks',()=>{assert.equal(runStatusText({status:'ready',background:true,queued_at:1}),'排队中');assert.equal(runStatusText({status:'ready'}),'等待继续');assert.equal(runStatusText({status:'paused',background:true,queued_at:null}),'已暂停');assert.equal(runStatusText({status:'running',background:true,queued_at:1}),'检测中')})

test('modelTraceChecks formats v6 decision_checks with and without thresholds',()=>{
  assert.deepEqual(modelTraceChecks(null),[])
  assert.deepEqual(modelTraceChecks({prediction_name:'gpt-6-astra',family_prediction_name:'GPT',results:[],family_probabilities:[]}),[])
  const rejected=modelTraceChecks({
    prediction_name:'gpt-6.2-sol',family_prediction_name:'GPT',
    probability:0.002,rival_dominance_ratio:2.5,unknown_dominance_ratio:0.002,
    decision_checks:{tau_abs:false,dom_rival:true,dom_u:false},
    thresholds:{tau_abs:0.46,dom_rival:1.65,dom_u:1.4},
    results:[],family_probabilities:[],
  })
  assert.equal(rejected.length,3)
  assert.deepEqual(rejected.map(item=>item.passed),[false,true,false])
  assert.deepEqual(rejected.map(item=>item.detail),[
    '0.2%（需 ≥ 46%） · 未通过',
    '2.50 倍（需 ≥ 1.65 倍） · 通过',
    '0.002 倍（需 ≥ 1.4 倍） · 未通过',
  ])
  const withoutThresholds=modelTraceChecks({
    prediction_name:'gpt-6-astra',family_prediction_name:'GPT',
    probability:Number.NaN,rival_dominance_ratio:120.54,unknown_dominance_ratio:0,
    decision_checks:{tau_abs:true,dom_rival:true,dom_u:false},
    results:[{model:'gpt-6-astra',display_name:'gpt-6-astra',probability:0.84}],family_probabilities:[],
  })
  assert.deepEqual(withoutThresholds.map(item=>item.detail),[
    '84.0% · 通过',
    '120.5 倍 · 通过',
    '0.00 倍 · 未通过',
  ])
  const minimal=modelTraceChecks({
    prediction_name:'gpt-6-astra',family_prediction_name:'GPT',
    decision_checks:{tau_abs:true,dom_rival:false,dom_u:true},
    results:[],family_probabilities:[],
  })
  assert.deepEqual(minimal.map(item=>[item.passed,item.detail]),[[true,'通过'],[false,'未通过'],[true,'通过']])
  const thresholdsOnly=modelTraceChecks({
    prediction_name:'gpt-6-astra',family_prediction_name:'GPT',
    rival_dominance_ratio:Number.POSITIVE_INFINITY,
    decision_checks:{tau_abs:false,dom_rival:true,dom_u:false},
    thresholds:{tau_abs:0.46,dom_rival:1.65,dom_u:1.4},
    results:[],family_probabilities:[],
  })
  assert.deepEqual(thresholdsOnly.map(item=>item.detail),['未通过','通过','未通过'])
  const extremeAndInvalid=modelTraceChecks({
    prediction_name:'gpt-6-astra',family_prediction_name:'GPT',
    probability:-0.2,rival_dominance_ratio:999999999999,unknown_dominance_ratio:-3,
    decision_checks:{tau_abs:true,dom_rival:true,dom_u:false},
    thresholds:{tau_abs:0.46,dom_rival:1.65,dom_u:1.4},
    results:[{model:'gpt-6-astra',display_name:'gpt-6-astra',probability:0.9999}],family_probabilities:[],
  })
  assert.deepEqual(extremeAndInvalid.map(item=>item.detail),[
    '100.0%（需 ≥ 46%） · 通过',
    '> 999 倍（需 ≥ 1.65 倍） · 通过',
    '未通过',
  ])
  assert.deepEqual(modelTraceChecks({
    prediction_name:'gpt-6-astra',family_prediction_name:'GPT',
    decision_checks:{},
    results:[],family_probabilities:[],
  }),[])
  const partialChecks=modelTraceChecks({
    prediction_name:'gpt-6-astra',family_prediction_name:'GPT',
    probability:0.7,
    decision_checks:{tau_abs:true},
    thresholds:{tau_abs:0.46,dom_rival:1.65,dom_u:1.4},
    results:[],family_probabilities:[],
  })
  assert.deepEqual(partialChecks,[{label:'首选概率',passed:true,detail:'70.0%（需 ≥ 46%） · 通过'}])
})
