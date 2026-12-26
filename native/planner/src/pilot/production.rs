//! Priorities in the workshop depend on missing equipment and replacements.
use crate::selection::{Locks, choose};
use w22_protocol::{
    catalog::*,
    orders::{Op, Order},
    state::*,
};

fn has(stock: &[Item], items: &[Part]) -> bool {
    let mut have = [0; PARTS.len()];
    for k in stock.iter().filter(|k| k.acceptable()) {
        have[k.kind as usize] += 1
    }
    items.iter().all(|&k| {
        let n = &mut have[k as usize];
        *n -= 1;
        *n >= 0
    })
}

fn ground_crew(v: &View) -> bool {
    v.units.iter().any(|u| {
        u.linked && u.online() && u.body.weapon.is_none() && !u.body.air && u.component(Part::Manipulator)
    })
}

// Every job spends the same named items and raw materials as a human player.
pub(super) fn recycle(v: &View, missing: usize, fighters: usize, reserved: &[Order]) -> Option<Order> {
    use Part::*;
    if v.recycler.as_ref()?.job.is_some() || v.queue.iter().any(|j| matches!(j.op, Op::Make | Op::Scrap)) {
        return None;
    }
    let mut stock = [0usize; PARTS.len()];
    for k in v.warehouse.iter().filter(|k| k.acceptable()) {
        stock[k.kind as usize] += 1;
    }
    let count = |kind: Part| stock[kind as usize];
    let escort = v
        .units
        .iter()
        .any(|u| u.linked && u.body.weapon == Some(Weapon::Medium));
    let reinforce = missing > 0 || fighters < 7;
    let active = super::assault::established(v);
    let heavy = active
        && v.tier > 0
        && v.units
            .iter()
            .any(|u| u.linked && u.body.weapon == Some(Weapon::Art));
    let artillery = active && v.tier > 0 && (heavy || count(Art) > 0);
    let replace = active && !ground_crew(v);
    let tracked = v.tier > 0
        && count(LeftMedium) > 0
        && count(RightMedium) > 0
        && count(TractionCell) > 0
        && count(MotorHeavy) > 1;
    let chassis = tracked && count(HullM) > 0;
    let desired = [
        (Manipulator, 2 * usize::from(replace)),
        (MotorLight, usize::from(replace)),
        (LeftLight, usize::from(replace)),
        (RightLight, usize::from(replace)),
        (HullS, usize::from(replace)),
        (AmmoLight, if active && missing > 0 { 1 } else { 3 }),
        (Jet, usize::from(reinforce)),
        (Locator, usize::from(reinforce)),
        (Cell, usize::from(reinforce)),
        (Cpu, usize::from(reinforce)),
        (Wave, usize::from(reinforce)),
        (
            HullS,
            usize::from(reinforce && (!active || missing == 0 || count(HullXs) == 0)),
        ),
        (GunLight, usize::from(fighters < 4)),
        (AmmoArt, 2 * usize::from(artillery)),
        (
            ConveyorComponents,
            usize::from(v.tier == 0 && v.stats.gathered > 220),
        ),
        (
            AmmoMedium,
            2 * usize::from(v.tier > 0 && (escort || count(GunMedium) > 0)),
        ),
        (GunMedium, usize::from(chassis)),
        (
            Art,
            usize::from(active && chassis && !heavy && escort && !artillery && v.stats.gathered > 420),
        ),
        (GunLight, 2 * usize::from(fighters < 7)),
        (
            HullM,
            usize::from(active && tracked && !heavy && count(Art) > 0 && v.stats.gathered > 400),
        ),
        (
            AmmoHeavy,
            2 * usize::from(
                v.tier >= 2
                    && (count(GunHeavy) > 0
                        || v.units
                            .iter()
                            .any(|u| u.linked && u.body.weapon == Some(Weapon::Heavy))),
            ),
        ),
        (AmmoLight, 8),
        (AmmoMedium, 4 * usize::from(v.tier > 0 && escort)),
    ];
    let (kind, _) = desired.into_iter().find(|&(part, n)| n > 0 && count(part) < n)?;
    let needed = kind.spec();
    if v.metal >= needed.metal && v.electronics >= needed.electronics {
        return Some(Order::new(Op::Make).part(kind));
    }
    let missing_metal = v.metal < needed.metal;
    let reserve = |part| {
        if active && missing > 0 && missing_metal && count(part) > 2 {
            match part {
                LeftLight | RightLight | LeftMedium | RightMedium | MotorLight | TractionCell
                | Manipulator => return true,
                _ => {}
            }
        }
        false
    };
    let spare = v
        .warehouse
        .iter()
        .filter(|k| {
            !k.kind.spec().unique
                && !reserved.iter().any(|o| o.items.contains(&k.id) || o.item == k.id)
                && !v.units.iter().any(|u| {
                    u.program
                        .is_some_and(|p| p.op == Op::LoadId && p.work.item == k.id)
                })
                && !(active
                    && k.acceptable()
                    && (k.kind == Art
                        || k.kind == AmmoArt && count(AmmoArt) <= 3
                        || matches!(k.kind, AntiAir | AmmoAa) && count(k.kind) <= 1))
                && (!k.acceptable()
                    || reserve(k.kind)
                    || active
                        && v.tier > 0
                        && ((missing > 0
                            && matches!(k.kind, AmmoLight | GunLight | AmmoMedium | AmmoHeavy)
                            && count(k.kind) > 5)
                            || (matches!(k.kind, LeftLarge | RightLarge) && count(k.kind) > 2)
                            || k.kind == ConveyorComponents
                            || (k.kind == Plate && count(Plate) > 2))
                    || matches!(
                        k.kind,
                        AntiAir | AmmoAa | Contact | Drop | PlateLight | Tool | Art | AmmoArt | GunPrecision
                    )
                    || count(k.kind) > 5
                        && !matches!(k.kind, AmmoLight | GunLight | Jet | AmmoMedium | GunMedium))
        })
        .max_by_key(|k| {
            let (m, e) = salvage(k);
            (
                // Preserve two replacement chassis sets. Draw on other spares
                // only when normal salvage cannot restore a severed link.
                !(k.acceptable() && reserve(k.kind) && count(k.kind) <= 5),
                (if missing_metal { m } else { e }) * 1000 / k.kind.spec().cut,
                k.id,
            )
        })?;
    Some(Order {
        item: spare.id,
        ..Order::new(Op::Scrap)
    })
}

pub(super) fn build(v: &View, missing: usize, fighters: usize, out: &mut Vec<Order>) {
    if v.lines.iter().any(|l| l.job.is_none())
        && !v.queue.iter().any(|j| !matches!(j.op, Op::Make | Op::Scrap))
    {
        let projects = defaults();
        let mut plans = Vec::new();
        let collectors = v
            .units
            .iter()
            .filter(|u| u.linked && u.online() && u.body.weapon.is_none() && u.component(Part::Manipulator))
            .count();
        let active = super::assault::established(v);
        if collectors == 0 || (active && !ground_crew(v)) {
            plans.push(projects[1].clone())
        }
        if collectors == 1 && v.stats.gathered > 120 {
            let mut flight = projects[1].clone();
            flight.name = "Сборщик воздушный S".into();
            flight.parts = vec![
                Part::HullS,
                Part::Cell,
                Part::Cpu,
                Part::Wave,
                Part::Jet,
                Part::Manipulator,
                Part::Manipulator,
            ];
            plans.push(flight);
        }
        let owns = |w: Weapon| {
            v.units
                .iter()
                .any(|u| u.body.weapon == Some(w) && u.linked && u.online())
        };
        if active && fighters < 2 && missing <= 4 && (fighters == 0 || missing <= 2) {
            plans.push(projects[2].clone());
        }
        if active
            && fighters > 0
            && !owns(Weapon::Aa)
            && v.contacts
                .iter()
                .any(|c| c.visible && c.body.air && c.body.at.dist(v.home.at) < 155000)
        {
            let mut aa = projects[1].clone();
            aa.name = "Зенитный дрон S".into();
            aa.parts.retain(|p| *p != Part::Manipulator);
            aa.parts.extend([Part::AntiAir, Part::AmmoAa]);
            plans.push(aa);
        }
        if missing > 0 {
            let mut twin = projects[0].clone();
            twin.parts.push(Part::Cell);
            plans.push(twin);
            plans.push(projects[0].clone());
            let mut heavy = projects[0].clone();
            heavy.parts[0] = Part::HullS;
            heavy.name = "Связной S".into();
            plans.push(heavy)
        }
        if active && v.tier >= 2 && !owns(Weapon::Heavy) {
            let mut tank = projects[4].clone();
            tank.parts.push(Part::Manipulator);
            let mut armour = tank.clone();
            armour.parts.push(Part::Plate);
            plans.extend([armour, tank, projects[4].clone()]);
        }
        if active && v.tier > 0 && !owns(Weapon::Art) && (owns(Weapon::Medium) || v.stats.gathered > 500) {
            let mut gun = projects[3].clone();
            gun.parts
                .retain(|p| p.gun().is_none() && !p.ammo() && *p != Part::Manipulator);
            gun.parts.extend([Part::Art, Part::AmmoArt, Part::Manipulator]);
            gun.name = "Артиллерия M".into();
            plans.push(gun)
        }
        if v.tier > 0
            && v.units
                .iter()
                .filter(|u| u.body.weapon == Some(Weapon::Medium) && u.linked)
                .count()
                < 4
        {
            let mut tank = projects[3].clone();
            tank.parts.push(Part::Plate);
            let mut armored = tank.clone();
            armored.parts.push(Part::Plate);
            plans.push(armored);
            plans.push(tank);
            plans.push(projects[3].clone());
        }
        if fighters < 7 {
            plans.push(projects[2].clone())
        }
        if v.recycler.is_none() && has(&v.warehouse, RECYCLER) {
            out.push(Order::new(Op::InstallRecycler))
        } else if let Some(order) = plans
            .iter()
            .find_map(|b| choose(b, &v.warehouse, v.tier, &Locks::new()).order(b).ok())
        {
            out.push(order)
        }
    }
}
