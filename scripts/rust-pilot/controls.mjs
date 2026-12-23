// B4 integration controls. Only use the disposable installation and private attempt directory.
import {spawnSync} from 'node:child_process'
import {readFileSync, writeFileSync, cpSync, mkdtempSync, rmSync, unlinkSync, realpathSync} from 'node:fs'
import {isAbsolute,join} from 'node:path'
import {fileURLToPath} from 'node:url'
import {tmpdir} from 'node:os'
import assert from 'node:assert/strict'

const [mode,skills,legacy,attempt] = process.argv.slice(2)
assert([skills,legacy,attempt].every(x => isAbsolute(x)))
const comparator = join(skills,'rust-behavioral-porting/scripts/compare.mjs')
const identity = fileURLToPath(new URL('identity.mjs',import.meta.url))
const file = name => join(attempt,name+'.json')
const read = name => JSON.parse(readFileSync(file(name),'utf8'))
function save(name,body) {
  writeFileSync(file(name),JSON.stringify(body),{flag:'wx',mode:0o600})
  return file(name)
}
function run(name,script,args,expected) {
  const result = spawnSync(process.execPath,[script,...args],{encoding:'utf8',timeout:90000,maxBuffer:4194304})
  save(name,{exit:result.status,signal:result.signal,stdout:result.stdout,stderr:result.stderr})
  assert.equal(result.status,expected,name)
  return expected===2 ? result.stderr : JSON.parse(result.stdout)
}
function receipt(check) {console.log(JSON.stringify({check,expectedObserved:true}))}
if(mode==='identity') {
  assert(run('matching',identity,['compare',file('frozen'),file('observed-scope')],0).matched)
  for(const key of ['features','fixtures']){
    const drift = read('observed-scope')
    if(key==='features') drift.expected.features.push('drift')
    else drift.expected.fixtures[Object.keys(drift.expected.fixtures)[0]]='0'.repeat(64)
    const bad = save('drift-'+key,drift)
    assert(run('reject-'+key,identity,['compare',file('frozen'),bad],2).includes('profile drift: '+key))
  }
  receipt('PRS-BASE matching and drift')
} else if(mode==='routes') {
  const scratch = mkdtempSync(join(tmpdir(),'routes-'))
  try {
    const dest = join(scratch,'prometheus-rust-workspace')
    cpSync(realpathSync(join(skills,'prometheus-rust-workspace')),dest,{recursive:true,dereference:true})
    const links = [...readFileSync(join(dest,'SKILL.md'),'utf8').matchAll(/\]\((references\/[^)]+)\)/g)].map(m=>m[1])
    assert(links.includes('references/skill-routing.md'))
    assert(links.includes('references/phase-gated-verification.md'))
    function resolveAll() {
      for(const path of links) {
        const full = realpathSync(join(dest,path))
        assert(full.startsWith(realpathSync(dest)+'/'))
        assert(readFileSync(full,'utf8').trim())
      }
    }
    resolveAll()
    unlinkSync(join(dest,'references/skill-routing.md'))
    assert.throws(resolveAll,{code:'ENOENT'})
    receipt('SK-01 flattened references and missing-link control only')
  } finally {rmSync(scratch,{recursive:true,force:true})}
} else if(mode==='rules') {
  assert(run('parity',comparator,['compare',legacy,file('observed')],0).matched)
  const rows=read('observed')
  const denied=rows.rules.find(r=>r.verdict?.[0]==='deny')
  assert(denied)
  denied.verdict=null
  const result=run('weakened',comparator,['compare',legacy,save('weaker',rows)],1)
  assert.equal(result.differences['weaker-gate'],1)
  receipt('FR-01 parser, stream and gate')
} else if(mode==='effects') {
  const args=['effects',legacy,'scroll',file('status')]
  assert(run('scroll',comparator,[...args,file('recorder')],0).matched)
  for(const key of ['effects','after']) {
    const copy=read('recorder')
    if(key==='effects')copy.effects.push(...copy.effects)
    else copy.after=copy.before
    const result=run('reject-'+key,comparator,[...args,save('bad-'+key,copy)],1)
    assert.equal(result.differences['recorder-'+key],1)
  }
  receipt('SK-06 and FR-02 one scroll, duplicate and unchanged target')
} else throw Error('invalid control selection')
