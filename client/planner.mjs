import { PARTS, STOCK, KINDS, HULLS } from '../core/catalog.mjs'
import { inspect, measure, asList } from '../core/fitting.mjs'

export function defaults() {
  return Object.entries(STOCK).map(([id,{name,parts}])=>({id,name,parts:{...parts},best:true}))
}

export function accepts(part) {
  return part.condition >= 75 && (!part.kind.startsWith('ammo-') || part.rounds > 0) &&
    (!['cell','traction-cell'].includes(part.kind) || part.charge > 0)
}
export const better = (p,q)=>q.condition - p.condition || q.charge-p.charge || q.rounds-p.rounds || p.id-q.id

// Fitting is a client-side choice. Every order contains actual warehouse IDs.
export function plan(blueprint, inventory, pins = [], tier = 2) {
  const {parts,best=true} = blueprint
  const spec = inspect(parts)
  const kinds = asList(parts)
  const pool = new Map()
  for (const p of inventory) {
    if (!parts[p.kind] || !accepts(p)) continue
    if (!pool.has(p.kind)) pool.set(p.kind,[])
    pool.get(p.kind).push(p)
  }
  for (const list of pool.values()) list.sort(better)
  const result = Array(kinds.length).fill(null)
  const locks = new Set()
  let error = spec.error
  if (!error && HULLS[spec.hull].tier > tier) error = spec.hull==='L' ? 'CRANE' : 'BELT'
  pins.forEach((id,i)=>{
    if (!id || i>=kinds.length) return
    const item = pool.get(kinds[i])?.find(p=>p.id === id)
    if (!item || locks.has(id)) { error ||= 'MISSING_PIN'; return }
    result[i]=item
    locks.add(id)
  })
  const locked = result.slice()
  const available = new Map([...pool].map(([k,v])=>[k,v.filter(p=>!locks.has(p.id))]))
  const missing = {}
  for (const kind of KINDS) {
    const need = kinds.map((k,i)=>k===kind && !locked[i] ? i : -1).filter(i=>i>=0)
    if (!need.length) continue
    const options = available.get(kind) || []
    for (const [j,i] of need.entries()) {
      if (best && options[j]) result[i]=options[j]
      else missing[kind]=(missing[kind] ?? 0)+1
    }
  }
  if (Object.keys(missing).length) error ||= 'MISSING'
  let calc = measure(parts, result.includes(null) ? null : result)
  if (!error && best && (calc.error === 'AREA' || calc.error === 'MASS')) {
    const next = fitWithin(spec,locked,kinds,available)
    if (next) {
      for (let i=0;i<result.length;i++) result[i]=next[i]
      calc=measure(parts,result)
    }
  }
  return { ...calc, error:error || calc.error, kinds, items:result, ids:result.map(p=>p?.id || 0), missing }
}

function pick(row, p) {
  return {mass:row.mass+p.grams, area:row.area+(PARTS[p.kind].type==='HULL'?0:p.cm2),
    min:Math.min(row.min,p.condition), quality:row.quality+p.condition, charge:row.charge+p.charge,
    rounds:row.rounds+p.rounds, items:[...row.items,p]}
}

function compare(a,b) {
  const rank = b.min-a.min || b.quality-a.quality || b.charge-a.charge || b.rounds-a.rounds
  if (rank) return rank
  for (let i=0;i<a.items.length;i++) if (a.items[i].id!==b.items[i].id) return a.items[i].id-b.items[i].id
  return 0
}

// Exact fallback when the nominally best set is too big. A partial set may
// dominate another only if it cannot lose even when a later item lowers min.
function dominates(p,q) {
  if (p.area>q.area || p.mass>q.mass || p.min<q.min) return false
  return compare({...p,min:q.min},q)<=0
}
function fitWithin(spec, locked, kinds, source) {
  let first = {mass:0,area:0,min:100,quality:0,charge:0,rounds:0,items:[]}
  for (const item of locked) if (item) first=pick(first,item)
  let frontier=[first]
  for (const kind of KINDS) {
    const n=kinds.filter((k,i)=>k===kind && !locked[i]).length
    if (!n) continue
    const lists = Array.from({length:n+1},()=>[])
    lists[0]=frontier
    for (const p of source.get(kind)) {
      for (let j=n;j>0;j--) for (const row of lists[j-1]) {
        const c=pick(row,p)
        if (c.area>spec.cm2 || c.mass>spec.grams || lists[j].some(r=>dominates(r,c))) continue
        lists[j]=lists[j].filter(r=>!dominates(c,r))
        lists[j].push(c)
      }
    }
    frontier=lists[n]
    if (!frontier.length) return null
  }
  const picked=frontier.sort(compare)[0].items.slice(first.items.length)
  return locked.map(p=>p ?? picked.shift())
}

export function projectCost(parts) {
  return asList(parts).reduce((s,k)=>({metal:s.metal+PARTS[k].m,electronics:s.electronics+PARTS[k].e}),{metal:0,electronics:0})
}
