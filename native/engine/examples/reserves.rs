//! Isolated balance study. Run with `cargo run -p w22-core --release --example reserves`.
//! The fixture starts *after* a breakthrough. No collection, building,
//! travelling or evasion probabilities are estimated. All actions after
//! setup use the regular player commands. This is not a network client.
use w22_core::{
    protocol::{
        carrying,
        catalog::{
            Item,
            Part::{self, *},
            defaults,
        },
        fitting,
        math::*,
        orders::{Op, Order},
        state::TaskKind,
    },
    space::legal,
    world::World,
};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Support {
    Alone,
    Cargo,
    Porter,
    NoLink,
    Observer,
    Withdraw,
    NoArm,
}

#[derive(Clone, Copy)]
struct Trial {
    gun: Part,
    magazine: Part,
    condition: i64,
    extra: usize,
    distance: i64,
    help: Support,
    respond: Option<i64>,
}

fn parts(gun: Part, magazine: Part, handling: bool) -> Vec<Part> {
    let mut list = defaults()[if gun == GunHeavy { 4 } else { 3 }].parts.clone();
    list.retain(|p| p.gun().is_none() && !p.ammo() && *p != Manipulator);
    list.extend([gun, magazine]);
    if handling {
        list.push(Manipulator);
    }
    list
}

fn spawn(w: &mut World, side: usize, list: &[Part], pos: Pos, condition: i64) -> Id {
    let owner = &mut w.players[side];
    let mut kit = owner.allocate(list);
    for k in kit.iter_mut().filter(|k| k.kind.gun().is_some()) {
        k.condition = condition;
    }
    let mut u = owner.create_unit(kit, pos, 0, "Range").expect("legal equipment");
    let id = u.body.id;
    if u.body.air {
        u.body.lift = 24000 - w.field.map.ground(pos);
    } else {
        assert!(
            legal(pos, u.body.radius, &w.field.blocks),
            "obstructed ground position {pos:?}"
        );
        assert!(
            w.units
                .iter()
                .all(|other| other.body.air || other.body.at.dist(pos) > other.body.radius + u.body.radius)
        );
    }
    w.units.push(u);
    w.units.sort_by_key(|u| u.body.id);
    id
}
fn supplies(w: &mut World, id: Id, ammo: Part, count: usize) {
    let stock = w.players[0].allocate(&vec![ammo; count]);
    let u = w.units.iter_mut().find(|u| u.body.id == id).unwrap();
    for k in stock {
        assert_eq!(carrying::load(u, k), Some(false), "cargo must actually fit");
        u.cargo.push(k)
    }
}
fn resources() {
    for (gun, magazine) in [
        (GunLight, AmmoLight),
        (GunMedium, AmmoMedium),
        (GunMedium, AmmoAp),
        (GunPrecision, AmmoMedium),
        (GunHeavy, AmmoHeavy),
        (Art, AmmoArt),
    ] {
        let mut w = World::new(0, 2).unwrap();
        let kit = parts(gun, magazine, true);
        let mut items = w.players[0].allocate(&kit);
        let u = w.players[0]
            .create_unit(items.clone(), pt(0, 0), 0, "Mass")
            .unwrap();
        let part = Item::new(magazine, 100);
        let weapon = gun.gun().unwrap();
        let damage = weapon.against_center(magazine == AmmoAp);
        let shots = div_ceil(w.players[1].center.hp, damage);
        let mags = div_ceil(shots, magazine.capacity());
        let load = carrying::capacity(&u) / part.cm2;
        let kit_mass = fitting::measures(&items).mass;
        items.push(part);
        assert_eq!(fitting::measure(&items).unwrap_err(), "AMMO");
        let time = (shots - 1) * weapon.spec().cycle;
        eprintln!(
            "budget {gun:?} {magazine:?} dmg={damage} hits={shots} total={mags} cap={} mass={} area={} free={} max_spares={load} assembly={kit_mass} lower_ticks={time}",
            magazine.capacity(),
            part.grams,
            part.cm2,
            carrying::capacity(&u)
        );
    }
}
fn div_ceil(n: i64, d: i64) -> i64 {
    (n + d - 1) / d
}

fn run(seed: u64, case: Trial) {
    use Support::*;
    let Trial {
        gun,
        magazine,
        condition,
        extra,
        distance,
        help,
        respond,
    } = case;
    let mut w = World::new(seed, 2).unwrap();
    w.units.clear();
    let target = w.players[1].center;
    let dir = -target.at.y.signum();
    let gun_at = target.at.offset(0, dir * distance);
    let far = gun_at.offset(0, dir * 39000);
    let mut positions = vec![(gun_at, if gun == GunHeavy { 3150 } else { 2320 })];
    if help == Porter {
        positions.push((gun_at.offset(-target.at.x.signum() * 3380, 0), 960))
    }
    if respond.is_some() {
        positions.push((target.at.offset(-target.at.x.signum() * 12000, dir * 29000), 2320))
    }
    if positions
        .iter()
        .any(|&(point, radius)| !legal(point, radius, &w.field.blocks))
    {
        let delay = respond.unwrap_or(-1);
        let hp = target.hp;
        println!(
            "{seed},{gun:?},{magazine:?},{condition},{extra},{distance},{help:?},{delay},false,false,0,0,0,0,0,0,0,0,{hp},0,blocked"
        );
        return;
    }
    let home = w.players[0].center.at;
    if help != NoLink {
        // Only maintain radio along the route. None of the repeaters
        // is allowed to see the target for the gunner.
        let steps = div_ceil(home.dist(far), 56000);
        for i in 1..=steps {
            let at = home.towards(far, home.dist(far) * i / steps);
            assert!(at.dist(target.at) > 68000);
            spawn(&mut w, 0, &defaults()[0].parts, at, 100);
        }
    }
    let id = spawn(
        &mut w,
        0,
        &parts(gun, magazine, !matches!(help, Porter | NoArm)),
        gun_at,
        condition,
    );
    let porter = if help == Porter {
        let partner = gun_at.offset(-target.at.x.signum() * 3380, 0);
        Some(spawn(&mut w, 0, &defaults()[1].parts, partner, 100))
    } else {
        None
    };
    if help == NoArm {
        let item = Item::new(magazine, 100);
        assert!(carrying::load(w.unit(id).unwrap(), item).is_none());
    }
    supplies(&mut w, porter.unwrap_or(id), magazine, extra);
    let scout = matches!(help, Observer | Withdraw).then(|| {
        spawn(
            &mut w,
            0,
            &defaults()[0].parts,
            target.at.offset(0, dir * 23000),
            100,
        )
    });
    let defender = respond.map(|_| {
        spawn(
            &mut w,
            1,
            &defaults()[3].parts,
            target.at.offset(-target.at.x.signum() * 12000, dir * 29000),
            100,
        )
    });
    w.observe();
    let linked = w.unit(id).unwrap().linked;
    let seen = w.players[0].current(target.id).is_some();
    if let Some(unit) = defender {
        w.submit(1, &Order::new(Op::Stop).one(unit)).unwrap();
    }
    let mut shots = 0;
    let mut first = 0;
    let mut last = 0;
    let mut onset = 0;
    let mut return_fire = 0;
    let mut withdrawal = 0;
    let mut last_hit = 0;
    let mut last_hp = target.hp;
    let mut reason = "time";
    let duration = match gun {
        Art => 115,
        GunHeavy => 170,
        GunMedium => 480,
        _ => 600,
    };
    while w.tick < duration * HZ && w.finished.is_none() {
        let now = w.tick;
        if now % BATCH == 0 {
            let Some(u) = w.unit(id) else {
                if w.areas.is_empty() && w.shots.is_empty() {
                    reason = "disabled";
                    break;
                }
                w.step();
                continue;
            };
            let ready = u.rounds() > 0;
            let feeding = u.has(TaskKind::Reload);
            let fire = if gun == Art {
                (!u.has(TaskKind::Salvo)).then(|| Order::new(Op::Salvo).one(id).at(target.at))
            } else {
                (!u.has(TaskKind::Fire)).then(|| Order::new(Op::Attack).one(id).target(target.id))
            };
            if ready
                && !feeding
                && let Some(order) = fire
            {
                if w.players[0].current(target.id).is_none() {
                    reason = if !linked { "radio" } else { "contact" };
                    if w.areas.is_empty() && w.shots.is_empty() {
                        break;
                    }
                } else if let Err(code) = w.submit(0, &order) {
                    reason = code;
                    break;
                }
            }
            if !ready
                && !feeding
                && let Some(a) = porter
            {
                let s = w.unit(a).unwrap();
                if s.program.is_none() && !s.cargo.is_empty() {
                    w.submit(0, &Order::new(Op::Supply).one(a).target(id)).unwrap();
                }
            }
            if !ready
                && w.unit(porter.unwrap_or(id)).is_none_or(|a| a.cargo.is_empty())
                && w.areas.is_empty()
                && w.shots.is_empty()
            {
                reason = "spent";
                break;
            }
            if help == Withdraw && shots >= 4 && withdrawal == 0 {
                let spot = target.at.offset(0, dir * 101000);
                w.submit(0, &Order::new(Op::Move).one(scout.unwrap()).at(spot))
                    .unwrap();
                withdrawal = now;
            }
            if let (Some(delay), Some(ally)) = (respond, defender)
                && onset != 0
                && now >= onset + delay * HZ
                && return_fire == 0
                && w.players[1].current(id).is_some()
            {
                w.submit(1, &Order::new(Op::Attack).one(ally).target(id)).unwrap();
                return_fire = now;
            }
        }
        w.step();
        if let Some(u) = w.unit(id)
            && u.shot > shots
        {
            shots = u.shot;
            if first == 0 {
                first = w.tick
            }
            last = w.tick;
        }
        let hp = w.players[1].center.hp;
        if hp < last_hp {
            if onset == 0 {
                onset = w.tick
            }
            last_hit = w.tick;
            last_hp = hp
        }
    }
    if w.players[1].center.hp <= 0 {
        reason = "win";
    }
    let delay = respond.unwrap_or(-1);
    let hp = w.players[1].center.hp.max(0);
    let end = w.tick;
    let survived = w.unit(id).map_or(0, |u| u.body.hp);
    println!(
        "{seed},{gun:?},{magazine:?},{condition},{extra},{distance},{help:?},{delay},{linked},{seen},{first},{onset},{return_fire},{withdrawal},{shots},{last},{last_hit},{end},{hp},{survived},{reason}"
    );
}

fn main() {
    use Support::*;
    resources();
    let seeds: Vec<u64> = std::env::args()
        .skip(1)
        .map(|s| s.parse().expect("map seed"))
        .collect();
    let seeds = if seeds.is_empty() {
        vec![482731, 0, 1, 7, 17, 73, 137, 2026, 1 << 32, u64::MAX]
    } else {
        seeds
    };
    let close = Trial {
        gun: Art,
        magazine: AmmoArt,
        distance: 40000,
        condition: 100,
        extra: 1,
        help: Cargo,
        respond: None,
    };
    let far = Trial {
        distance: 82000,
        ..close
    };
    let heavy = Trial {
        gun: GunHeavy,
        magazine: AmmoHeavy,
        ..close
    };
    println!(
        "seed,weapon,ammo,condition,spare,distance,support,delay,linked,seen,first,impact,response,withdraw,shots,last,last_impact,end,hp,survivor,reason"
    );
    for seed in seeds {
        for case in [
            Trial {
                help: Alone,
                extra: 0,
                ..close
            },
            close,
            Trial {
                help: NoLink,
                ..close
            },
            Trial {
                help: NoArm,
                extra: 0,
                ..close
            },
            Trial {
                help: Porter,
                ..close
            },
            Trial {
                condition: 99,
                ..close
            },
            Trial {
                condition: 99,
                extra: 2,
                ..close
            },
            Trial {
                condition: 75,
                extra: 2,
                ..close
            },
            far,
            Trial {
                help: Observer,
                ..far
            },
            Trial {
                help: Withdraw,
                ..far
            },
            Trial {
                help: Alone,
                extra: 0,
                ..heavy
            },
            heavy,
            Trial {
                gun: GunMedium,
                magazine: AmmoMedium,
                extra: 6,
                ..close
            },
            Trial {
                gun: GunMedium,
                magazine: AmmoAp,
                extra: 4,
                ..close
            },
        ] {
            run(seed, case)
        }
        for seconds in [0, 20, 40, 60, 65, 68] {
            if seconds == 60 {
                run(
                    seed,
                    Trial {
                        extra: 2,
                        respond: Some(seconds),
                        ..close
                    },
                )
            }
            run(
                seed,
                Trial {
                    respond: Some(seconds),
                    ..close
                },
            )
        }
    }
}
