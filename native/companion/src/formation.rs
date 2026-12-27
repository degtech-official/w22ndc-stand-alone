//! Group motion uses the same orders as human input. Decisions use the
//! player's last observation. Hidden obstacles do not participate in previews.
use crate::controls::{Shape, Step};
use w22_protocol::{
    fitting::Check,
    math::{EDGE, HZ, Id, Pos, div, pt},
    orders::{Op, Order},
    state::{CELL, GRID, TaskKind, Unit, View, Wait},
    terrain::Map,
};

pub fn known(v: &View, p: Pos) -> u8 {
    if !p.valid() {
        return 0;
    }
    let index = |a: i64| (((a + EDGE) / CELL) as usize).min(GRID - 1);
    v.grid
        .get(index(p.y) * GRID + index(p.x))
        .copied()
        .unwrap_or_default()
}
pub fn visible_rocks<'a>(v: &'a View, map: &'a Map) -> impl Iterator<Item = &'a w22_protocol::math::Block> {
    map.rocks.iter().filter(|b| known(v, b.at) != 0)
}
pub fn visible_shafts<'a>(v: &'a View, map: &'a Map) -> impl Iterator<Item = &'a w22_protocol::math::Block> {
    map.shafts.iter().filter(|b| known(v, b.at) != 0)
}
pub fn obstacles<'a>(v: &'a View, map: &'a Map) -> impl Iterator<Item = &'a w22_protocol::math::Block> {
    visible_rocks(v, map).chain(visible_shafts(v, map))
}
fn local(shape: Shape, n: i64, i: i64, gap: i64) -> (i64, i64) {
    match shape {
        Shape::Column => (-i * gap, 0),
        Shape::Line => (0, (2 * i - n + 1) * gap / 2),
        Shape::Wedge => {
            let row = (i + 1) / 2;
            (-row * gap, (if i % 2 == 1 { 1 } else { -1 }) * row * gap)
        }
        Shape::Square => {
            let width = (n - 1).isqrt() + 1;
            (-(i / width) * gap, (2 * (i % width) - width + 1) * gap / 2)
        }
    }
}
/// Translate the entire formation at a boundary instead of piling multiple
/// destinations onto the last valid coordinate.
fn positions(shape: Shape, n: usize, at: Pos, dir: Pos, gap: i64, radius: i64) -> Check<Vec<Pos>> {
    if !(1..=32).contains(&n) {
        return Err("SIZE");
    }
    let (x, y) = if dir == Pos::default() {
        (0, 1000)
    } else {
        (dir.x * 1000, dir.y * 1000)
    };
    let d = pt(x, y).dist(Pos::default()).max(1);
    let mut output = Vec::with_capacity(n);
    let mut min = pt(i64::MAX, i64::MAX);
    let mut max = pt(i64::MIN, i64::MIN);
    for rank in 0..n {
        let (a, b) = local(shape, n as i64, rank as i64, gap);
        let p = at.offset(div(x * a - y * b, d), div(y * a + x * b, d));
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
        output.push(p);
    }
    let bound = EDGE - radius - 100;
    if max.x - min.x > bound * 2 || max.y - min.y > bound * 2 {
        return Err("POINT");
    }
    let dx = 0.clamp(-bound - min.x, bound - max.x);
    let dy = 0.clamp(-bound - min.y, bound - max.y);
    for p in &mut output {
        *p = p.offset(dx, dy)
    }
    Ok(output)
}
#[derive(Debug)]
pub struct Escort {
    pub ids: Vec<Id>,
    pub slots: Vec<Pos>,
    shape: Shape,
    spacing: i64,
    radius: i64,
    limit: i64,
    start: Pos,
    goal: Pos,
    dir: Pos,
    stage: i64,
    stages: i64,
    issued: i64,
    ground: bool,
}
impl Escort {
    pub fn last(&self) -> bool {
        self.stage == self.stages
    }
    pub fn destination(&self) -> Check<Vec<Pos>> {
        positions(
            self.shape,
            self.ids.len(),
            self.goal,
            self.dir,
            self.spacing,
            self.radius,
        )
    }
    pub fn issue(&self) -> Vec<Order> {
        self.ids
            .iter()
            .zip(&self.slots)
            .map(|(&id, &to)| Order {
                limit: self.limit,
                ..Order::new(Op::Move).one(id).at(to)
            })
            .collect()
    }
    fn place(&mut self, v: &View, map: &Map) -> Check {
        let at = self.start.offset(
            div((self.goal.x - self.start.x) * self.stage, self.stages),
            div((self.goal.y - self.start.y) * self.stage, self.stages),
        );
        // The last formation faces the gesture. Intermediate checkpoints
        // face along the route.
        let shape = self.shape;
        let direction = if self.last() {
            self.dir
        } else {
            pt(self.goal.x - self.start.x, self.goal.y - self.start.y)
        };
        let slots = positions(shape, self.ids.len(), at, direction, self.spacing, self.radius)?;
        let blocked = |point: Pos| {
            v.shop.yard.contains(point, self.radius)
                || v.shops.iter().any(|b| b.shop.yard.contains(point, self.radius))
                || v.center.at.dist(point) < self.radius + v.center.radius
                || obstacles(v, map).any(|b| b.contains(point, self.radius))
        };
        let mut layout = slots;
        // A column is temporary. Re-evaluate the requested shape after each
        // rendezvous. Never use an unseen rock to decide when to change shape.
        if self.ground && !self.last() && layout.iter().copied().any(blocked) {
            let mut found = false;
            for k in [0, 1, -1, 2, -2, 3, -3] {
                let dx = if direction.y.abs() > direction.x.abs() {
                    self.spacing * k
                } else {
                    0
                };
                let dy = if dx == 0 { self.spacing * k } else { 0 };
                let candidate = positions(
                    Shape::Column,
                    self.ids.len(),
                    at.offset(dx, dy),
                    direction,
                    self.spacing,
                    self.radius,
                )?;
                if !candidate.iter().copied().any(blocked) {
                    layout = candidate;
                    found = true;
                    break;
                }
            }
            if !found {
                layout = positions(
                    self.shape,
                    self.ids.len(),
                    self.goal,
                    self.dir,
                    self.spacing,
                    self.radius,
                )?;
                self.stage = self.stages
            }
        }
        if self.ground && self.last() && layout.iter().copied().any(blocked) {
            return Err("PATH");
        }
        self.slots = layout;
        self.issued = v.tick;
        Ok(())
    }
    /// The caller drops this object on a manual override, revocation or undo.
    pub fn advance(&mut self, v: &View, map: &Map) -> Check<Vec<Order>> {
        if self.last() || v.tick - self.issued < HZ {
            return Ok(vec![]);
        }
        let mut ready = true;
        for (&id, &to) in self.ids.iter().zip(&self.slots) {
            let u = v.unit(id).ok_or("OWNERSHIP")?;
            if !u.linked {
                return Err("RADIO");
            }
            if u.body.at.dist(to) > self.radius.max(1100) {
                let moving = u
                    .queue
                    .iter()
                    .any(|t| t.kind == TaskKind::Move && t.to == Some(to));
                if !moving && v.tick - self.issued > 4 * HZ {
                    return Err("ORDER");
                }
                if u.energy == 0 {
                    return Err("POWER");
                }
                if v.tick - self.issued > 16 * HZ
                    && matches!(u.blocked, Wait::Traffic | Wait::Path | Wait::Slope)
                {
                    return Err("PATH");
                }
                if v.tick - self.issued > 75 * HZ {
                    return Err("PATH");
                }
                ready = false
            }
        }
        if !ready {
            return Ok(vec![]);
        }
        self.stage += 1;
        self.place(v, map)?;
        Ok(self.issue())
    }
}
pub fn prepare(
    v: &View,
    map: &Map,
    units: &[&Unit],
    goal: Pos,
    direction: Option<Pos>,
    step: &Step,
) -> Check<Escort> {
    if units.is_empty() || units.len() > 32 {
        return Err("SIZE");
    }
    let count = units.len() as i64;
    let start = pt(
        units.iter().map(|u| u.body.at.x).sum::<i64>() / count,
        units.iter().map(|u| u.body.at.y).sum::<i64>() / count,
    );
    let radius = units.iter().map(|u| u.body.radius).max().unwrap_or(0);
    let spacing = (step.gap.unwrap_or(6) * 1000).max(2 * radius + 700);
    let wait = step.wait.unwrap_or(true);
    let dist = start.dist(goal);
    let width = spacing * count;
    let span = 24000.max(width);
    let stages = if wait && count > 1 {
        ((dist + span - 1) / span).clamp(1, 48)
    } else {
        1
    };
    let mut escort = Escort {
        ids: units.iter().map(|u| u.body.id).collect(),
        slots: vec![],
        shape: step.shape.unwrap_or_default(),
        spacing,
        radius,
        limit: if wait {
            units.iter().map(|u| u.speed).min().unwrap_or(0).clamp(1, 8000)
        } else {
            0
        },
        start,
        goal,
        dir: direction.unwrap_or(pt(goal.x - start.x, goal.y - start.y)),
        stage: 1,
        stages,
        issued: v.tick,
        ground: units.iter().any(|u| !u.body.air),
    };
    escort.place(v, map)?;
    // Assign the closest still-free unit, then keep ranks for the whole trip.
    let mut free = units.to_vec();
    for (slot, id) in escort.slots.iter().zip(&mut escort.ids) {
        let index = free
            .iter()
            .enumerate()
            .min_by_key(|(_, u)| (u.body.at.range2(*slot), u.body.id))
            .unwrap()
            .0;
        *id = free.swap_remove(index).body.id
    }
    Ok(escort)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slots_do_not_collapse_at_map_edges_or_on_short_drags() {
        for n in 1..=32 {
            for shape in [Shape::Line, Shape::Wedge, Shape::Column, Shape::Square] {
                for dir in [pt(0, 0), pt(1, 1), pt(-6800, 3900)] {
                    let slots = positions(shape, n, pt(384000, 384000), dir, 7000, 3150).unwrap();
                    for (i, p) in slots.iter().enumerate() {
                        assert_eq!(*p, p.bounded(3150));
                        assert!(slots[..i].iter().all(|other| p.dist(*other) > 6300))
                    }
                }
            }
        }
    }
}
