// Local identity capture only. Matching digests never authorize execution.
import {createHash} from 'node:crypto'
import {readFileSync, lstatSync, realpathSync, readdirSync} from 'node:fs'
import {join, relative, isAbsolute} from 'node:path'
import {isDeepStrictEqual} from 'node:util'
import {fileURLToPath} from 'node:url'

const decode = path => JSON.parse(readFileSync(path, 'utf8'))
const hash = bytes => createHash('sha256').update(bytes).digest('hex')
const contract = fileURLToPath(new URL('./contract.json', import.meta.url))
function freeze() {
  const {frozen} = decode(contract)
  return {...frozen, contractSha256: hash(readFileSync(contract))}
}
function child(root, rel) {
  const file = join(root,rel)
  const r = relative(root, realpathSync(file))
  if (r !== rel || isAbsolute(r) || r.startsWith('..') || lstatSync(file).isSymbolicLink()) throw Error('outside source root')
  return file
}
function digest(root, entries) {
  const h = createHash('sha256')
  function walk(rel) {
    const p = child(root,rel)
    if (lstatSync(p).isDirectory()) {
      for (const name of readdirSync(p).sort()) {
        if (!['target','node_modules','.git'].includes(name)) walk(join(rel,name))
      }
    } else {
      if (!lstatSync(p).isFile()) throw Error('unsupported source entry')
      h.update(JSON.stringify([rel,lstatSync(p).mode & 0o111,hash(readFileSync(p))]))
    }
  }
  entries.forEach(walk)
  return h.digest('hex')
}
function capture(paths) {
  const [pack, consumer, legacy] = paths.map(p => realpathSync(p))
  const roots = {pack, consumer, legacy}
  const expected = freeze()
  for(const [name, value] of Object.entries({...expected.locks,...expected.fixtures})) {
    const [root,...parts] = name.split('/')
    if(hash(readFileSync(child(roots[root],join(...parts)))) !== value) throw Error('drift in '+name)
  }
  return {expected, candidate: {
    pack:digest(pack,['skills/rust','tools/prometheus-rust-auditor/src','tools/prometheus-rust-auditor/Cargo.toml','scripts/rust-pilot']),
    consumer:digest(consumer,['clients/Cargo.toml','clients/brain','clients/core','clients/protocol','qualification/src','qualification/Cargo.toml','mac/Sources/FreefallClient/ClientSession.swift','mac/Sources/FreefallClient/Executor.swift'])
  }}
}
function compare(a,b) {
  for (const record of [a,b]) {
    const expected = freeze()
    for(const key of new Set([...Object.keys(expected),...Object.keys(record.expected??{})])) {
      if(!isDeepStrictEqual(expected[key],record.expected?.[key])) throw Error('profile drift: '+key)
    }
    for (const key of ['pack','consumer']) {
      if(!/^[0-9a-f]{64}$/.test(record.candidate?.[key]??'')) throw Error('missing candidate: '+key)
      if(a.candidate[key]!==b.candidate[key]) throw Error('candidate drift: '+key)
    }
  }
  if(!isDeepStrictEqual(a,b)) throw Error('unexpected fields')
  return {matched:true,scope:'source and declared profile only',candidate:a.candidate}
}
try {
  const [mode,...args] = process.argv.slice(2)
  if(mode==='capture' && args.length===3) console.log(JSON.stringify(capture(args),null,2))
  else if(mode==='compare' && args.length===2) console.log(JSON.stringify(compare(...args.map(decode))))
  else throw Error('capture PACK CONSUMER LEGACY | compare FROZEN OBSERVED')
} catch(e) {
  console.error(e.code ?? e.message)
  process.exitCode=2
}
