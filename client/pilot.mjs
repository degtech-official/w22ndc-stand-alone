import { defaults, plan, accepts } from './planner.mjs'
import { range2, sq, div } from '../core/math.mjs'
import { PARTS, UPGRADE, affordable } from '../core/catalog.mjs'

// A local sparring partner uses exactly one side's observation and the
// ordinary command interface. Its chosen commands are recorded for replay.
const [,collector,light,medium,large]=defaults()
const tank={...large,parts:{...large.parts,'ammo-heavy':3}}
const walker={...medium,parts:{...medium.parts,'ammo-medium':3}}
const gunship={...light,parts:{...light.parts,'ammo-light':2}}
const route=['Лёгкое вооружение','Детали конвейера','Связь и шасси','Средний привод','Среднее вооружение',
  'Управление и питание Medium','Запас среднего сектора','Мостовой кран','Тяжёлый привод','Тяжёлые системы',
  'Тяжёлый корпус','Тяжёлое вооружение','Тяжёлый резерв','Ремонтный двор','Стартовая','Электроника у центра','Центральная куча']
const distance=(origin)=>(a,b)=>range2(a,origin)-range2(b,origin)||a.id-b.id
const resource=(s,kind)=>s.warehouse.filter(i=>i.kind===kind && accepts(i)).length
const fallback=['Тяжёлый корпус','Тяжёлые системы','Тяжёлый привод','Ремонтный двор','Ангар']
const ready=u=>u.linked && !u.program && !u.queue.some(t=>t.type==='move')

function forge(s,jobs) {
  if(jobs.length || !s.warehouse.length)return null
  const issue=b=>{
    const f=plan(b,s.warehouse,[],s.tier)
    return f.error?null:{type:'build',items:f.ids,name:b.name}
  }
  if(s.tier<2 && resource(s,UPGRADE[s.tier]))return {type:'upgrade'}
  if(s.tier>=2 && resource(s,'hull-l') && resource(s,'gun-heavy') && resource(s,'ammo-heavy')<3 && affordable(s,'ammo-heavy'))return {type:'make',kind:'ammo-heavy'}
  const build=issue(tank)||issue(walker)||issue(gunship)||issue(light)
  if(build)return build
  if(s.tier>=1 && resource(s,'hull-m') && resource(s,'gun-medium') && resource(s,'ammo-medium')<3 && affordable(s,'ammo-medium'))return {type:'make',kind:'ammo-medium'}
  if(s.tier>=2 && resource(s,'hull-l') && resource(s,'gun-heavy')) {
    const f=plan(tank,s.warehouse)
    for(const kind of Object.keys(f.missing))if(affordable(s,kind))return {type:'make',kind}
    const simple=issue(large)
    if(simple)return simple
  }
  if(!s.units.some(u=>!u.weapon && u.parts.some(p=>p.kind==='manipulator'))) {
    const ok=issue(collector)
    if(ok)return ok
  }
  const scrap=s.warehouse.filter(k=>k.condition<75).sort((a,b)=>b.grams-a.grams||a.id-b.id)[0]
  if(scrap && s.metal<18000)return {type:'scrap',item:scrap.id}
  return null
}

function explore(s,scout) {
  const {home}=s
  const section=Math.floor(s.tick/900)%5
  const points=[[70,41],[110,62],[60,96],[80,8],[42,42]]
  const [dx,dy]=points[section]
  return {type:'move',units:[scout.id],x:home.x-home.sx*dx*1000,y:home.y-home.sy*dy*1000}
}

export function pilot(s,count=2) {
  if (s.finished || s.eliminated || s.tick%60!==0)return []
  const moves=[]
  const jobs=[...s.queue,...s.lines.map(l=>l.job).filter(Boolean)]
  const product=forge(s,jobs)
  if(product)moves.push(product)
  const scout=s.units.find(u=>u.hull==='XS')
  const miner=s.units.find(u=>u.parts.some(p=>p.kind==='manipulator') && !u.weapon)
  const regiment=s.units.filter(u=>u.weapon && (u.rounds || u.reserve))
  const candidate=regiment.find(u=>u.hull==='L' || u.hull==='M')
  const human=s.contacts.filter(c=>c.visible)
  if(scout && scout.linked){
    const attach=candidate??miner
    if(attach && scout.guard!==attach.id)moves.push({type:'guard',units:[scout.id],target:attach.id})
    if(!attach && ready(scout))moves.push(explore(s,scout))
    if(s.tick%960===0)moves.push({type:'scan',units:[scout.id]})
  }
  if(miner && ready(miner)) {
    const nearby=s.piles.filter(k=>!k.empty && range2(s.center,k)<sq(175000)).sort(distance(s.center))
    let target
    for(const label of route){
      const o=nearby.find(k=>k.label===label)
      if(!o || o.items.length && o.items.every(p=>p.condition<75) && !o.more)continue
      target=o
      break
    }
    if(!target)target=nearby.find(k=>fallback.includes(k.label))??nearby[0]
    if(miner.cargo.length)moves.push({type:'deliver',units:[miner.id]})
    else if(target)moves.push({type:'collect',units:[miner.id],target:target.id})
    else if(scout && ready(scout))moves.push(explore(s,scout))
  }
  const goals=[[ -1,1 ],[ 1,-1 ],[ -1,-1 ],[ 1,1 ]]
    .slice(0,count).map(([x,y],side)=>({x:x*218000,y:y*218000,side,id:side+1}))
    .filter(g=>g.side!==s.side && !s.defeated.includes(g.side)).sort(distance(s.center))
  const goal=goals[0]
  if(!goal)return moves
  for(const u of s.units.filter(u=>u.weapon && u.linked)) {
    const units=[u.id]
    const base=human.find(k=>k.kind==='center' && range2(u,k)<=sq(u.reach+3000))
    const danger=human.filter(k=>k.weapon && range2(k,u)<=sq(u.reach)).sort(distance(u))[0]
    if(!u.rounds && !u.reserve) {
      if(ready(u) && range2(u,s.center)>sq(40000))moves.push({type:'return',units})
      continue
    }
    if((base || danger) && u.target!==(base??danger).id){
      moves.push({type:'attack',units,target:(base??danger).id})
      continue
    }
    if(!ready(u) || u.queue.some(t=>t.type==='fire'))continue
    if(goal && range2(u,goal)>sq(27000)) {
      const dx=goal.x-s.center.x, dy=goal.y-s.center.y
      moves.push({type:'move',units,x:goal.x-Math.sign(dx)*15000,y:goal.y-Math.sign(dy)*15000})
    }else if(!base)moves.push({type:'patrol',units,x:goal.x+18000,y:goal.y-14000})
  }
  return moves
}
