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
    let desired = [
        (AmmoLight, 3),
        (Jet, usize::from(reinforce)),
        (Locator, usize::from(reinforce)),
        (Cell, usize::from(reinforce)),
        (Cpu, usize::from(reinforce)),
        (Wave, usize::from(reinforce)),
        (HullS, usize::from(reinforce)),
        (GunLight, usize::from(fighters < 4)),
        (
            ConveyorComponents,
            usize::from(v.tier == 0 && v.stats.gathered > 220),
        ),
        (
            AmmoMedium,
            2 * usize::from(v.tier > 0 && (escort || count(GunMedium) > 0)),
        ),
        (
            GunMedium,
            usize::from(
                v.tier > 0
                    && count(HullM) > 0
                    && count(LeftMedium) > 0
                    && count(RightMedium) > 0
                    && count(TractionCell) > 0
                    && count(MotorHeavy) > 1,
            ),
        ),
        (GunLight, 2 * usize::from(fighters < 7)),
        (AmmoLight, 8),
        (AmmoMedium, 4 * usize::from(v.tier > 0 && escort)),
    ];
    let (kind, _) = desired.into_iter().find(|&(part, n)| n > 0 && count(part) < n)?;
    let needed = kind.spec();
    if v.metal >= needed.metal && v.electronics >= needed.electronics {
        return Some(Order::new(Op::Make).part(kind));
    }
    let missing_metal = v.metal < needed.metal;
    let spare = v
        .warehouse
        .iter()
        .filter(|k| {
            !k.kind.spec().unique
                && !reserved.iter().any(|o| o.items.contains(&k.id))
                && (!k.acceptable()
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
        if collectors == 0 {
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
