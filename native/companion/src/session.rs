//! Permissions belong to a live, local game window. They are never supplied
//! by a tool call, loaded from a profile, or shared with a peer.
use crate::{
    controls::{Aim, Gesture, Layout},
    formation::Escort,
    link::Call,
    observe,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeSet, VecDeque};
use w22_protocol::{
    catalog::{Blueprint, Part},
    fitting::Check,
    math::{HZ, Id, Pos, pt},
    orders::{Op, Order},
    state::View,
    terrain::Map,
    wire::valid_batch,
};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    #[default]
    Off,
    Advisor,
    Pilot,
}
impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Отключена",
            Self::Advisor => "Советник",
            Self::Pilot => "Вся сторона",
        }
    }
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    pub message: String,
    #[serde(default)]
    pub points: Vec<Pos>,
    #[serde(default)]
    pub orders: Vec<Order>,
    #[serde(skip)]
    pub tick: i64,
}
#[derive(Default)]
pub struct Session {
    pub role: Role,
    pub edit: bool,
    pub layout: Layout,
    pub manual: BTreeSet<Id>,
    pub protected_warning: bool,
    pub offer: Option<Offer>,
    pub escort: Option<Escort>,
    pub history: VecDeque<Layout>,
    receipts: VecDeque<(u64, String)>,
    pub calls: u64,
    pub last_call: String,
    last_sent: Option<i64>,
    last_switch: Option<i64>,
}
pub struct Context<'a> {
    pub view: Option<&'a View>,
    pub map: Option<&'a Map>,
    pub paused: bool,
    pub projects: &'a [Blueprint],
    pub keys: &'a [String],
    pub selected: &'a [Id],
    pub groups: Option<&'a [Vec<Id>; 10]>,
    pub harvest: Option<&'a w22_orders::harvest::Harvest>,
}
pub enum Effect {
    Data(Value),
    Submit(Vec<Order>),
    Group(usize, Vec<Id>),
    Collection(Vec<Id>, bool),
    Revised,
    Proposed,
}
pub fn ok(data: Value) -> Value {
    json!({"ok":true,"data":data})
}
pub fn allowed(order: &Order, v: &View) -> Check {
    order.check()?;
    if order.op == Op::Resign {
        return Err("PERMISSION");
    }
    if order.units.iter().any(|id| v.unit(*id).is_none()) {
        return Err("OWNERSHIP");
    }
    // One result for any unavailable identifier. No target lookup against
    // hidden world state, even in a dry run or in error handling.
    let target = match order.op {
        Op::Attack => {
            v.contact(order.target).is_some_and(|c| {
                c.visible && (order.target_part == 0 || c.installed.iter().any(|k| k.id == order.target_part))
            }) || order.target_part == 0
                && v.radar
                    .iter()
                    .any(|r| r.unit == order.target && order.units.contains(&r.defense))
        }
        Op::Touch | Op::BoardSwap | Op::SwapCpu => v
            .contact(order.target)
            .is_some_and(|c| c.visible && !c.body.air && !c.body.is_center()),
        Op::Guard | Op::Repair | Op::Supply | Op::Handoff | Op::PassRaw | Op::Refit => {
            v.unit(order.target).is_some() || order.op == Op::Guard && order.target == v.center.id
        }
        Op::Collect | Op::Inspect => v
            .site(order.target)
            .is_some_and(|s| !s.empty && (order.item == 0 || s.items.iter().any(|p| p.id == order.item))),
        _ => true,
    };
    if !target {
        return Err("TARGET");
    }
    Ok(())
}
fn actionable(ctx: &Context<'_>) -> Check {
    let v = ctx.view.ok_or("NO_MATCH")?;
    if v.crew.as_ref().is_some_and(|c| c.observer) {
        return Err("OBSERVER");
    }
    if ctx.paused || v.eliminated || v.finished.is_some() {
        return Err("READ_ONLY");
    }
    Ok(())
}
fn validate(rows: &[Order], v: &View) -> Check {
    if !valid_batch(rows) {
        return Err("INTENT");
    }
    for row in rows {
        allowed(row, v)?
    }
    Ok(())
}
impl Session {
    pub fn remember(&mut self, number: u64) {
        if self.receipts.len() >= 64 {
            self.receipts.pop_front();
        }
        self.receipts.push_back((number, "SUBMITTED".into()));
    }
    pub fn receipt(&mut self, n: u64, code: &str) {
        if let Some((_, status)) = self.receipts.iter_mut().find(|r| r.0 == n) {
            *status = code.into()
        }
    }
    pub fn override_orders(&mut self, row: &Order) {
        if self.role == Role::Pilot {
            self.manual.extend(&row.units)
        }
        if self
            .escort
            .as_ref()
            .is_some_and(|e| row.units.iter().any(|id| e.ids.contains(id)))
        {
            self.escort = None
        }
    }
    pub fn undo(&mut self, base: u64, keys: &[String]) -> Check {
        if self.layout.revision != base {
            return Err("STALE");
        }
        let mut previous = self.history.back().ok_or("EMPTY")?.clone();
        previous.revision = base + 1;
        previous.check(keys)?;
        self.history.pop_back();
        self.escort = None;
        self.layout = previous;
        Ok(())
    }
    pub fn publish(&mut self, next: Layout) {
        if self.history.len() >= 12 {
            self.history.pop_front();
        }
        self.history.push_back(std::mem::replace(&mut self.layout, next));
        self.escort = None;
    }
    pub fn preview(&self, next: &Layout, ctx: &Context<'_>) -> Value {
        let mut results = vec![];
        if let (Some(v), Some(map)) = (ctx.view, ctx.map) {
            for b in &next.buttons {
                let target = match b.aim().unwrap_or(Aim::None) {
                    Aim::Enemy => v.contacts.iter().find(|c| c.visible).map(|c| c.body.id),
                    Aim::Friend => v
                        .units
                        .iter()
                        .find(|u| !ctx.selected.contains(&u.body.id))
                        .map(|u| u.body.id),
                    Aim::Site => v.piles.iter().find(|p| !p.empty).map(|p| p.id),
                    _ => None,
                }
                .unwrap_or_default();
                let g = Gesture {
                    at: v.home.at.offset(0, -v.home.sy * 64000),
                    direction: Some(pt(0, -v.home.sy)),
                    target,
                };
                let example = b.plan(v, map, ctx.selected, g);
                results.push(json!({"id":b.id,"reason":example.as_ref().err(),"orders":example.as_ref().ok().map(|plan|&plan.orders)}));
            }
        }
        json!({"revision":next.revision,"layout":next,"preview":results,"issued":false})
    }
    pub fn call(&mut self, call: &Call, ctx: &Context<'_>) -> Check<Effect> {
        let name = call.name.as_str();
        let a = &call.args;
        if self.role == Role::Off {
            return Err("ROLE");
        }
        if crate::protected(name, a) {
            self.protected_warning = true;
            return Err("CORE_PROTECTED");
        }
        if !crate::tools::accepts(name, a) {
            return Err("SCHEMA");
        }
        self.calls = self.calls.saturating_add(1);
        self.last_call = call.name.clone();
        let role = if self.role == Role::Pilot {
            "pilot"
        } else {
            "advisor"
        };
        let data = match name {
            "read_client" => {
                let free: Vec<_> = ctx
                    .keys
                    .iter()
                    .filter(|k| !self.layout.buttons.iter().any(|b| b.key.as_ref() == Some(*k)))
                    .collect();
                json!({"role":role,"edit":self.edit,"layout":self.layout,"freeKeys":free,"selected":ctx.selected,
                    "groups":ctx.groups,"manual":self.manual,"undo":!self.history.is_empty(),
                    "example":{"base":self.layout.revision,"add":[{"id":"wedge","label":"Строй","hint":"Клин, ждать отстающих",
                        "icon":[[[2,18],[12,4],[22,18]],[[6,21],[12,13],[18,21]]],
                        "steps":[{"action":"formation","shape":"wedge","gap":6,"wait":true}]}]}})
            }
            "list_parts" => observe::catalog(),
            "list_presets" => json!({"personal":ctx.projects,"local":self.layout.presets}),
            "validate_client" | "change_client" => {
                if !self.edit {
                    return Err("NO_EDIT");
                }
                let edit = serde_json::from_value(a.clone()).map_err(|_| "SCHEMA")?;
                let next = self.layout.draft(edit, ctx.keys)?;
                let preview = self.preview(&next, ctx);
                if name == "change_client" {
                    self.publish(next);
                    return Ok(Effect::Revised);
                }
                preview
            }
            "undo_client" => {
                if !self.edit {
                    return Err("NO_EDIT");
                }
                self.undo(a["base"].as_u64().ok_or("STALE")?, ctx.keys)?;
                return Ok(Effect::Revised);
            }
            "observe_side" => {
                json!({"role":role,"edit":self.edit,"side":ctx.view.map(|v|observe::scene(v, ctx.harvest)),"manual":self.manual,
                    "selected":ctx.selected,"paused":ctx.paused,"groups":ctx.groups})
            }
            _ => {
                let v = ctx.view.ok_or("NO_MATCH")?;
                match name {
                    "send_orders" | "set_auto_collect" => {
                        if self.role != Role::Pilot {
                            return Err("ROLE");
                        }
                        actionable(ctx)?;
                        if !(v.tick - 10 * HZ..=v.tick).contains(&a["tick"].as_i64().ok_or("STALE")?) {
                            return Err("STALE");
                        }
                        if name == "set_auto_collect" {
                            if self.last_switch == Some(v.tick) {
                                return Err("RATE");
                            }
                            let ids: Vec<Id> =
                                serde_json::from_value(a["units"].clone()).map_err(|_| "SCHEMA")?;
                            let enabled = a["enabled"].as_bool().ok_or("SCHEMA")?;
                            let mut seen = BTreeSet::new();
                            for &id in &ids {
                                let u = v.unit(id).ok_or("OWNERSHIP")?;
                                if !seen.insert(id) || !u.component(Part::Manipulator) {
                                    return Err("INTENT");
                                }
                                if self.manual.contains(&id) {
                                    return Err("MANUAL");
                                }
                            }
                            self.last_switch = Some(v.tick);
                            return Ok(Effect::Collection(ids, enabled));
                        }
                        if self.last_sent == Some(v.tick) {
                            return Err("RATE");
                        }
                        let rows: Vec<Order> =
                            serde_json::from_value(a["orders"].clone()).map_err(|_| "INTENT")?;
                        validate(&rows, v)?;
                        if rows
                            .iter()
                            .flat_map(|o| o.units.iter())
                            .any(|unit| self.manual.contains(unit))
                        {
                            return Err("MANUAL");
                        }
                        self.last_sent = Some(v.tick);
                        return Ok(Effect::Submit(rows));
                    }
                    "set_group" => {
                        if self.role != Role::Pilot {
                            return Err("ROLE");
                        }
                        actionable(ctx)?;
                        let rows: Vec<Id> =
                            serde_json::from_value(a["units"].clone()).map_err(|_| "OWNERSHIP")?;
                        let mut seen = BTreeSet::new();
                        if rows.iter().any(|id| v.unit(*id).is_none() || !seen.insert(*id)) {
                            return Err("OWNERSHIP");
                        }
                        return Ok(Effect::Group(a["slot"].as_u64().ok_or("SCHEMA")? as usize, rows));
                    }
                    "suggest" => {
                        if v.crew.as_ref().is_some_and(|c| c.observer) {
                            return Err("OBSERVER");
                        }
                        if self.offer.is_some() {
                            return Err("PENDING");
                        }
                        let mut offer: Offer = serde_json::from_value(a.clone()).map_err(|_| "SCHEMA")?;
                        validate(&offer.orders, v)?;
                        offer.tick = v.tick;
                        self.offer = Some(offer);
                        return Ok(Effect::Proposed);
                    }
                    "order_status" => {
                        json!({"crew":v.crew,"receipts":self.receipts,"tick":v.tick,"events":v.log,"pendingSuggestion":self.offer.is_some()})
                    }
                    _ => json!({"tick":v.tick,"result":observe::query(name,a,v,ctx.map,ctx.harvest)?}),
                }
            }
        };
        Ok(Effect::Data(data))
    }
    pub fn accept(&mut self, v: &View) -> Check<Vec<Order>> {
        let proposal = self.offer.take().ok_or("EMPTY")?;
        if v.eliminated || v.finished.is_some() || v.crew.as_ref().is_some_and(|c| c.observer) {
            return Err("READ_ONLY");
        }
        if v.tick - proposal.tick > 90 * HZ {
            return Err("STALE");
        }
        validate(&proposal.orders, v)?;
        Ok(proposal.orders)
    }
}
