//! A single local order for a complete drone. Nothing is reserved here.
//! The official core accepts each Make or Build against the shared stock.
use super::{Client, Op, Order, View, editor, messages};
use w22_orders::selection::{Locks, choose};
use w22_protocol::{
    catalog::{Blueprint, Item, PARTS, Part},
    fitting::inspect,
    math::HZ,
    orders::clean,
    state::LIMIT,
};

#[cfg(test)]
mod tests;

type Counts = [usize; PARTS.len()];

#[derive(Default, Debug)]
pub(super) struct Quote {
    pub missing: Vec<Part>,
    pub ready: usize,
    pub waiting: usize,
    pub metal: i64,
    pub electronics: i64,
    pub blocked: Option<String>,
    needs_charge: bool,
}

fn charging(k: &Item) -> bool {
    k.kind.battery() && k.condition >= 75 && k.charge == 0
}

impl Quote {
    fn count<'a>(
        parts: &[Part],
        shelf: &[Item],
        arriving: impl Iterator<Item = &'a Item>,
        making: impl Iterator<Item = Part>,
    ) -> Self {
        let mut available = [0; PARTS.len()];
        let mut incoming = [0; PARTS.len()];
        let mut power = [0; PARTS.len()];
        for item in shelf {
            if item.acceptable() {
                available[item.kind as usize] += 1;
            } else if charging(item) {
                power[item.kind as usize] += 1;
            }
        }
        for item in arriving.filter(|i| i.acceptable() || charging(i)) {
            incoming[item.kind as usize] += 1;
        }
        for k in making {
            incoming[k as usize] += 1;
        }
        let mut q = Self::default();
        for &k in parts {
            let i = k as usize;
            if available[i] > 0 {
                available[i] -= 1;
                q.ready += 1;
            } else if power[i] > 0 {
                power[i] -= 1;
                q.waiting += 1;
                q.needs_charge = true;
            } else if incoming[i] > 0 {
                incoming[i] -= 1;
                q.waiting += 1;
            } else {
                q.missing.push(k);
                q.metal += k.spec().metal;
                q.electronics += k.spec().electronics;
            }
        }
        q
    }

    pub fn from(project: &Blueprint, locks: &Locks, v: &View) -> Self {
        let arriving = v
            .reception
            .flights
            .iter()
            .flat_map(|f| f.items.iter())
            .chain(v.reception.parked.iter().map(|p| &p.item));
        let making = v.jobs().filter(|j| j.op == Op::Make).filter_map(|j| j.kind);
        let mut q = Self::count(&project.parts, &v.warehouse, arriving, making);
        q.blocked = q.reason(project, locks, v);
        q
    }

    fn reason(&self, project: &Blueprint, locks: &Locks, v: &View) -> Option<String> {
        if !clean(&project.name, 40) {
            return Some("Укажите название дрона".into());
        }
        let Ok(kit) = inspect(&project.parts) else {
            return Some("Исправьте состав комплекта".into());
        };
        if kit.hull.spec().tier > v.tier {
            return Some(format!("Повысьте класс цеха до {:?}", kit.hull));
        }
        if project.parts.contains(&Part::Press)
            && (v.press_used
                || v.jobs()
                    .any(|j| j.op == Op::Build && j.items.iter().any(|i| i.kind == Part::Press)))
        {
            return Some(editor::refusal("PRESS_LIMIT").into());
        }
        for (&slot, &id) in locks {
            let Some(k) = v
                .warehouse
                .iter()
                .find(|k| k.id == id && project.parts.get(slot) == Some(&k.kind))
            else {
                return Some(format!("Замените закреплённую деталь №{id}"));
            };
            if !k.acceptable() && !charging(k) {
                return Some(format!("Замените «{}» №{id}", k.kind.name()));
            }
        }
        let mut originals = [0usize; PARTS.len()];
        for &k in &v.originals {
            originals[k as usize] += 1;
        }
        for &k in &self.missing {
            if k.spec().tier > v.tier {
                return Some(format!("«{}» требует цех более высокого класса", k.name()));
            }
            if k.spec().unique {
                let left = &mut originals[k as usize];
                if *left == 0 {
                    return Some(format!("Сначала разберите оригинал «{}»", k.name()));
                }
                *left -= 1;
            }
        }
        None
    }

    fn affordable(&self, metal: i64, electronics: i64) -> Option<Part> {
        self.missing
            .iter()
            .copied()
            .filter(|k| k.spec().metal <= metal && k.spec().electronics <= electronics)
            .min_by_key(|k| k.spec().metal + k.spec().electronics)
    }

    pub fn shortage(&self, v: &View) -> Option<(i64, i64)> {
        let m = (self.metal - v.metal).max(0);
        let e = (self.electronics - v.electronics).max(0);
        (m > 0 || e > 0).then_some((m, e))
    }

    pub fn due(&self, v: &View) -> String {
        let (m, e) = self.shortage(v).unwrap_or_default();
        match (m > 0, e > 0) {
            (true, true) => format!(
                "Ещё {} кг металла и {} кг электроники",
                editor::cost(m),
                editor::cost(e)
            ),
            (true, false) => format!("Ещё {} кг металла", editor::cost(m)),
            (false, true) => format!("Ещё {} кг электроники", editor::cost(e)),
            _ => "Сырьё в наличии".into(),
        }
    }

    pub fn total(&self) -> String {
        format!(
            "{} кг металла и {} кг электроники",
            editor::cost(self.metal),
            editor::cost(self.electronics)
        )
    }
}

struct Pending {
    number: u64,
    part: Option<Part>,
}

pub(super) struct Plan {
    pub project: Blueprint,
    pub quote: Quote,
    pub status: String,
    pub shortage: Option<(i64, i64)>,
    locks: Locks,
    remaining: Counts,
    pending: Option<Pending>,
    retry: i64,
}

impl Plan {
    pub fn new(project: &Blueprint, locks: &Locks, q: Quote) -> Self {
        let mut remaining = [0; PARTS.len()];
        for &k in &q.missing {
            remaining[k as usize] += 1;
        }
        let mut project = project.clone();
        // Keep every explicit serial, including manual choices. Only empty
        // slots of a manual preset are filled by the standard picker.
        project.best = true;
        Self {
            project,
            locks: locks.clone(),
            remaining,
            quote: q,
            status: "Проверка склада".into(),
            shortage: None,
            pending: None,
            retry: 0,
        }
    }

    // Do the expensive fit once, before spending any resources. Projected
    // parts exist only in this preview. A Build always uses real serials.
    pub fn forecast(&self, v: &View) -> Result<(), &'static str> {
        let mut stock = v.warehouse.clone();
        stock.extend(v.reception.flights.iter().flat_map(|f| f.items.iter().copied()));
        stock.extend(v.reception.parked.iter().map(|p| p.item));
        let queued = v.jobs().filter(|j| j.op == Op::Make).filter_map(|j| j.kind);
        for (i, k) in queued.chain(self.quote.missing.iter().copied()).enumerate() {
            stock.push(Item::new(k, -(i as i64 + 1)));
        }
        for item in stock.iter_mut().filter(|i| charging(i)) {
            item.charge = 1;
        }
        choose(&self.project, &stock, v.tier, &self.locks)
            .status
            .map(|_| ())
    }

    pub fn used_lock(&self, i: usize, id: i64) -> bool {
        self.locks.get(&i) == Some(&id)
    }
    pub fn same(&self, b: &Blueprint) -> bool {
        b.name == self.project.name && b.parts == self.project.parts
    }
    pub fn assembling(&self) -> bool {
        self.pending.as_ref().is_some_and(|p| p.part.is_none())
    }
    pub fn progress(&self) -> String {
        format!("{}/{}", self.quote.ready, self.project.parts.len())
    }

    fn next(&mut self, v: &View) -> Result<Option<Order>, String> {
        if self.pending.is_some() || v.tick < self.retry {
            return Ok(None);
        }
        self.shortage = None;
        self.quote = Quote::from(&self.project, &self.locks, v);
        let q = &self.quote;
        if let Some(reason) = &q.blocked {
            return Err(reason.clone());
        }
        // Never order an extra replacement for a part used by another
        // commander, or re-order a job that the player just cancelled.
        let mut left = self.remaining;
        for &k in &q.missing {
            let n = &mut left[k as usize];
            if *n == 0 {
                return Err(format!(
                    "Склад изменился. Проверьте «{}» перед новым заказом",
                    k.name()
                ));
            }
            *n -= 1;
        }
        self.status = if v.queue.len() >= 32 {
            "Ждём места в очереди".into()
        } else if q.ready == self.project.parts.len() {
            if v.units.len() + v.jobs().filter(|j| j.op == Op::Build).count() >= LIMIT {
                "Достигнут лимит дронов".into()
            } else if self
                .locks
                .values()
                .any(|&id| v.warehouse.iter().any(|k| k.id == id && charging(k)))
            {
                "Зарядка аккумулятора".into()
            } else {
                let chosen = choose(&self.project, &v.warehouse, v.tier, &self.locks);
                let build = chosen
                    .order(&self.project)
                    .map_err(|why| editor::refusal(why).to_string())?;
                self.status = "Передаём на сборку".into();
                return Ok(Some(build));
            }
        } else if q.missing.is_empty() {
            if q.needs_charge {
                "Зарядка аккумулятора".into()
            } else {
                "Ждём детали на складе".into()
            }
        } else if v.recycler.is_none() {
            "«Линии» → Секция утилизации".into()
        } else if v.queue.iter().any(|j| j.op == Op::Make) {
            "Детали в очереди".into()
        } else if let Some(k) = q.affordable(v.metal, v.electronics) {
            self.status = format!("Заказ · {}", k.name());
            return Ok(Some(Order::new(Op::Make).part(k)));
        } else {
            self.shortage = q.shortage(v);
            q.due(v)
        };
        Ok(None)
    }
}

impl Client {
    pub(super) fn advance_assembly(&mut self, v: &View) {
        let forbidden = self.read_only() || self.is_replay() || v.eliminated || v.finished.is_some();
        let Some(b) = &mut self.battle else { return };
        if forbidden {
            b.fabrication = None;
            return;
        }
        if self.paused || !self.waiting.is_empty() {
            return;
        }
        let Some(plan) = &mut b.fabrication else { return };
        match plan.next(v) {
            Ok(None) => (),
            Err(why) => {
                b.fabrication = None;
                self.report(&format!("Автоизготовление остановлено. {why}"), true);
            }
            Ok(Some(order)) => {
                let part = order.kind;
                let id = self.submit_numbered(order);
                if let Some(b) = &mut self.battle {
                    if let (Some(number), Some(plan)) = (id, &mut b.fabrication) {
                        plan.pending = Some(Pending { number, part });
                    } else {
                        b.fabrication = None;
                    }
                }
            }
        }
    }

    pub(super) fn assembly_receipt(&mut self, number: u64, code: &str) -> bool {
        let Some(b) = &mut self.battle else { return false };
        let Some(plan) = &mut b.fabrication else {
            return false;
        };
        if !plan.pending.as_ref().is_some_and(|p| p.number == number) {
            return false;
        }
        let receipt = plan.pending.take().unwrap();
        match code {
            "OK" => {
                if let Some(k) = receipt.part {
                    plan.remaining[k as usize] -= 1;
                    plan.status = format!("В работе · {}", k.name());
                } else {
                    let name = plan.project.name.clone();
                    if let Some(editor) = &mut self.editor {
                        editor.accept_assembly(plan);
                    }
                    b.fabrication = None;
                    self.report(&format!("«{name}» передан на сборку"), false);
                }
            }
            // The common stock may change while a network command is on
            // the way. Re-read it after a short delay, never replay the order.
            "QUEUE" | "COST" | "MISSING" | "RESERVED" | "SIDE_LIMIT" | "LIMIT" => {
                plan.retry = self.view.as_ref().map_or(0, |v| v.tick + HZ);
                plan.status = "Проверяем склад заново".into();
            }
            _ => {
                b.fabrication = None;
                self.report(
                    &format!("Автоизготовление остановлено. {}", messages::why(code)),
                    true,
                );
            }
        }
        true
    }
}
