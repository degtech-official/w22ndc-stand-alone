//! A point picked with the mouse is a destination for the group. Give each
//! machine room to stop there, without imposing formation speed or checkpoints.
use w22_protocol::{
    math::{Block, EDGE, Id, Pos, pt, sq},
    orders::Order,
    state::{TaskKind, View},
};

fn places(aim: Pos, n: usize, radius: i64, mut clear: impl FnMut(Pos) -> bool) -> Vec<Pos> {
    let pitch = radius * 2 + 900;
    let bound = EDGE - radius - 100;
    let mut spots = Vec::with_capacity(n);
    let mut ring = Vec::new();
    // Include enough rings for a corner of the map and a blocked centre.
    let reach = (n as i64).isqrt() + 1 + (18000 + pitch - 1) / pitch;
    for r in 0..=reach {
        ring.clear();
        for x in -r..=r {
            if x.abs() == r {
                for y in -r..=r {
                    ring.push((x, y));
                }
            } else {
                ring.push((x, r));
                if r != 0 {
                    ring.push((x, -r));
                }
            }
        }
        ring.sort_unstable_by_key(|&(x, y)| (x * x + y * y, x, y));
        for &(x, y) in &ring {
            let place = aim.offset(x * pitch, y * pitch);
            if place.x.abs() > bound || place.y.abs() > bound || !clear(place) {
                continue;
            }
            spots.push(place);
            if spots.len() == n {
                return spots;
            }
        }
    }
    spots
}

fn assign(mut units: Vec<(Id, Pos)>, mut places: Vec<Pos>, aim: Pos) -> Vec<(Id, Pos)> {
    let mut out = Vec::with_capacity(units.len());
    let n = units.len() as i64;
    let from = pt(
        units.iter().map(|u| u.1.x).sum::<i64>() / n,
        units.iter().map(|u| u.1.y).sum::<i64>() / n,
    );
    let ahead = |at: Pos| (at.x - aim.x) * (aim.x - from.x) + (at.y - aim.y) * (aim.y - from.y);
    // Assign the furthest points first so a trailing unit is not forced to
    // drive through a row of allies that have already stopped.
    places.sort_unstable_by_key(|&p| (std::cmp::Reverse(ahead(p)), p.x, p.y));
    for p in places {
        let closest = units
            .iter()
            .enumerate()
            .min_by_key(|(_, (id, at))| (p.range2(*at), *id))
            .unwrap()
            .0;
        out.push((units.swap_remove(closest).0, p));
    }
    out
}

pub(super) fn destinations<'a>(
    v: &View,
    seen: impl Iterator<Item = &'a Block>,
    order: &Order,
) -> Option<Vec<(Id, Pos)>> {
    let aim = order.point()?;
    let mut ids = order.units.clone();
    ids.sort_unstable();
    ids.dedup();
    let mut units = Vec::with_capacity(ids.len());
    let mut radius = 0;
    let mut ground = false;
    let mut obstacles = Vec::new();
    for u in &v.units {
        let b = u.body;
        if ids.binary_search(&b.id).is_ok() {
            radius = radius.max(b.radius);
            ground |= !b.air;
            let from = if order.append {
                u.queue
                    .iter()
                    .rev()
                    .find(|t| t.kind == TaskKind::Move)
                    .and_then(|t| t.to)
                    .unwrap_or(b.at)
            } else {
                b.at
            };
            units.push((b.id, from));
        } else if u.linked && !u.has(TaskKind::Move) {
            obstacles.push((b.at, b.radius));
        }
    }
    if units.len() != ids.len() || units.is_empty() {
        return None;
    }
    obstacles.extend(
        v.contacts
            .iter()
            .filter(|c| c.visible)
            .map(|c| (c.body.at, c.body.radius)),
    );
    if ground {
        obstacles.push((v.center.at, v.center.radius));
    }
    let rocks: Vec<_> = if ground { seen.collect() } else { vec![] };
    let safe = |p: Pos| {
        let margin = radius + 180;
        (!ground
            || (!v.shop.yard.contains(p, margin)
                && !v.shops.iter().any(|b| b.shop.yard.contains(p, margin))
                && !rocks.iter().any(|b| b.contains(p, margin))))
            && obstacles
                .iter()
                .all(|&(other, r)| other.range2(p) > sq(r + margin))
    };
    let slots = places(aim, units.len(), radius, safe);
    (slots.len() == units.len()).then(|| assign(units, slots, aim))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_whole_army_fits_even_at_a_corner() {
        for radius in [560, 960, 2320, 3150] {
            for at in [pt(0, 0), pt(-EDGE, EDGE), pt(EDGE, EDGE), pt(EDGE, -EDGE)] {
                let target = places(at, 420, radius, |p| p.dist(at) > 9500);
                assert_eq!(target.len(), 420);
                for (i, p) in target.iter().enumerate() {
                    assert!(p.x.abs() <= EDGE - radius && p.y.abs() <= EDGE - radius);
                    assert!(target[..i].iter().all(|q| q.range2(*p) > sq(2 * radius)));
                }
            }
        }
    }
    #[test]
    fn leading_vehicle_gets_the_far_slot_regardless_of_selection_order() {
        let leading = pt(102000, 0);
        let back = pt(98000, 0);
        let a = vec![(2, pt(16000, 0)), (1, pt(12000, 0))];
        let mut units = a;
        let to = assign(units.clone(), vec![back, leading], pt(100000, 0));
        assert_eq!(to, [(2, leading), (1, back)]);
        units.reverse();
        assert_eq!(assign(units, vec![leading, back], pt(100000, 0)), to);
    }
}
