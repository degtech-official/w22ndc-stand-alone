use w22_protocol::{
    catalog::Part,
    math::*,
    orders::{Op, Order},
    state::{TaskKind, View},
};

/// Leave steering room for a passing drone and for small changes of height.
pub const HOP: i64 = 62000;
pub fn positions(origin: Pos, goal: Pos) -> Vec<Pos> {
    let d = origin.dist(goal);
    if d <= HOP {
        return Vec::new();
    }
    let legs = (d + HOP - 1) / HOP;
    (1..legs).map(|i| origin.towards(goal, (d * i) / legs)).collect()
}

/// Anchor on an existing, stationary branch that will stay connected
/// when the selected aircraft leave. Preview and actual orders share it.
pub fn origin(v: &View, ids: &[Id], goal: Pos) -> Pos {
    let home = v.home.at;
    v.units
        .iter()
        .filter(|u| {
            if u.body.at.range2(goal) >= home.range2(goal) {
                return false;
            }
            let mut node = *u;
            for _ in 0..v.units.len() {
                if !node.online()
                    || !node.linked
                    || node.body.riding != 0
                    || !node.component(Part::Locator)
                    || node.has(TaskKind::Move)
                    || (node.body.air && ids.contains(&node.body.id))
                {
                    return false;
                }
                if node.relay == v.center.id {
                    return true;
                }
                let Some(parent) = v.unit(node.relay) else {
                    return false;
                };
                node = parent;
            }
            false
        })
        .min_by_key(|u| (u.body.at.range2(goal), u.body.id))
        .map_or(home, |u| u.body.at)
}

pub fn deploy(v: &View, ids: &[Id], goal: Pos) -> Vec<Order> {
    let mut free = v
        .units
        .iter()
        .filter(|u| {
            ids.contains(&u.body.id)
                && u.body.air
                && u.linked
                && u.online()
                && u.body.riding == 0
                && u.component(Part::Locator)
        })
        .collect::<Vec<_>>();
    let mut out = Vec::new();
    for at in positions(origin(v, ids, goal), goal) {
        let Some((i, _)) = free
            .iter()
            .enumerate()
            .min_by_key(|(_, u)| (u.body.at.range2(at), u.body.id))
        else {
            break;
        };
        let u = free.remove(i);
        out.push(Order {
            z: Some(24000),
            ..Order::new(Op::Move).one(u.body.id).at(at)
        });
    }
    out
}
