//! From an empty warehouse to an artillery strike. No fixture inventory,
//! spawning, teleportation or access to the other player's observations.
//! cargo run --release -p w22-core --example expedition -- 482731 2
//! Use the last argument train to enable the opponent or relief for the extra trip.
use w22_core::{
    protocol::{
        catalog::{
            Blueprint,
            Part::{self, *},
            defaults,
        },
        math::*,
        orders::{Op, Order},
        state::{TaskKind, View},
        terrain::{Home, on_field},
    },
    world::World,
};
use w22_orders::{
    pilot::Pilot,
    relay,
    selection::{Locks, choose},
};

const ROUTES: &[(&str, &[Part])] = &[
    ("Узел ходовой", &[]),
    ("Связь и шасси", &[]),
    ("Детали конвейера", &[]),
    ("Средний привод", &[]),
    ("Среднее вооружение", &[]),
    ("Промышленная № 10", &[AmmoArt, Jet, HullXs]),
    ("Ангар", &[]),
    ("Промышленная № 07", &[HullXs, Jet, Cell, Locator, Cpu, Wave]),
    ("Восточный привод", &[]),
];

fn artillery() -> Blueprint {
    let mut plan = defaults()[3].clone();
    plan.parts
        .retain(|p| p.gun().is_none() && !p.ammo() && *p != Manipulator);
    plan.parts.extend([Art, AmmoArt, Manipulator]);
    plan.name = "Артиллерия M".into();
    plan
}

fn prepare_relays(v: &View) -> Option<Order> {
    for hull in [HullXs, HullS] {
        let mut plan = defaults()[0].clone();
        plan.parts[0] = hull;
        if hull == HullS {
            plan.name = "Связной S".into()
        }
        plan.parts.push(Cell);
        for _ in 0..2 {
            if let Ok(order) = choose(&plan, &v.warehouse, v.tier, &Locks::new()).order(&plan) {
                return Some(order);
            }
            plan.parts.pop();
        }
    }
    None
}

#[derive(Default)]
struct Player {
    next: usize,
    link: Pilot,
    ready: i64,
    departure: i64,
    position: i64,
    marked: i64,
    first: i64,
    last: i64,
    shots: i64,
    condition: i64,
    relays: usize,
}

impl Player {
    fn orders(&mut self, v: &View, extras: usize) -> Vec<Order> {
        let target = Home::new(1).at;
        let post = target.towards(v.home.at, 40000);
        let mut out = vec![];
        let collector = v.units.iter().find(|u| u.name == "Сборщик M");
        let scout = v.units.iter().find(|u| u.body.air);
        if v.tick == 0 {
            out.push(Order {
                z: Some(24000),
                ..Order::new(Op::Move)
                    .one(scout.unwrap().body.id)
                    .at(on_field(v.home.sx, v.home.sy, 50, -20))
            })
        }
        if let Some(collector) = collector
            && self.next < ROUTES.len()
            && collector.idle()
            && collector.linked
        {
            let (place, filter) = ROUTES[self.next];
            if let Some(pile) = v.piles.iter().find(|p| p.label == place && !p.empty) {
                eprintln!("{}s → {} · warehouse {}", v.tick / HZ, place, v.warehouse.len());
                out.push(Order {
                    repeat: Some(false),
                    filter: Some(filter.to_vec()),
                    ..Order::new(Op::Collect).one(collector.body.id).target(pile.id)
                });
                self.next += 1;
            }
        }
        let gun = v.units.iter().find(|u| u.component(Art));
        if self.next >= 6 && v.jobs().next().is_none() && (gun.is_some() || self.ready == 0) {
            if gun.is_none() {
                let plan = artillery();
                if let Ok(order) = choose(&plan, &v.warehouse, v.tier, &Locks::new()).order(&plan) {
                    out.push(order)
                }
            } else if v.units.iter().filter(|u| u.body.air).count()
                <= relay::positions(v.home.at, target).len()
                && let Some(order) = prepare_relays(v)
            {
                out.push(order)
            }
        }
        let Some(gun) = gun else { return out };
        if v.tick % (180 * HZ) == 0 {
            eprintln!(
                "{}s №{} t{} r{} w{} reserve {}+{} · linked {} · {}m · {} shots",
                v.tick / HZ,
                self.next,
                v.tier,
                self.relays,
                v.warehouse.len(),
                v.warehouse.iter().filter(|k| k.kind == AmmoArt).count(),
                gun.cargo.len(),
                gun.linked,
                gun.body.at.dist(target) / 1000,
                gun.shot
            );
        }
        let id = gun.body.id;
        let b = gun.body;
        if self.ready == 0 {
            self.ready = v.tick;
            self.condition = gun.parts.iter().find(|p| p.kind == Art).unwrap().condition;
            eprintln!("{}s артиллерия {}%", v.tick / HZ, self.condition);
        }
        out.extend(self.link.think(v).into_iter().filter(|o| {
            o.units.len() == 1
                && v.unit(o.units[0]).is_some_and(|u| u.body.air)
                && matches!(o.op, Op::Move | Op::Return)
        }));
        self.relays = v
            .units
            .iter()
            .filter(|u| u.body.air && u.linked && u.online())
            .count();
        let contact = v.contacts.iter().find(|c| c.body.is_center() && c.visible);
        if contact.is_some() && self.marked == 0 {
            self.marked = v.tick
        }
        if self.departure == 0 {
            if !gun.idle() {
                return out;
            }
            if gun.cargo.len() < extras {
                if let Some(part) = v.warehouse.iter().find(|k| k.kind == AmmoArt && k.acceptable()) {
                    out.push(Order {
                        item: part.id,
                        ..Order::new(Op::LoadId).one(id)
                    })
                }
                return out;
            }
            if v.units
                .iter()
                .any(|u| u.body.air && u.linked && u.body.at.dist(target) < 75000)
            {
                self.departure = v.tick;
                eprintln!("{}s в путь, {} в кузове", v.tick / HZ, gun.cargo.len());
                out.push(Order::new(Op::Move).one(id).at(post))
            }
        } else if b.at.dist(post) < 2600 && !gun.has(TaskKind::Move) {
            if self.position == 0 {
                self.position = v.tick
            }
            if let Some(c) = contact
                && gun.linked
                && !gun.has(TaskKind::Reload)
                && !gun.has(TaskKind::Salvo)
                && gun.rounds() > 0
            {
                out.push(Order::new(Op::Salvo).one(id).at(c.body.at));
            }
        }
        if gun.shot > self.shots {
            if self.shots == 0 {
                self.first = b.shot_tick
            }
            self.last = b.shot_tick;
            self.shots = gun.shot;
        }
        out
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let seed = args.next().unwrap_or_else(|| "482731".into()).parse().unwrap();
    let extras: usize = args.next().unwrap_or_else(|| "2".into()).parse().unwrap();
    assert!(extras <= 2);
    let mode = args.next();
    assert!(matches!(mode.as_deref(), None | Some("train" | "relief")));
    let enemy = mode.as_deref() == Some("train");
    let relief = mode.as_deref() == Some("relief");
    let mut opponent = Pilot::default();
    let mut w = World::new(seed, 2).unwrap();
    let mut p = Player::default();
    let mut accepted = 0;
    let mut rejected = 0;
    let mut first_hit = 0;
    let mut last_hit = 0;
    let start_hp = w.players[1].center.hp;
    let mut hp = start_hp;
    while w.finished.is_none() && w.tick < 1800 * HZ {
        let mut a = vec![];
        if w.tick % HZ == 0 {
            let v = w.projection(0, false);
            a = p.orders(&v, extras);
            if relief && v.tick == 600 * HZ && p.relays < 10 {
                let need = choose(&defaults()[0], &v.warehouse, v.tier, &Locks::new());
                eprintln!(
                    "Relays {} · missing {:?} · job {:?} · {} aircraft",
                    p.relays,
                    need.missing,
                    v.jobs().map(|j| (j.name.clone(), j.blocked)).collect::<Vec<_>>(),
                    v.units.iter().filter(|u| u.body.air).count()
                );
                if let Some(worker) = v
                    .units
                    .iter()
                    .find(|u| u.name == "Сборщик M" && u.idle() && u.linked)
                    && let Some(pile) = v.piles.iter().find(|p| p.label == "Ремонтный двор" && !p.empty)
                {
                    a.push(Order {
                        repeat: Some(false),
                        filter: Some(vec![]),
                        ..Order::new(Op::Collect).one(worker.body.id).target(pile.id)
                    });
                }
            }
        }
        let b = if enemy && w.tick % HZ == 0 {
            opponent.think(&w.projection(1, false))
        } else {
            vec![]
        };
        let batch = [a, b];
        let codes = w.advance(&batch);
        for (c, o) in codes[0].iter().zip(&batch[0]) {
            if c != "OK" {
                rejected += 1;
                if rejected < 5 {
                    eprintln!("{} {:?} {}", w.tick, o.op, c)
                }
            } else {
                accepted += 1
            }
        }
        if hp != w.players[1].center.hp {
            if hp == start_hp {
                first_hit = w.tick
            }
            last_hit = w.tick;
            hp = w.players[1].center.hp;
        }
        if !enemy && p.shots >= 6 * (1 + extras as i64) && w.tick >= p.last + 7 * HZ {
            break;
        }
    }
    let winner = w
        .finished
        .as_ref()
        .and_then(|r| r.winner)
        .map_or(-1, |i| i as i64);
    println!(
        "seed,enemy,winner,extras,condition,ready,departure,relays,marked,position,first,last,shots,first_hit,end_hit,hp,accepted,rejected,ticks"
    );
    println!(
        "{seed},{enemy},{winner},{extras},{},{},{},{},{},{},{},{},{},{first_hit},{last_hit},{hp},{accepted},{rejected},{}",
        p.condition, p.ready, p.departure, p.relays, p.marked, p.position, p.first, p.last, p.shots, w.tick
    );
}
