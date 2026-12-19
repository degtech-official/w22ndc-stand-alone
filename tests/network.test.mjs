import test from 'node:test'
import assert from 'node:assert/strict'
import { Room } from '../core/room.mjs'
import { digest, replay } from '../core/state.mjs'
import { selfTest } from '../core/identity.mjs'

const delay=n=>new Promise(r=>setTimeout(r,n))
const check=selfTest(), rules='a'.repeat(64)
const group=(n,clock)=>Array.from({length:n},(_,i)=>new Room({name:'Дрон '+i,host:'127.0.0.1',rules,check,
  guard:()=>true,now:()=>clock.time}))
function details(rs){
  return rs.map(r=>[r.side,r.phase,r.verified.size,r.links.size,r.game?.index,r.game?.epoch,r.issue?.code,r.paused,r.votes.size,Math.floor(r.now()-r.last),r.game?.chain?.slice(0,5),r.routes.size].join(':')).join(' | ')
}
async function waitFor(rs,clock,predicate,label,n=300) {
  while(n-->0){
    if(predicate())return
    for(const r of rs)r.pulse()
    clock.time+=25
    await delay(6)
  }
  assert.fail(label+' '+details(rs))
}
const full=(rs,n)=>rs.every(r=>r.phase==='lobby' && r.config?.players.length===n)
const close=rs=>rs.forEach(p=>p.close())
async function link(rs,clock) {
  const [host,...others]=rs
  await host.create('482731',0)
  host.setReady(true)
  for(const [j,g] of others.entries()){
    await g.join('127.0.0.1',host.port)
    const slice=rs.slice(0,j+2)
    await waitFor(slice,clock,()=>full(slice,slice.length),'join')
    assert(!host.verified.size)
  }
  await waitFor(rs,clock,()=>rs.every(r=>r.links.size===rs.length-1),'backup routes')
  await launch(rs,clock)
}
async function launch(rs,clock){
  for(const r of rs)r.setReady(true)
  await waitFor(rs,clock,()=>rs[0].summary().canStart,'ready')
  assert(rs[0].start())
  await waitFor(rs,clock,()=>rs.every(r=>r.game?.index>=4),'play')
}

test('real TCP/TLS 4 → 3 → 2 with fresh participant keys, commands and rematch',async()=>{
  const clock={time:1},rs=group(4,clock)
  const [a,b,c,d]=rs
  try{
    await link(rs,clock)
    const previous=c.gameKey.key
    c.issueOrder({type:'move',units:[210002],x:6000,y:14000})
    a.issueOrder({type:'resign'})
    await waitFor(rs,clock,()=>rs.slice(1).every(p=>p.game.epoch===1),'first')
    a.close()
    await waitFor(rs.slice(1),clock,()=>c.game.index>10,'post-first')
    b.issueOrder({type:'resign'})
    await waitFor(rs.slice(1),clock,()=>c.game.epoch===2 && d.game.epoch===2,'second')
    b.close()
    await waitFor([c,d],clock,()=>c.game.index>15 && c.game.index===d.game.index,'pair')
    assert.equal(digest(c.game.world),digest(d.game.world))
    assert.deepEqual(c.game.active,[2,3])
    assert.equal(c.game.record.frames.flatMap(([,commands])=>commands[2]).length,1)
    d.issueOrder({type:'resign'})
    await waitFor([c,d],clock,()=>c.phase==='result' && d.phase==='result','end')
    assert.equal(c.game.world.finished.winner,c.side)
    assert.equal(digest(replay(d.game.history,rules,d.game.step)),digest(d.game.world))
    c.again()
    d.again()
    await waitFor([c,d],clock,()=>full([c,d],2),'rematch')
    assert.notEqual(c.gameKey.key,previous)
    assert.equal(c.config.seed,'482731')
    await launch([c,d],clock)
  }finally{close(rs)}
})

test('temporary disconnection pauses a duel and resumes at one shared tick',async()=>{
  const clock={time:1},rs=group(2,clock)
  const [a,b]=rs
  try{
    await link(rs,clock)
    b.issueOrder({type:'scan',units:[110002]})
    a.connected(1).close()
    await delay(100)
    for(const r of rs)r.nextDial.set(rs[1-r.side].key,clock.time+4200)
    await waitFor(rs,clock,()=>a.paused && b.paused,'pause')
    const stop=a.game.step
    for(let i=0;i<20;i++){clock.time+=25;rs.forEach(p=>p.pulse())}
    assert.equal(a.game.step,stop)
    await waitFor(rs,clock,()=>a.game.step>stop+60 && a.game.step===b.game.step,'resumed',550)
    assert.equal(digest(a.game.world),digest(b.game.world))
    assert.equal(a.game.record.frames.flatMap(([,orders])=>orders[1]).length,1)
  }finally{close(rs)}
})

test('forced loss after timeout, remaining 3 confirm one change',async()=>{
  const clock={time:1},rs=group(4,clock)
  const trio=rs.slice(1)
  try{
    await link(rs,clock)
    rs[0].close()
    await delay(100)
    await waitFor(trio,clock,()=>trio.every(p=>p.paused),'paused')
    clock.time+=60000
    await waitFor(trio,clock,()=>trio.every(p=>p.game.epoch===1 && p.game.world.players[0].eliminated),'new membership',600)
    assert(trio.every(r=>r.leader===1))
  }finally{close(rs)}
})

test('invalid local release does not accept a network game',async()=>{
  const r=new Room({name:'Тест',rules,check,guard:()=>false})
  try{await assert.rejects(r.create('0',0),/CORE_PROTECTED/)}finally{r.close()}
})
