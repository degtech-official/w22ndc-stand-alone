import test from 'node:test'
import assert from 'node:assert/strict'
import { create } from '../core/game.mjs'
import { digest, replay, canonical } from '../core/state.mjs'
import { identity, authentic, nonce } from '../core/identity.mjs'
import { Agreement } from '../core/agreement.mjs'

function cluster(n){
  const messages=[], alerts=[]
  const ids=Array.from({length:n},identity)
  const config={mid:nonce(),rules:'local',seed:'0',start:digest(create('0',n)),players:ids.map(({key})=>({key,bot:false}))}
  const peers=ids.map(me=>new Agreement(config,me,packet=>messages.push(packet),notice=>alerts.push(notice)))
  function exchange(group=peers) {
    for(const peer of group)peer.prepare()
    while(messages.length){
      const packet=messages.pop()
      for(const peer of group)if(peer.side!==packet.body.side) {
        peer.receive(packet)
        peer.receive(packet)
      }
    }
  }
  const go=(group=peers)=>{
    exchange(group)
    for(const peer of group)assert.equal(peer.consume(),true)
  }
  return {ids,peers,alerts,messages,exchange,go}
}

test('signed play, reordered packets, duplicate delivery, replay without a bot or profile',()=>{
  const {peers,alerts,go}=cluster(2)
  peers[0].submit({type:'scan',units:[10002]})
  peers[1].submit({type:'move',units:[110002],x:0,y:0})
  for(let i=0;i<30;i++)go()
  assert.deepEqual(alerts,[])
  assert.equal(peers[0].step,180)
  assert.equal(digest(peers[0].world),digest(peers[1].world))
  assert.equal(peers[1].history.frames.length,1)
  assert.equal(digest(replay(peers[1].history,'local',180)),digest(peers[1].world))
})

test('no attack property in an intent; invalid signature rejected, two signed inputs stop the step',()=>{
  const {peers,ids,alerts,messages}=cluster(2)
  const [a,b]=peers
  a.prepare()
  const original=messages.shift()
  const body={...original.body,orders:[{type:'attack',units:[10001],target:2,damage:1000}]}
  assert(!b.receive({body,sig:original.sig}))
  assert.equal(alerts.length,0)
  assert(!b.receive(ids[0].seal(body)))
  assert.equal(alerts[0].code,'INVALID_INTENT')
  assert(b.receive(original))
  assert(!b.receive(ids[0].seal({...original.body,orders:[{type:'stop',units:[10001]}]})))
  assert(b.halted)
  assert.equal(alerts[1].code,'CONFLICT')
  assert.equal(b.step,0)
})

test('two sequential handovers, no double spending or duplicate commands after loss of an input window',()=>{
  const {peers,go,alerts}=cluster(4)
  go()
  peers[0].submit({type:'resign'})
  peers[2].submit({type:'scan',units:[210002]})
  go();go()
  const trio=peers.slice(1)
  for(const p of trio)assert.deepEqual(p.active,[1,2,3])
  trio[0].submit({type:'resign'})
  go(trio)
  const pair=trio.slice(1)
  for(const p of pair)assert.deepEqual(p.active,[2,3])
  for(let i=0;i<9;i++)go(pair)
  assert.equal(pair[0].history.frames.flatMap(([,row])=>row[2]).length,1)
  assert.equal(digest(pair[1].world),digest(pair[0].world))
  assert.deepEqual(alerts,[])
})

test('2 + 2 cannot sign a replacement or simulate the absent players',()=>{
  const {peers,exchange}=cluster(4)
  const left=peers.slice(0,2)
  exchange(left)
  for(const [i,p] of peers.entries()){
    assert.equal(p.voteChange(i>1?[2,3]:[0,1]),null)
    assert.equal(p.consume(),false)
    assert.equal(p.step,0)
  }
})

test('absence requires a strict majority, identical world and a single signed replacement',()=>{
  const {peers,go}=cluster(4)
  go()
  const trio=peers.slice(1)
  const stay=[1,2,3]
  const votes=trio.map(p=>p.voteChange(stay))
  assert.equal(trio[0].voteChange([0,1,2]),null)
  assert.equal(trio[2].change(stay,votes.slice(0,2)),false)
  for(const peer of trio)assert(peer.change(stay,votes))
  go(trio)
  for(const p of trio)assert.equal(p.world.players[0].eliminated,true)
})

test('signed state mismatch yields a neutral warning and preserves the local result',()=>{
  const {peers,alerts,exchange,go}=cluster(2)
  go()
  peers[0].world.players[0].metal++
  for(let i=1;i<10;i++)go()
  exchange()
  assert(alerts.some(n=>n.code==='DIVERGENCE' && n.side===-1))
  assert(!peers[1].verified)
  assert.equal(peers[1].world.players[0].metal,36000)
})
