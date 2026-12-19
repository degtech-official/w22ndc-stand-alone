import { mkdirSync, readFileSync, writeFileSync, existsSync } from 'node:fs'
import { join } from 'node:path'
import { deepStrictEqual, strictEqual, ok } from 'node:assert'
import { create, advance, BATCH } from '../core/game.mjs'
import { view } from '../core/view.mjs'
import { pilot } from '../client/pilot.mjs'
import { digest, journal, replay, sha, validBatch } from '../core/state.mjs'

const ticks=108000
const dir=process.argv[2] ?? 'dist/trace'
const ref=process.argv[3]
mkdirSync(dir,{recursive:true})
const seed='482731'
const record=journal(seed,4,'validation')
const w=create(seed,4)
const tape=Buffer.alloc(ticks*32)
const compare=ref?readFileSync(join(ref,'ticks.bin')):null
const log=ref?JSON.parse(readFileSync(join(ref,'orders.json'),'utf8')):null
const file=(key,data)=>writeFileSync(join(dir,key),data)
let pos=0
let recovered=false

// The second pass reads the exact first pass commands and never calls the
// bot. Intermediate per-tick hashes are kept to locate the first bad tick.
function inspect(state){
  const at=(state.tick-1)*32
  const hash=digest(state)
  tape.write(hash,at,32,'hex')
  if(compare && compare.toString('hex',at,at+32)!==hash) {
    file('first-difference-'+state.tick+'.json',JSON.stringify(state))
    throw Error('FIRST_DIFFERENCE '+state.tick)
  }
  if(state.tick%60===0)record.checks.push([state.tick,hash])
  if(state.tick%12000===0)console.log(state.tick,hash)
}

while(w.tick<ticks && !w.finished){
  let requests=[[],[],[],[]]
  if(log){
    if(log.frames[pos]?.[0]===w.tick)requests=log.frames[pos++][1]
  } else {
    if(w.tick%60===0)requests[0]=pilot(view(w,0,{fog:false}),4)
    const n=w.tick/60
    if([0,47,105,181].includes(n))requests[2]=[
      {type:'move',units:[210002],x:86000,y:120000},{type:'scan',units:[210002]}]
    if(n===190)requests[2]=[{type:'return',units:[210002]}]
  }
  ok(validBatch(requests,4))
  if(requests.some(r=>r.length))record.frames.push([w.tick,requests])
  advance(w,requests,inspect)
  if(w.tick===7200) {
    const restored=replay(record,record.rules,w.tick)
    strictEqual(digest(restored),digest(w))
    recovered=true
  }
}
strictEqual(w.tick,ticks)
ok(recovered)
const {stats}=w.players[0]
ok(stats.damage>0 && stats.built>=1 && stats.gathered>0)
const result={ticks,seed,sha256:sha(tape),stats,recovered,commands:record.frames.length}
if(log)deepStrictEqual(log,record)
file('ticks.bin',tape)
file('orders.json',JSON.stringify(record))
file('result.json',JSON.stringify(result,null,2))
console.log(JSON.stringify(result))
