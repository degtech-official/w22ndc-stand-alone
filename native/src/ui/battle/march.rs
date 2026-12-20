//! The formation is a convenience of this player's desktop. The engine
//! receives normal movement orders for each machine, with its usual checks.
use super::*;
use w22_companion::{
    controls::{Select, Shape, Step},
    formation::{self, Escort},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Settings {
    pub shape: Shape,
    pub gap: i64,
    pub wait: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            shape: Shape::Wedge,
            gap: 6,
            wait: true,
        }
    }
}

pub(super) struct Plan {
    pub route: Escort,
    pub goal: Vec<Pos>,
    pub skipped: usize,
}
#[derive(Default)]
pub(super) struct March {
    pub settings: Settings,
    pub quick: bool,
    routes: Vec<Plan>,
    pub notice: Option<&'static str>,
}

fn message(error: &str) -> &'static str {
    match error {
        "SIZE" => "Для строя выберите от 2 до 32 машин",
        "RADIO" => "Нужны хотя бы две исправные машины на связи",
        "PATH" => "Путь занят. Укажите свободное место.",
        "POINT" => "Строй не помещается на карте. Уменьшите интервал.",
        "POWER" => "Машина разряжена. Строй остановлен.",
        _ => "Машина не смогла продолжить движение в строю",
    }
}

// Sending a whole stage through the ordinary outbox also honors the shared
// input budget for large groups. The planner supplies the common speed.
fn stage(
    queue: &mut outbox::Outbox,
    v: &View,
    trip: &Escort,
    orders: Vec<Order>,
) -> Result<Vec<Order>, &'static str> {
    let order = orders
        .into_iter()
        .next()
        .ok_or("Пустой отряд")?
        .group(trip.ids.clone());
    let slots: Vec<_> = trip.ids.iter().copied().zip(trip.slots.iter().copied()).collect();
    queue.queue(v, order, &slots).map(|(orders, _)| orders)
}

fn retain(plan: &mut Plan, keep: impl Fn(Id) -> bool) -> bool {
    let route = &mut plan.route;
    let original = route.ids.len();
    // Preserve the original pairing on the current leg. The next rendezvous
    // will close the gaps left by destroyed or reassigned machines.
    for i in (0..route.ids.len()).rev() {
        if !keep(route.ids[i]) {
            route.ids.remove(i);
            route.slots.remove(i);
        }
    }
    if route.ids.is_empty() {
        return false;
    }
    if route.ids.len() != original {
        // Recompute only on roster changes. Painting a destination must not
        // allocate or recalculate the slots of the whole group per drone.
        plan.goal = route.destination().unwrap_or_default();
    }
    true
}

impl March {
    pub fn replace(&mut self, order: &Order) {
        if !outbox::route(order.op) && !matches!(order.op, Op::Stop | Op::Cancel) {
            return;
        }
        self.detach(&order.units);
    }
    fn detach(&mut self, ids: &[Id]) {
        self.routes
            .retain_mut(|plan| retain(plan, |id| !ids.contains(&id)));
    }
    pub fn advance(&mut self, v: &View, map: &Map, queue: &mut outbox::Outbox) -> Vec<Order> {
        if v.finished.is_some() || v.eliminated {
            self.routes.clear();
            return Vec::new();
        }
        let mut output = Vec::new();
        self.routes.retain_mut(|plan| {
            if !retain(plan, |id| v.unit(id).is_some_and(|u| u.online() && u.linked)) {
                return false;
            }
            let route = &mut plan.route;
            match route.advance(v, map) {
                Ok(orders) if orders.is_empty() => return true,
                Ok(orders) => match stage(queue, v, route, orders) {
                    Ok(commands) => output.extend(commands),
                    Err(reason) => {
                        self.notice = Some(reason);
                        return false;
                    }
                },
                Err(reason) => {
                    self.notice = Some(message(reason));
                    return false;
                }
            }
            !route.last()
        });
        output
    }
    pub fn active(&self) -> bool {
        !self.routes.is_empty()
    }
    pub fn in_group(&self, id: Id) -> bool {
        self.routes.iter().any(|r| r.route.ids.contains(&id))
    }
    pub fn goal(&self, id: Id) -> Option<Pos> {
        self.routes.iter().find_map(|r| {
            let i = r.route.ids.iter().position(|&other| other == id)?;
            r.goal.get(i).copied()
        })
    }
}

impl Battle {
    pub(super) fn plan_march(&self, v: &View, g: Gesture) -> Result<Plan, &'static str> {
        if !(2..=32).contains(&self.selection.len()) {
            return Err(message("SIZE"));
        }
        let units: Vec<_> = self
            .units(v)
            .filter(|u| u.online() && u.linked && u.speed > 0)
            .collect();
        if units.len() < 2 {
            return Err(message("RADIO"));
        }
        let settings = self.march.settings;
        let step = Step {
            action: Op::Formation,
            select: Select::All,
            gap: Some(settings.gap),
            shape: Some(settings.shape),
            wait: Some(settings.wait),
            offset: None,
            on: None,
        };
        let build = |step: &Step| {
            formation::prepare(v, &self.cam.map, &units, g.at, g.direction, step).map_err(message)
        };
        let route = build(&step)?;
        // A long route validates only its first leg. Check the final
        // footprint against the same observed map before accepting a click.
        let goal = if route.last() {
            route.slots.clone()
        } else {
            build(&Step {
                wait: Some(false),
                ..step
            })?
            .slots
        };
        Ok(Plan {
            route,
            goal,
            skipped: self.selection.len() - units.len(),
        })
    }
    pub(super) fn commit_march(&mut self, v: &View, gesture: Gesture, out: &mut Vec<Action>) {
        self.dragging = None;
        let quick = std::mem::take(&mut self.march.quick);
        match self.plan_march(v, gesture) {
            Ok(plan) => {
                self.mode = None;
                self.page = 0;
                self.target = Some((gesture.at, Instant::now(), Op::Move));
                out.push(Action::March(Box::new(plan)));
            }
            Err(reason) => {
                if quick {
                    self.mode = None
                }
                out.push(Action::Tip(reason))
            }
        }
    }
    pub(super) fn dispatch_march(&mut self, v: &View, plan: Plan) -> Result<Vec<Order>, &'static str> {
        let issued = stage(&mut self.pending, v, &plan.route, plan.route.issue())?;
        self.march.detach(&plan.route.ids);
        self.arrival = plan
            .route
            .ids
            .iter()
            .copied()
            .zip(plan.goal.iter().copied())
            .collect();
        if !plan.route.last() {
            self.march.routes.push(plan)
        }
        Ok(issued)
    }
}
