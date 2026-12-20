//! Player orders stay on this computer when a unit has no radio route.
//! A fresh observation must still confirm the owner and the target.
use super::{Id, Op, Order, View};

#[derive(Default)]
pub(super) struct Outbox {
    pub entries: Vec<Order>,
}

fn route(op: Op) -> bool {
    use Op::*;
    matches!(
        op,
        Move | Formation
            | Patrol
            | AttackMove
            | Collect
            | Inspect
            | Deliver
            | Return
            | Supply
            | Stock
            | Repair
            | Guard
            | Hold
            | LoadId
            | LoadRaw
            | UnloadRaw
            | Handoff
            | PassRaw
            | Refit
            | SwapCpu
            | BoardSwap
    )
}
fn superseded(old: Op, new: &Order) -> bool {
    use Op::*;
    new.op == Stop
        || !new.append && route(new.op) && route(old)
        || old == new.op && matches!(old, Filter | Attack | Repeat | Pursue | AutoFire | Reload | Scan)
}
impl Outbox {
    pub fn hold(&mut self, v: &View, order: &mut Order) -> usize {
        if !order.op.unit() {
            return 0;
        }
        for old in &mut self.entries {
            if superseded(old.op, order) {
                old.units.retain(|id| !order.units.contains(id))
            }
        }
        self.entries.retain(|o| !o.units.is_empty());
        let lost = order
            .units
            .iter()
            .copied()
            .filter(|&id| v.unit(id).is_some_and(|u| !u.linked))
            .collect::<Vec<_>>();
        let count = lost.len();
        if count > 0 {
            order.units.retain(|id| !lost.contains(id));
            if self.entries.len() >= 32 {
                return usize::MAX;
            }
            self.entries.push(Order {
                units: lost,
                ..order.clone()
            });
        }
        count
    }
    pub fn release(&mut self, v: &View) -> Vec<Order> {
        if v.finished.is_some() || v.eliminated {
            self.entries.clear();
            return vec![];
        }
        let mut out = Vec::new();
        for order in &mut self.entries {
            let mut ids = Vec::new();
            order.units.retain(|&id| match v.unit(id) {
                None => false,
                Some(u) if u.linked && u.online() && out.len() < 8 => {
                    ids.push(id);
                    false
                }
                _ => true,
            });
            if !ids.is_empty() {
                // Keep the intended target. The engine rejects an expired contact or
                // reservation, exactly as if the player clicked it at this tick.
                out.push(Order {
                    units: ids,
                    ..order.clone()
                });
            }
        }
        self.entries.retain(|o| !o.units.is_empty());
        out
    }
    pub fn cancel(&mut self, index: usize, id: Id) {
        if let Some(o) = self.entries.get_mut(index) {
            o.units.retain(|&u| u != id)
        }
        self.entries.retain(|o| !o.units.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacing_a_route_keeps_other_hardware_and_stop_clears_all() {
        let next = Order::new(Op::Move);
        assert!(superseded(Op::Collect, &next));
        assert!(!superseded(Op::Scan, &next));
        assert!(!superseded(Op::Move, &Order { append: true, ..next }));
        for op in Op::ALL {
            assert!(superseded(op, &Order::new(Op::Stop)))
        }
    }
}
