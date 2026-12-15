import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import ts from 'typescript'

const source=readFileSync(new URL('../src/presentation.ts',import.meta.url),'utf8')
const {outputText}=ts.transpileModule(source,{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2024}})
const {verdict,tone,methodText,runStatusText}=await import(`data:text/javascript;base64,${Buffer.from(outputText).toString('base64')}`)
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
