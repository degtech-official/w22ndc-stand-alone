import test from 'node:test'
import assert from 'node:assert/strict'
import { create, input, tick, advance } from '../core/game.mjs'
import { draw, DRAW, seedWords, tickSeed, dist, bearing, turn } from '../core/math.mjs'
import { makeUnit, equip, refreshGeometry } from '../core/model.mjs'
import { STOCK, EXTEND, WEAPONS } from '../core/catalog.mjs'
import { nominal, asList } from '../core/fitting.mjs'
import { plan, defaults } from '../client/planner.mjs'
import { view } from '../core/view.mjs'
import { gateFor, workshop } from '../core/terrain.mjs'
import { observe } from '../core/vision.mjs'
import { legalSpot } from '../core/space.mjs'

const run=(w,n,stop=()=>false)=>{for(let i=0;i<n&&!stop()&&!w.finished;i++)tick(w)}
const send=(w,...cmd)=>input(w,[cmd])[0]
const [scout,worker,fighter,medium,heavy]=defaults()
const sample=()=>create('482731',2)
const stock=(p,b)=>equip(p,b.parts)
const reserve=(p,b)=>{const a=stock(p,b);p.warehouse.push(...a);return a.map(t=>t.id)}
const order=(p,b)=>({type:'build',items:reserve(p,b),name:b.name})

test('64-bit decimal seeds, independent draws and bearings',()=>{
  assert.deepEqual(seedWords('18446744073709551615'),[4294967295,4294967295])
  for(const s of ['-2','1.5','01','18446744073709551616','0x1',2])assert.throws(()=>seedWords(s))
  const t=tickSeed(seedWords('482731'),30300)
  const a=draw(t,DRAW.HIT,7,5,1000)
  for(let i=0;i<500;i++)draw(t,DRAW.COMPONENT,i,5,1000)
  assert.equal(draw(t,DRAW.HIT,7,5,1000),a)
  assert.notEqual(t,tickSeed(seedWords('482731'),30301))
  assert.equal(bearing(-4,4),13500)
  assert.equal(turn(35600,200,500),100)
})

test('2–4 starts, all five reserved bays clear for every corner; equal piles, unique instances',()=>{
  for(let i=0;i<24;i++){
    const w=create(String(i),2+i%3)
    const home=w.piles[0]
    for(const p of w.players){
      const o=w.piles[25*p.side]
      assert.deepEqual(o.items.map(k=>[k.kind,k.condition,k.grams]),home.items.map(k=>[k.kind,k.condition,k.grams]))
      if (p.side)assert.notEqual(o.items[0].id,home.items[0].id)
      const shop=workshop(p.home,5)
      assert.deepEqual(p.shop.yard,shop.hall)
      for(let j=0;j<5;j++){
        const gate=gateFor(shop,j,'L')
        assert(legalSpot(gate,3150,w.blocks))
      }
    }
    for(const pile of w.piles)assert(legalSpot(pile,1000,w.blocks))
  }
})

test('one click → delivery → best real kit → independent departure → fire during route',()=>{
  const w=sample(), p=w.players[0], units=[w.units[0].id]
  const pile=view(w,0).piles.find(d=>d.label==='Лёгкое вооружение')
  assert.deepEqual(pile.items,[])
  assert.deepEqual(send(w,{type:'collect',target:pile.id,units}),['OK'])
  run(w,4500,()=>p.stats.cycles)
  assert.equal(p.stats.cycles,1)
  const pack=plan(fighter,p.warehouse)
  assert.equal(pack.error,null)
  const cmd={type:'build',items:pack.ids,name:fighter.name}
  assert.deepEqual(send(w,cmd,cmd),['OK','RESERVED'])
  assert.deepEqual(send(w,{type:'cancelJob',job:1},cmd),['OK','OK'])
  run(w,600)
  const u=w.units.find(u=>u.id===10003)
  const {x,y}=w.players[1].center
  assert(u)
  send(w,{type:'move',units:[u.id],x:x-5000,y:y+9000})
  run(w,5900,()=>u.shotTick>=0)
  assert(u.shotTick>0)
  assert.deepEqual(u.queue.map(t=>t.type),['move','fire'])
  assert.notEqual(u.heading,u.aim)
  run(w,1250)
  assert(p.stats.damage>0)
  assert.equal(p.stats.built,1)
})

test('line one blocked by an L never holds up lines 2–5; exit retry is lossless',()=>{
  const w=sample(),p=w.players[0]
  p.tier=2
  for(let i=0;i<4;i++){
    p.warehouse.push(...equip(p,EXTEND))
    assert.deepEqual(send(w,{type:'expand'}),['OK'])
    run(w,1440)
  }
  assert.equal(p.lines.length,5)
  assert.deepEqual(send(w,{type:'expand'}),['LANES'])
  const gate=gateFor(p.shop,0,'L')
  const obstruction=makeUnit(p,stock(p,heavy),gate,0)
  w.units.push(obstruction)
  for(let i=0;i<5;i++)assert.deepEqual(send(w,order(p,heavy)),['OK'])
  run(w,3600)
  assert.equal(p.stats.built,4)
  assert(p.lines[0].job.blocked)
  assert(p.lines.slice(1).every(l=>!l.job))
  send(w,{type:'move',units:[obstruction.id],x:gate.x-17000,y:gate.y})
  run(w,450)
  assert.equal(p.stats.built,5)
  assert.equal(p.lines[0].job,null)
})

test('concurrent scan and motion, two queued moves, cancel one, stop all',()=>{
  const w=sample(), u=w.units[1], units=[u.id]
  send(w,{type:'move',units,x:12000,y:9000},{type:'move',units,x:20000,y:20000,append:true},{type:'scan',units})
  tick(w)
  assert(u.scanUntil>0)
  assert.deepEqual(u.queue.map(t=>t.running),[true,false])
  send(w,{type:'cancel',units,command:u.queue[0].id})
  tick(w)
  assert.equal(u.queue.length,1)
  assert.equal(u.queue[0].to.x,20000)
  send(w,{type:'stop',units})
  assert.deepEqual(u.queue,[])
  assert.equal(u.program,null)
})

test('fog, unknown IDs, forged state and withdrawn observation',()=>{
  const w=sample(), p=w.players[0]
  const u=w.units[2], mine=w.units[0]
  const fog=view(w,0)
  assert.equal(fog.contacts.length,0)
  assert.equal(fog.piles.some(k=>k.id===2025),false)
  assert.deepEqual(send(w,{type:'move',units:[u.id],x:0,y:0},{type:'move',units:[mine.id],x:0,y:0,damage:1000},
    {type:'collect',units:[mine.id],target:2025}),['OWNERSHIP','INTENT','PILE'])
  u.x=mine.x+14000;u.y=mine.y
  observe(w,p)
  const contact=view(w,0).contacts[0]
  assert.equal(contact.id,u.id)
  assert(!('cargo' in contact))
  u.x=w.players[1].home.x
  u.y=w.players[1].home.y
  run(w,6)
  assert(!view(w,0).contacts.some(c=>c.id===u.id && c.visible))
  fog.units[0].hp=1000
  assert.notEqual(mine.hp,1000)
})

test('presets, lowest wear, fixed choices, no duplicate serials and no silent changes without auto-fit',()=>{
  const w=sample(), p=w.players[0]
  for(const design of defaults()){
    const items=stock(p,design)
    assert.equal(plan(design,items).error,null)
  }
  const store=stock(p,scout)
  const cell=store.find(t=>t.kind==='cell')
  cell.condition=77
  const better=nominal('cell',++p.serial)
  store.push(better)
  const full=plan(scout,store)
  const at=full.kinds.indexOf('cell')
  assert.equal(full.ids[at],better.id)
  const pins=[]
  pins[at]=cell.id
  assert.equal(plan(scout,store,pins).ids[at],cell.id)
  assert.equal(plan({...scout,best:false},store).error,'MISSING')
  assert.equal(plan({...scout,best:false},store,full.ids).error,null)
  better.condition=74
  assert.equal(plan(scout,store,full.ids).error,'MISSING_PIN')
})
