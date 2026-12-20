use w22_protocol::{
    catalog::Part,
    math::*,
    orders::{Op, Order},
    state::View,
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

pub fn deploy(v: &View, ids: &[Id], goal: Pos) -> Vec<Order> {
    let mut free = v
        .units
        .iter()
        .filter(|u| ids.contains(&u.body.id) && u.body.air && u.linked && u.component(Part::Locator))
        .collect::<Vec<_>>();
    let mut out = Vec::new();
    for at in positions(v.home.at, goal) {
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
