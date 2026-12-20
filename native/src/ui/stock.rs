//! Count unreserved inventory once for the shelf and the collector picker.
//! This list is about part kinds only. Exact fitting and reservations stay
//! in the assembly planner and the engine.
use w22_protocol::catalog::{Item, PARTS, Part};

#[derive(Clone, Copy)]
pub(super) struct Available([usize; PARTS.len()]);

impl Available {
    pub fn from(items: &[Item]) -> Self {
        let mut stock = Self([0; PARTS.len()]);
        for k in items.iter().filter(|k| k.acceptable()) {
            stock.0[k.kind as usize] += 1;
        }
        stock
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
