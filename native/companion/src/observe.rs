//! Projection for the local MCP adapter. This crate has no engine dependency,
//! no peer connection and no read access to any other player's state.
use crate::formation::{known, visible_rocks, visible_shafts};
use serde::Serialize;
use serde_json::{Value, json};
use w22_orders::{
    harvest::Harvest,
    selection::{Locks, choose},
};
use w22_protocol::{
    catalog::{Blueprint, PARTS, Part},
    fitting::Check,
    math::{EDGE, Id, Pos, pt},
    orders::Op,
    state::{Unit, View},
    terrain::{Map, STEP},
};

fn setting(u: &Unit, harvest: Option<&Harvest>) -> Option<bool> {
    u.component(Part::Manipulator)
        .then(|| harvest.map_or_else(|| Harvest::initial(u), |h| h.enabled(u)))
}

fn weapons(u: &Unit) -> Vec<Value> {
    u.stations()
        .map(|s| {
            let mut v = json!(s);
            v["rounds"] = json!(s.rounds(u));
            v["exposed"] = json!(s.number > 1);
            v["gunCondition"] = json!(s.barrel(u).map_or(0, |k| k.condition));
            v["magCondition"] = json!(s.magazine(u).map_or(0, |k| k.condition));
            v
        })
        .collect()
}
fn summary(u: &Unit, harvest: Option<&Harvest>) -> Value {
    json!({"id":u.body.id,"name":u.name,"at":u.body.at,"air":u.body.air,"hull":u.hull,"hp":u.body.hp,
        "maxHp":u.body.max_hp,"linked":u.linked,"idle":u.idle(),"weapon":u.body.weapon,"stations":weapons(u),"cargo":u.cargo.len(),
        "autoCollect":setting(u,harvest),"energy":u.energy,"maxEnergy":u.max_energy,"tasks":u.queue.len(),
        "altitude":u.altitude,"relay":u.relay,"linkFloor":u.link_floor,"paint":u.body.paint,
        "rounds":u.rounds(),"totalRounds":u.total_rounds(),"heading":u.body.heading,"aim":u.body.aim,"shotTick":u.body.shot_tick})
}
pub fn scene(v: &View, harvest: Option<&Harvest>) -> Value {
    json!({"tick":v.tick,"side":v.side,"crew":v.crew,"deployment":v.deployment,"main":v.center,"assembly":v.shop,"stats":v.stats,"defeated":v.defeated,
        "inventoryCount":v.warehouse.len(),"metal":v.metal,"electronics":v.electronics,
        "units":v.units.iter().map(|u| summary(u,harvest)).collect::<Vec<_>>(),
        "contacts":v.contacts.iter().map(|c|json!({"id":c.body.id,"side":c.body.side,"visible":c.visible,"seen":c.seen,"at":c.body.at,"loading":c.loading})).collect::<Vec<_>>(),
        "piles":v.piles.iter().map(|s|json!({"id":s.id,"at":s.at,"name":s.label,"empty":s.empty,"seen":s.seen,"visible":s.visible})).collect::<Vec<_>>(),
        "aim":v.aim,"radar":v.radar,"finished":v.finished})
}
fn page<T: Serialize>(s: &[T], a: &Value) -> Value {
    let start = (a["offset"].as_u64().unwrap_or_default() as usize).min(s.len());
    let end = (start + a["limit"].as_u64().unwrap_or(30) as usize).min(s.len());
    json!({"offset":start,"total":s.len(),"rows":&s[start..end],"next":(end<s.len()).then_some(end)})
}
pub fn catalog() -> Value {
    let parts:Vec<_>=PARTS.iter().map(|&kind|{
        let p=kind.spec();
        let frame=kind.hull().map(|h|{
            let f=h.spec();json!({"grams":f.grams,"cm2":f.cm2,"slots":f.slots,"guns":h.gun_limit(),"tier":f.tier,"speed":f.speed,"ticks":f.build})
        });
        json!({"kind":kind,"name":p.name,"purpose":crate::purpose::purpose(kind),"grams":p.grams,"cm2":p.cm2,"capacity":kind.capacity(),
            "ammo":kind.gun().map(|w|w.spec().ammo),
            "targets":kind.gun().map(|w| json!({"air":w.can_target(true),"ground":w.can_target(false),"point":w==w22_protocol::catalog::Weapon::Art})),
            "tier":p.tier,"massCost":p.metal,"electronics":p.electronics,
            "makeTicks":p.make,"single":p.unique,"tow":p.tow,"frame":frame})
    }).collect();
    let orders: Vec<_> = Op::ALL
        .into_iter()
        .filter(|k| *k != Op::Resign)
        .map(|k| {
            let mut fields = Vec::new();
            if k.unit() {
                fields.push("units")
            }
            if k.object() {
                fields.push("target")
            }
            if k.destination() {
                fields.extend(["x", "y"])
            }
            match k {
                Op::Build => fields.push("items"),
                Op::Repeat | Op::Pursue | Op::AutoFire => fields.push("on"),
                Op::Filter => fields.push("filter"),
                Op::Make | Op::Stock => fields.push("kind"),
                Op::Scrap | Op::LoadId | Op::DropCargo | Op::Handoff => fields.push("item"),
                Op::CancelJob => fields.push("job"),
                Op::Cancel => fields.push("command"),
                _ => {}
            }
            let optional: &[&str] = match k {
                Op::Move => &["z", "limit", "append"],
                Op::Patrol | Op::AttackMove | Op::Formation => &["z"],
                Op::Build => &["name"],
                Op::Collect => &["repeat", "item", "filter"],
                Op::Attack => &["targetPart", "station"],
                Op::Salvo => &["station"],
                Op::Reload => &["item", "station"],
                Op::Repair => &["points", "targetPart", "item"],
                Op::Supply | Op::Service => &["item"],
                _ => &[],
            };
            let one_or_both: &[&str] = match k {
                Op::AutoScrap => &["on", "threshold", "exclude"],
                Op::LoadRaw | Op::PassRaw => &["metal", "electronics"],
                Op::Refit => &["targetPart", "item"],
                _ => &[],
            };
            json!({"type":k,"required":fields,"optional":optional,"atLeastOne":one_or_both})
        })
        .collect();
    json!({"parts":parts,"orders":orders,"units":{"position":"mm","speed":"mm/s","clock":"60 ticks/s","heading":"0.01 degree","z":"absolute altitude mm, 0 to 24000","resources":"0.01 kg"}})
}
pub fn query(
    name: &str,
    args: &Value,
    v: &View,
    map: Option<&Map>,
    harvest: Option<&Harvest>,
) -> Check<Value> {
    Ok(match name {
        "observe_units" => {
            let mut list = page(&v.units, args);
            let start = list["offset"].as_u64().unwrap() as usize;
            if let Some(rows) = list["rows"].as_array_mut() {
                for (unit, row) in v.units[start..].iter().zip(rows) {
                    row["autoCollect"] = json!(setting(unit, harvest));
                    row["stations"] = json!(weapons(unit));
                    row["totalRounds"] = json!(unit.total_rounds());
                }
            }
            list
        }
        "observe_contacts" => page(&v.contacts, args),
        "observe_piles" => page(&v.piles, args),
        "observe_workshop" => json!({"warehouse":page(&v.warehouse,args),"geometry":v.shop,"rally":v.rally,
            "reception":v.reception,"carriers":v.shop.lanes.len()*w22_protocol::state::PER_LINE,
            "freeBerths":v.reception.free(&v.shop),"receivingMm":w22_protocol::state::RECEIVING_MM,
            "carrierMm":w22_protocol::state::CARRIER_MM,
            "autoScrap":v.auto_scrap,"lines":v.lines,"recycler":v.recycler,"queue":v.queue,"tier":v.tier,"pressUsed":v.press_used,"originals":v.originals,"metal":v.metal,"electronics":v.electronics}),
        "observe_map" => {
            let map = map.ok_or("NO_MATCH")?;
            let at: Pos = serde_json::from_value(args["center"].clone()).map_err(|_| "POINT")?;
            let range = args["radius"]
                .as_i64()
                .filter(|v| (1..=32).contains(v))
                .ok_or("POINT")?;
            let align = |n: i64| (n + EDGE + STEP / 2).div_euclid(STEP) * STEP - EDGE;
            let x = align(at.x) - range * STEP;
            let y = align(at.y) - range * STEP;
            let rows: Vec<Vec<_>> = (0..=2 * range)
                .map(|j| {
                    (0..=2 * range)
                        .map(|i| {
                            let p = pt(x + i * STEP, y + j * STEP);
                            let k = known(v, p);
                            if k == 0 {
                                None
                            } else {
                                Some([map.ground(p), k as i64])
                            }
                        })
                        .collect()
                })
                .collect();
            let in_window = |r: &&w22_protocol::math::Block| {
                r.at.x >= x - r.w
                    && r.at.y >= y - r.d
                    && r.at.x <= x + 2 * range * STEP + r.w
                    && r.at.y <= y + 2 * range * STEP + r.d
            };
            let rocks: Vec<_> = visible_rocks(v, map).filter(in_window).collect();
            let shafts: Vec<_> = visible_shafts(v, map).filter(in_window).collect();
            json!({"origin":pt(x,y),"step":STEP,"rows":rows,"cell":"[height_mm, 1=explored or 2=visible] or null","rocks":rocks,"shafts":shafts,"shops":v.shops})
        }
        "plan_assembly" => {
            let parts: Vec<Part> = serde_json::from_value(args["parts"].clone()).map_err(|_| "PRESET")?;
            let items: Vec<Id> = if let Some(row) = args.get("items") {
                serde_json::from_value(row.clone()).map_err(|_| "RESERVED")?
            } else {
                vec![]
            };
            if !items.is_empty() && items.len() != parts.len() {
                return Err("RESERVED");
            }
            let project = Blueprint {
                id: String::new(),
                name: String::new(),
                parts,
                best: true,
            };
            let locks: Locks = items.into_iter().enumerate().collect();
            let answer = choose(&project, &v.warehouse, v.tier, &locks);
            let order = answer.order(&project);
            json!({"issues":w22_protocol::fitting::issues(&project.parts),"slots":answer.slots,"missing":answer.missing,"reason":order.as_ref().err(),"order":order.ok()})
        }
        _ => return Err("METHOD"),
    })
}
