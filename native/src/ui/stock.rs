//! Count unreserved inventory once for the shelf and the collector picker.
//! This list is about part kinds only. Exact fitting and reservations stay
//! in the assembly planner and the engine.
use w22_protocol::{
    catalog::{Item, PARTS, Part},
    orders::Op,
    state::View,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Available([usize; PARTS.len()]);

impl Available {
    pub fn from(items: &[Item]) -> Self {
        Self::count(items.iter())
    }

    fn count<'a>(items: impl Iterator<Item = &'a Item>) -> Self {
        let mut stock = Self([0; PARTS.len()]);
        for k in items.filter(|k| k.acceptable()) {
            stock.0[k.kind as usize] += 1;
        }
        stock
    }

    pub fn copies(&self, kind: Part) -> usize {
        self.0[kind as usize]
    }

    // Only items the workshop has actually taken. A collector can still
    // change course or lose cargo before the service drone picks it up.
    pub fn incoming(v: &View) -> Self {
        let unloading = v.reception.flights.iter().flat_map(|f| f.items.iter());
        let waiting = v.reception.parked.iter().map(|p| &p.item);
        Self::count(unloading.chain(waiting))
    }

    pub fn reserved(v: &View) -> Self {
        Self::count(
            v.jobs()
                .filter(|j| j.op == Op::Build)
                .flat_map(|j| j.items.iter()),
        )
    }

    /// Use only for sourcing. A flight is not a reservation or stock.
    pub fn with_delivery(mut self, v: &View) -> Self {
        for (total, count) in self.0.iter_mut().zip(Self::incoming(v).0) {
            *total += count;
        }
        self
    }

    pub fn missing(mut self, parts: &[Part]) -> impl Iterator<Item = Part> + '_ {
        parts.iter().copied().filter(move |&kind| {
            let count = &mut self.0[kind as usize];
            if *count == 0 {
                true
            } else {
                *count -= 1;
                false
            }
        })
    }

    pub fn kinds(self, parts: &[Part]) -> Vec<Part> {
        let mut missing = Vec::new();
        for kind in self.missing(parts) {
            if !missing.contains(&kind) {
                missing.push(kind);
            }
        }
        missing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use w22_protocol::catalog::defaults;
    #[test]
    fn use_each_suitable_instance_once_and_offer_each_shortage_once() {
        let parts = [
            Part::Cpu,
            Part::Cell,
            Part::Cell,
            Part::Cell,
            Part::Cpu,
            Part::Wave,
        ];
        let mut stock = parts
            .iter()
            .enumerate()
            .map(|(i, &kind)| Item::new(kind, i as i64 + 1))
            .collect::<Vec<_>>();
        let ready = Available::from(&stock);
        assert!(ready.kinds(&parts).is_empty());
        stock[1].charge = 0;
        stock[2].condition = 74;
        stock[4].condition = 0;
        let shortage = Available::from(&stock);
        assert_eq!(shortage.missing(&parts).count(), 3);
        assert_eq!(shortage.kinds(&parts), [Part::Cell, Part::Cpu]);
        assert_eq!(shortage.kinds(&parts), [Part::Cell, Part::Cpu]);
    }
    #[test]
    fn shelf_agrees_with_automatic_assembly_for_every_preset() {
        use w22_orders::selection::{Locks, choose};
        for b in defaults() {
            let items: Vec<_> = b
                .parts
                .iter()
                .enumerate()
                .map(|(n, &k)| Item::new(k, n as i64 + 1))
                .collect();
            for len in 0..=items.len() {
                let have = &items[..len];
                let planned = choose(&b, have, 2, &Locks::new());
                assert_eq!(
                    Available::from(have).missing(&b.parts).collect::<Vec<_>>(),
                    planned.missing
                );
            }
        }
    }
}
