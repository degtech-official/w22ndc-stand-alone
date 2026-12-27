use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};
use w22_protocol::{
    catalog::*,
    fitting::{Check, Kit, inspect, measure},
    math::Id,
    orders::Order,
};

pub type Locks = BTreeMap<usize, Id>;
#[derive(Clone, Debug)]
pub struct Choice {
    pub slots: Vec<Option<Item>>,
    pub missing: Vec<Part>,
    pub status: Check<Kit>,
}
impl Choice {
    pub fn assigned(&self) -> Locks {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(i, k)| Some((i, k.as_ref()?.id)))
            .collect()
    }
    pub fn order(&self, project: &Blueprint) -> Check<Order> {
        self.status?;
        let ids = self
            .slots
            .iter()
            .map(|k| k.as_ref().map(|p| p.id).ok_or("RESERVED"))
            .collect::<Check<Vec<_>>>()?;
        Ok(Order::build(ids, project.name.clone()))
    }
}

fn area(k: &Item) -> i64 {
    if k.kind.hull().is_some() { 0 } else { k.cm2 }
}
fn rank(k: &Item) -> (i64, i64, i64, Reverse<Id>) {
    (k.condition, k.energy(), k.rounds, Reverse(k.id))
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Score(i64, i64, i64, i64, Reverse<Vec<Id>>);
fn quality(slots: &[Option<Item>]) -> Score {
    let mut score = Score(100, 0, 0, 0, Reverse(Vec::with_capacity(slots.len())));
    for k in slots.iter().flatten() {
        score.0 = score.0.min(k.condition);
        score.1 += k.condition;
        score.2 += k.energy();
        score.3 += k.rounds;
        score.4.0.push(k.id);
    }
    score.4.0.sort_unstable();
    score
}

struct Group {
    row: Vec<usize>,
    free: Vec<Item>,
}
impl Group {
    fn optimal(&self, slots: &mut [Option<Item>]) {
        for (&i, &k) in self.row.iter().zip(&self.free) {
            slots[i] = Some(k)
        }
    }
}

// Most warehouses need just one pass. Search combinations only when those
// individually best parts do not fit. At each level keep an optimistic upper
// bound on quality, and independent lower bounds on area and mass.
struct Search<'a> {
    groups: &'a [Group],
    best: Option<(Score, Vec<Option<Item>>)>,
    lower: Vec<(i64, i64)>,
}
impl Search<'_> {
    fn visit(
        &mut self,
        slots: &mut [Option<Item>],
        group: usize,
        index: usize,
        start: usize,
        budget: (i64, i64),
    ) {
        if budget.0 < 0 || budget.1 < 0 {
            return;
        }
        if group == self.groups.len() {
            let score = quality(slots);
            if self.best.as_ref().is_none_or(|(s, _)| score > *s) {
                self.best = Some((score, slots.to_vec()))
            }
            return;
        }
        let g = &self.groups[group];
        let need = g.row.len() - index;
        let free = &g.free[start..];
        if free.len() < need {
            return;
        }
        let (min_m, min_a) = self.lower[group + 1];
        if budget.0 < min_m || budget.1 < min_a {
            return;
        }
        let mut light = Vec::<i64>::new();
        let mut small = Vec::<i64>::new();
        for p in free {
            light.push(p.grams);
            small.push(area(p));
        }
        light.sort_unstable();
        small.sort_unstable();
        if budget.0 < min_m + light[..need].iter().sum::<i64>()
            || budget.1 < min_a + small[..need].iter().sum::<i64>()
        {
            return;
        }
        if let Some((score, _)) = &self.best {
            for (&i, &p) in g.row[index..].iter().zip(free) {
                slots[i] = Some(p)
            }
            for next in &self.groups[group + 1..] {
                next.optimal(slots)
            }
            if quality(slots) <= *score {
                return;
            }
        }
        let last = g.free.len() - need;
        for at in start..=last {
            let k = g.free[at];
            if g.free[start..at]
                .iter()
                .any(|p| p.grams <= k.grams && area(p) <= area(&k))
            {
                continue;
            }
            slots[g.row[index]] = Some(k);
            let budget = (budget.0 - k.grams, budget.1 - area(&k));
            if index + 1 == g.row.len() {
                self.visit(slots, group + 1, 0, 0, budget)
            } else {
                self.visit(slots, group, index + 1, at + 1, budget)
            }
        }
    }
}

pub fn choose(project: &Blueprint, stock: &[Item], tier: i64, locks: &Locks) -> Choice {
    let mut slots = vec![None; project.parts.len()];
    let mut taken = BTreeSet::new();
    let mut invalid = false;
    let mut rows: BTreeMap<Part, Vec<usize>> = BTreeMap::new();
    for (i, &kind) in project.parts.iter().enumerate() {
        if let Some(&id) = locks.get(&i) {
            if let Some(k) = stock.iter().find(|k| k.id == id && k.kind == kind)
                && taken.insert(id)
            {
                slots[i] = Some(*k)
            } else {
                invalid = true
            }
        } else if project.best {
            rows.entry(kind).or_default().push(i)
        }
    }
    let mut groups = Vec::new();
    for (kind, row) in rows {
        let mut free = stock
            .iter()
            .filter(|p| p.kind == kind && !taken.contains(&p.id) && p.acceptable())
            .copied()
            .collect::<Vec<_>>();
        free.sort_unstable_by_key(|k| Reverse(rank(k)));
        let g = Group { row, free };
        g.optimal(&mut slots);
        groups.push(g)
    }
    let missing = slots
        .iter()
        .zip(&project.parts)
        .filter_map(|(k, &kind)| k.is_none().then_some(kind))
        .collect::<Vec<_>>();
    let status = (|| {
        if invalid {
            return Err("RESERVED");
        }
        let kit = inspect(&project.parts)?;
        let frame = kit.hull.spec();
        if frame.tier > tier {
            return Err(if kit.hull == Hull::L { "CRANE" } else { "BELT" });
        }
        if !missing.is_empty() {
            return Err("MISSING");
        }
        let first = measure(&slots.iter().flatten().copied().collect::<Vec<_>>());
        if !matches!(first, Err("MASS" | "AREA")) || groups.is_empty() {
            return first;
        }
        let mut work = slots.clone();
        let mut budget = (
            frame.grams,
            frame.cm2 + w22_protocol::fitting::external_allowance(&project.parts),
        );
        for (&i, _) in locks {
            if let Some(k) = slots.get(i).and_then(|k| *k) {
                budget.0 -= k.grams;
                budget.1 -= area(&k)
            }
        }
        groups.sort_by_key(|g| g.free.len() - g.row.len());
        let mut lower = vec![(0, 0); groups.len() + 1];
        for (i, g) in groups.iter().enumerate().rev() {
            let copies = g.row.len() as i64;
            lower[i] = (
                lower[i + 1].0 + copies * g.free.iter().map(|k| k.grams).min().unwrap(),
                lower[i + 1].1 + copies * g.free.iter().map(area).min().unwrap(),
            );
        }
        let mut search = Search {
            groups: &groups,
            best: None,
            lower,
        };
        search.visit(&mut work, 0, 0, 0, budget);
        if let Some((_, solution)) = search.best {
            slots = solution;
            return measure(&slots.iter().flatten().copied().collect::<Vec<_>>());
        }
        first
    })();
    Choice {
        slots,
        missing,
        status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reserve() -> (Blueprint, Vec<Item>, usize) {
        let mut b = defaults().remove(0);
        b.parts.push(Part::Cell);
        let s = b
            .parts
            .iter()
            .enumerate()
            .map(|(i, &k)| Item::new(k, (i + 1) as Id))
            .collect();
        (b, s, 6)
    }
    #[test]
    fn a_heavier_battery_that_wont_fit_is_skipped_without_removing_a_module() {
        let (b, mut stock, i) = reserve();
        stock[i].condition = 94;
        let mut larger = Item::new(Part::Cell, 57);
        larger.cm2 = 2250;
        stock.push(larger);
        let c = choose(&b, &stock, 0, &Locks::new());
        assert_eq!(c.order(&b).unwrap().items.len(), 7);
        assert!(c.slots.iter().flatten().any(|k| k.condition == 94));
        assert_eq!(choose(&b, &stock, 0, &Locks::from([(i, 57)])).status, Err("AREA"));
    }
    #[test]
    fn thresholds_shared_reservations_and_battery_charge() {
        let (mut b, mut stock, i) = reserve();
        stock[i].condition = 74;
        assert_eq!(choose(&b, &stock, 0, &Locks::new()).missing, [Part::Cell]);
        stock[i].condition = 75;
        stock[i].charge = 80;
        let mut other = stock[i];
        other.id = 57;
        other.charge = 10000;
        stock.push(other);
        let result = choose(&b, &stock, 0, &Locks::new()).order(&b).unwrap();
        assert!(result.items.contains(&57) && !result.items.contains(&7));
        stock.reverse();
        assert_eq!(choose(&b, &stock, 0, &Locks::new()).order(&b), Ok(result));
        let locks = Locks::from([(i, 7)]);
        let fixed = choose(&b, &stock, 0, &locks);
        assert_eq!(fixed.order(&b).unwrap().items[i], 7);
        b.best = false;
        assert_eq!(choose(&b, &stock, 0, &locks).missing.len(), 6);
        let pinned = fixed.assigned();
        assert!(choose(&b, &stock, 0, &pinned).status.is_ok());
        stock.retain(|p| p.id != 7);
        b.best = true;
        assert_eq!(choose(&b, &stock, 0, &pinned).status, Err("RESERVED"));
    }
    #[test]
    fn a_feasible_set_maximizes_worst_condition_first() {
        let (b, mut stock, i) = reserve();
        stock[i].condition = 84;
        stock[i].cm2 = 1200;
        stock[2].cm2 = 2100;
        for id in 13..15 {
            let mut k = Item::new(Part::Cell, id);
            k.condition = 90;
            stock.push(k)
        }
        let c = choose(&b, &stock, 0, &Locks::new());
        let ids = c.order(&b).unwrap().items;
        assert!(ids.contains(&13) && ids.contains(&14));
    }
}
