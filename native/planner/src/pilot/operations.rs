//! Match existing radio posts before sending replacements into the field.
use crate::relay;
use w22_protocol::{
    catalog::Part,
    math::*,
    orders::{Op, Order},
    state::*,
};
// Fly in a separate corridor in each direction, away from head-on traffic.
// Stagger the ends less to retain radio margin at both command centres.
pub(super) fn aside(at: Pos, origin: Pos, goal: Pos, distance: i64) -> Pos {
    let d = origin.dist(goal).max(1);
    at.offset(
        div((goal.y - origin.y) * distance, d),
        div((origin.x - goal.x) * distance, d),
    )
}
fn corridor(origin: Pos, goal: Pos) -> Vec<Pos> {
    let mut line = relay::positions(origin, goal);
    let len = line.len();
    for (i, p) in line.iter_mut().enumerate() {
        let offset = if i == 0 || i + 1 == len { 20600 } else { 37100 };
        *p = aside(*p, origin, goal, offset)
    }
    line
}
pub(super) fn moving(u: &Unit) -> Option<&Task> {
    u.queue.iter().find(|t| t.kind == TaskKind::Move)
}
pub(super) fn fly(id: Id, at: Pos) -> Order {
    Order {
        z: Some(24000),
        ..Order::new(Op::Move).one(id).at(at)
    }
}
pub(super) fn docked(v: &View, u: &Unit) -> bool {
    v.shop.lanes.iter().any(|l| l.at.range2(u.body.at) <= sq(15000))
}
fn relay_unit(u: &Unit) -> bool {
    u.body.air
        && u.program.is_none()
        && u.body.weapon.is_none()
        && u.component(Part::Locator)
        && u.component(Part::Jet)
        && u.linked
        && u.online()
}

// Clear the apron left by the straight launch order. Staging positions are
// outside the collector's approach. Release the lane even during a radio cut.
pub(super) fn clear_lane(v: &View, u: &Unit, out: &mut Vec<Order>) {
    let b = u.body;
    if u.program.is_some() || !u.linked || !u.online() || out.iter().any(|o| o.units.contains(&b.id)) {
        return;
    }
    let lane = &v.shop.lanes[0];
    let standby = lane.exit.offset(0, -v.home.sy * 11500);
    if b.at.dist(standby) > 7500 {
        return;
    }
    if let Some(task) = moving(u)
        && (!task.automatic
            || task.to != Some(standby)
            || (task.wait != Wait::Traffic && b.at.dist(standby) > 2000))
    {
        return;
    }
    let pitch = if b.air { 3100 } else { 7800 };
    for k in 0..28 {
        let at = standby.offset(
            v.home.sx * (9900 + (k % 7) * pitch),
            v.home.sy * (3200 - (k / 7) * pitch),
        );
        if v.units.iter().any(|d| {
            d.linked
                && d.body.air == b.air
                && (d.body.at.dist(at) < d.body.radius + b.radius + 250
                    || d.queue
                        .iter()
                        .any(|t| t.kind == TaskKind::Move && t.to == Some(at)))
        }) {
            continue;
        }
        out.push(Order::new(Op::Move).one(b.id).at(at));
        break;
    }
}

pub(super) fn link_plan(v: &View, goal: Pos, out: &mut Vec<Order>) -> (usize, usize) {
    let home = v.home.at;
    let mut posts = vec![home.offset(v.home.sx * 3000, -v.home.sy * 6100)];
    posts.extend(corridor(home, goal));
    let mut reserves: Vec<_> = v.units.iter().filter(|u| relay_unit(u)).collect();
    let mut occupied = vec![None; posts.len()];
    // Match posts before allocating replacements. Losing the first hop must
    // not cause all surviving drones to shift one post towards home.
    for (i, at) in posts.iter().enumerate() {
        let found = reserves
            .iter()
            .enumerate()
            .filter(|(_, u)| {
                u.energy * 100 >= u.max_energy * 11
                    && (u.body.at.dist(*at) < 3200
                        || moving(u).is_some_and(|t| t.to.is_some_and(|to| to.dist(*at) < 3000)))
            })
            .min_by_key(|(_, u)| (u.body.at.range2(*at), u.body.id));
        if let Some((j, _)) = found {
            occupied[i] = Some(reserves.remove(j));
        }
    }

    reserves.retain(|u| {
        if u.energy * 100 < u.max_energy * 15 || u.charging && u.energy * 100 < u.max_energy * 70 {
            if !u.charging {
                out.push(Order::new(Op::Return).one(u.body.id));
            }
            false
        } else {
            true
        }
    });
    let missing = occupied
        .iter()
        .filter(|u| u.is_none())
        .count()
        .saturating_sub(reserves.len());
    let mut ready = 0;
    let mut en_route = 0;
    let limit = if super::assault::established(v) { 3 } else { 1 };
    for (i, at) in posts.iter().enumerate() {
        if let Some(u) = occupied[i] {
            if u.body.at.dist(*at) < 3200 {
                if en_route == 0 {
                    ready += 1;
                }
                continue;
            }
            if u.blocked == Wait::Traffic && v.tick % (5 * HZ) == 0 {
                let lateral = (u.body.id % 2 * 2 - 1) * 2400;
                let shift = aside(*at, home, goal, lateral);
                out.push(fly(u.body.id, shift));
            }
            // Relay flights can overlap. Count only an unbroken chain of
            // occupied posts as ready for the strike group.
            en_route += 1;
            if en_route >= limit || u.blocked == Wait::Traffic {
                break;
            }
            continue;
        }
        if let Some((j, _)) = reserves
            .iter()
            .enumerate()
            .min_by_key(|(_, u)| (u.body.at.range2(*at), u.body.id))
        {
            let u = reserves.remove(j);
            // The first travel leg belongs to the workshop, let it clear
            // the doorway before assigning a forward position.
            if moving(u).is_none() || u.blocked == Wait::Traffic || !docked(v, u) {
                out.push(fly(u.body.id, *at));
            }
        }
        break;
    }
    (missing, posts.len() - ready)
}
pub(super) fn strike(v: &View, u: &Unit, goal: Pos, gaps: usize, out: &mut Vec<Order>) {
    let b = u.body;
    let at = b.at;
    let home = v.home.at;
    let order = |op| Order::new(op).one(b.id);
    if u.program.is_some() {
        return;
    }
    if u.total_rounds() + u.reserve() == 0 || u.energy * 100 < u.max_energy * 16 {
        // A manual fire order may still include pursuit. End that order
        // before a trip to the depot so it cannot pull the unit back out.
        if u.queue.iter().any(|t| t.kind == TaskKind::Fire && !t.automatic) {
            out.push(order(Op::Stop));
        }
        if !docked(v, u) || (u.body.air && u.body.lift > 100 && moving(u).is_none()) {
            out.push(order(Op::Return));
        }
        return;
    }
    if u.charging && u.energy * 100 < u.max_energy * 40 {
        return;
    }
    let d = at.dist(goal);
    if let Some(c) = v
        .contacts
        .iter()
        .find(|c| c.visible && c.body.is_center() && c.body.at == goal && d < u.reach + 21000)
    {
        if !u
            .queue
            .iter()
            .any(|t| t.kind == TaskKind::Fire && t.target == c.body.id)
        {
            out.push(order(Op::Attack).target(c.body.id))
        }
        return;
    }
    if moving(u).is_some() && u.blocked != Wait::Traffic {
        return;
    }
    if gaps > 1 && at.dist(home) < 110000 || gaps > 0 && d < 80000 {
        return;
    }
    let spread = (b.id % 9 - 4) * 3300;
    let final_at = aside(goal.towards(home, 22700), home, goal, spread);
    if d < 29200 {
        return;
    }
    if !b.air {
        if d > 49200 {
            out.push(order(Op::Move).at(aside(goal.towards(home, 43900), home, goal, 11000 + spread)));
        }
        return;
    }
    if let Some(t) = moving(u)
        && t.to == Some(final_at)
    {
        return;
    }
    if at.dist(home) < 80000 {
        let at = aside(
            home.towards(goal, home.dist(goal) / 2),
            home,
            goal,
            45800 + spread,
        );
        out.push(fly(b.id, at));
        out.push(Order {
            append: true,
            ..fly(b.id, final_at)
        });
    } else {
        out.push(fly(b.id, final_at));
    }
}
