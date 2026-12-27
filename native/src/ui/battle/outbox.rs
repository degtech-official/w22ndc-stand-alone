//! Player orders stay on this computer when a unit has no radio route.
//! A fresh observation must still confirm the owner and the target.
use super::{Id, Op, Order, View};

#[derive(Default)]
pub(super) struct Outbox {
    pub entries: Vec<Order>,
    tick: i64,
    sent: usize,
}

pub(super) fn route(op: Op) -> bool {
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
fn superseded(prior: &Order, new: &Order) -> bool {
    use Op::*;
    let old = prior.op;
    if matches!(old, Attack | Reload)
        && new.op == old
        && new.station.is_some()
        && new.station != prior.station
    {
        return false;
    }
    new.op == Stop
        || !new.append && route(new.op) && route(old)
        || old == new.op && matches!(old, Filter | Attack | Repeat | Pursue | AutoFire | Reload | Scan)
}
impl Outbox {
    // Leave room in the same input batch for e.g. a shot, stop, or build.
    const BUDGET: usize = w22_protocol::wire::MAX_ORDERS - 8;

    pub fn replace(&mut self, order: &Order) {
        if !order.op.unit() || self.entries.is_empty() {
            return;
        }
        for old in &mut self.entries {
            if superseded(old, order) {
                old.units.retain(|id| !order.units.contains(id))
            }
        }
        self.entries.retain(|o| !o.units.is_empty());
    }
    pub fn queue(
        &mut self,
        v: &View,
        mut order: Order,
        slots: &[(Id, super::Pos)],
    ) -> Result<(Vec<Order>, usize), &'static str> {
        let mut depth = std::collections::BTreeMap::new();
        for old in &self.entries {
            if !superseded(old, &order) {
                for id in &old.units {
                    *depth.entry(*id).or_insert(0_u8) += 1;
                }
            }
        }
        if order.op != Op::Stop
            && order
                .units
                .iter()
                .any(|id| depth.get(id).is_some_and(|&n| n >= 32))
        {
            return Err("Очередь приказов заполнена");
        }
        self.replace(&order);
        let unit = crate::scene::frame::by_id(&v.units, |u| u.body.id);
        let lost = order
            .units
            .iter()
            .filter(|&&id| unit(id).is_some_and(|u| !u.linked))
            .count();
        let mut immediate = Vec::new();
        if matches!(order.op, Op::Stop | Op::Cancel) {
            // A stop or cancel must pass unsent movement commands.
            let online: Vec<_> = order
                .units
                .iter()
                .copied()
                .filter(|&id| unit(id).is_some_and(|u| u.linked))
                .collect();
            if !online.is_empty() {
                order.units.retain(|id| !online.contains(id));
                immediate.push(Order {
                    units: online,
                    ..order.clone()
                });
            }
            if !order.units.is_empty() {
                self.entries.insert(0, order);
            }
        } else if slots.is_empty() {
            self.entries.push(order);
        } else {
            order.units.clear();
            self.entries
                .extend(slots.iter().map(|&(id, point)| order.clone().one(id).at(point)));
        }
        immediate.extend(self.release(v));
        Ok((immediate, lost))
    }
    pub fn release(&mut self, v: &View) -> Vec<Order> {
        if self.entries.is_empty() {
            return vec![];
        }
        if v.finished.is_some() || v.eliminated {
            self.entries.clear();
            return vec![];
        }
        if self.tick != v.tick {
            self.tick = v.tick;
            self.sent = 0;
        }
        if self.sent >= Self::BUDGET {
            return vec![];
        }
        let mut out = Vec::new();
        let unit = crate::scene::frame::by_id(&v.units, |u| u.body.id);
        for order in &mut self.entries {
            let mut ids = Vec::new();
            order.units.retain(|&id| match unit(id) {
                None => false,
                Some(u) if u.linked && u.online() => {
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
                self.sent += 1;
                if self.sent == Self::BUDGET {
                    break;
                }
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
        assert!(superseded(&Order::new(Op::Collect), &next));
        assert!(!superseded(&Order::new(Op::Scan), &next));
        assert!(!superseded(
            &Order::new(Op::Move),
            &Order { append: true, ..next }
        ));
        for op in Op::ALL {
            assert!(superseded(&Order::new(op), &Order::new(Op::Stop)))
        }
    }
}
