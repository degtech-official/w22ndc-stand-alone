//! Data-only local controls. A draft can be checked without any game handle.
//! Strict schemas, finite programs and a per-gesture command budget mean that
//! a custom button cannot block the match or grant itself input privileges.
use crate::formation::{self, Escort};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use w22_protocol::{
    catalog::{Blueprint, Part},
    fitting::{Check, inspect},
    math::{Id, Pos},
    orders::{Op, Order, clean},
    state::{Unit, View},
};

macro_rules! choices {
    ($name:ident,$default:ident,$($entry:ident),+) => {
        #[derive(Default,Debug,Clone,Copy,Serialize,Deserialize,PartialEq,Eq)]
        #[serde(rename_all="camelCase")]
        pub enum $name{#[default]$default,$($entry),+}
    }
}
choices!(Theme, Ocean, Ember, Mint, Violet, Amber);
choices!(Monitor, Events, Cargo, Integrity, Energy, Production, None);
choices!(MapSide, Left, Right);
choices!(Shape, Wedge, Column, Line, Square);
choices!(
    Select,
    All,
    Idle,
    Air,
    Ground,
    Armed,
    Harvesters,
    Damaged,
    LowEnergy,
    EmptyMagazine,
    WithCargo
);
impl Select {
    fn matches(self, u: &Unit) -> bool {
        match self {
            Self::All => true,
            Self::Idle => u.idle(),
            Self::Air => u.body.air,
            Self::Ground => !u.body.air,
            Self::Armed => u.body.weapon.is_some(),
            Self::Harvesters => u.component(Part::Manipulator),
            Self::Damaged => u.body.hp < u.body.max_hp,
            Self::LowEnergy => u.energy * 4 < u.max_energy,
            Self::EmptyMagazine => u.stations().any(|a| a.barrel(u).is_some() && a.rounds(u) == 0),
            Self::WithCargo => !u.cargo.is_empty(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub action: Op,
    #[serde(default)]
    pub select: Select,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<Shape>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<Pos>,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aim {
    #[default]
    None,
    Point,
    Enemy,
    Friend,
    Site,
}
impl Step {
    fn aim(&self) -> Check<Aim> {
        use Op::*;
        let aim = match self.action {
            Move | Patrol | AttackMove | Formation => Aim::Point,
            Guard | Supply | Repair => Aim::Friend,
            Attack => Aim::Enemy,
            Collect | Inspect => Aim::Site,
            Stop | Hold | Deliver | Return | Scan | Reload | AutoFire | Pursue | Repeat => Aim::None,
            _ => return Err("PERMISSION"),
        };
        if (self.action != Formation && (self.shape.is_some() || self.gap.is_some() || self.wait.is_some()))
            || self.gap.is_some_and(|n| !(1..=30).contains(&n))
            || (self.on.is_some() && !matches!(self.action, Pursue | AutoFire | Repeat))
            || self.offset.is_some_and(|p| aim != Aim::Point || !p.valid())
        {
            return Err("OPTIONS");
        }
        Ok(aim)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Button {
    pub id: String,
    pub label: String,
    pub hint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub icon: Vec<Vec<[u8; 2]>>,
    pub steps: Vec<Step>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Layout {
    pub revision: u64,
    pub theme: Theme,
    pub monitor: Monitor,
    pub map_side: MapSide,
    pub buttons: Vec<Button>,
    #[serde(default)]
    pub presets: Vec<Blueprint>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub parts: Vec<Part>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Edit {
    pub base: u64,
    pub theme: Option<Theme>,
    pub monitor: Option<Monitor>,
    pub map_side: Option<MapSide>,
    pub remove: Option<Vec<String>>,
    pub add: Option<Vec<Button>>,
    pub preset: Option<Preset>,
}
fn identifier(s: &str) -> bool {
    (1..=24).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
impl Layout {
    pub fn check(&self, free_keys: &[String]) -> Check {
        if self.revision >= 9007199254740991 || self.buttons.len() > 6 || self.presets.len() > 24 {
            return Err("SIZE");
        }
        let mut keys = BTreeSet::new();
        let mut ids = BTreeSet::new();
        for b in &self.buttons {
            if !identifier(&b.id) || !ids.insert(&b.id) || !clean(&b.label, 14) || !clean(&b.hint, 118) {
                return Err("BUTTON");
            }
            if let Some(key) = &b.key {
                if !free_keys.contains(key) || !keys.insert(key) {
                    return Err("KEY_BUSY");
                }
            }
            if !(1..=6).contains(&b.icon.len())
                || b.icon.iter().any(|line| {
                    !(2..=20).contains(&line.len())
                        || line.iter().flatten().any(|n| *n > 24)
                        || !line.windows(2).any(|s| s[0] != s[1])
                })
            {
                return Err("ICON");
            }
            b.aim()?;
        }
        let mut projects = BTreeSet::new();
        for p in &self.presets {
            if !identifier(&p.id) || !projects.insert(&p.id) || !clean(&p.name, 40) || p.parts.len() > 58 {
                return Err("PRESET");
            }
            inspect(&p.parts)?;
        }
        Ok(())
    }
    /// Clone, validate and dry-run before changing the active revision.
    pub fn draft(&self, edit: Edit, keys: &[String]) -> Check<Self> {
        if self.revision != edit.base {
            return Err("STALE");
        }
        if edit.theme.is_none()
            && edit.monitor.is_none()
            && edit.map_side.is_none()
            && edit.preset.is_none()
            && edit.add.is_none()
            && edit.remove.is_none()
        {
            return Err("EMPTY");
        }
        let mut next = self.clone();
        if let Some(ids) = edit.remove {
            if !(1..=6).contains(&ids.len()) {
                return Err("SIZE");
            }
            for id in ids {
                next.buttons
                    .remove(next.buttons.iter().position(|b| b.id == id).ok_or("BUTTON")?);
            }
        }
        if let Some(rows) = edit.add {
            if !(1..=6).contains(&rows.len()) {
                return Err("SIZE");
            }
            let mut ids = BTreeSet::new();
            for row in rows {
                if !ids.insert(row.id.clone()) {
                    return Err("BUTTON");
                }
                if let Some(slot) = next.buttons.iter_mut().find(|b| b.id == row.id) {
                    *slot = row
                } else {
                    next.buttons.push(row)
                }
            }
        }
        if let Some(p) = edit.preset {
            next.presets.retain(|v| v.id != p.id);
            next.presets.push(Blueprint {
                id: p.id,
                name: p.name,
                parts: p.parts,
                best: true,
            });
        }
        if let Some(theme) = edit.theme {
            next.theme = theme
        }
        if let Some(monitor) = edit.monitor {
            next.monitor = monitor
        }
        if let Some(side) = edit.map_side {
            next.map_side = side
        }
        next.revision += 1;
        next.check(keys)?;
        Ok(next)
    }
}
#[derive(Debug, Default)]
pub struct Action {
    pub orders: Vec<Order>,
    pub slots: Vec<Pos>,
    pub escort: Option<Escort>,
    pub skipped: Vec<Id>,
}
#[derive(Debug, Default, Clone, Copy)]
pub struct Gesture {
    pub at: Pos,
    pub direction: Option<Pos>,
    pub target: Id,
}
impl Button {
    pub fn aim(&self) -> Check<Aim> {
        if !(1..=8).contains(&self.steps.len()) {
            return Err("SIZE");
        }
        let mut aim = Aim::None;
        let mut formation = false;
        for step in &self.steps {
            let next = step.aim()?;
            if next != Aim::None {
                if aim != Aim::None && aim != next {
                    return Err("GESTURE");
                }
                aim = next;
            }
            if step.action == Op::Formation {
                if formation {
                    return Err("GESTURE");
                }
                formation = true
            }
        }
        Ok(aim)
    }
    pub fn plan(
        &self,
        v: &View,
        map: &w22_protocol::terrain::Map,
        selection: &[Id],
        g: Gesture,
    ) -> Check<Action> {
        let available = match self.aim()? {
            Aim::None => true,
            Aim::Point => g.at.valid(),
            Aim::Friend => v.unit(g.target).is_some() || g.target == v.center.id,
            Aim::Enemy => v.contact(g.target).is_some_and(|c| c.visible),
            Aim::Site => v.site(g.target).is_some_and(|s| !s.empty),
        };
        if !available {
            return Err("TARGET");
        }
        let mut out = Action::default();
        for step in &self.steps {
            let units: Vec<_> = selection
                .iter()
                .filter_map(|&id| v.unit(id))
                .filter(|u| step.select.matches(u))
                .filter(|u| {
                    if u.linked || step.action == Op::Stop {
                        true
                    } else {
                        if !out.skipped.contains(&u.body.id) {
                            out.skipped.push(u.body.id)
                        }
                        false
                    }
                })
                .collect();
            if units.is_empty() {
                continue;
            }
            let delta = step.offset.unwrap_or_default();
            let at = g.at.offset(delta.x, delta.y);
            if step.action.destination() && !at.valid() {
                return Err("POINT");
            }
            if step.action == Op::Formation {
                let escort = formation::prepare(v, map, &units, at, g.direction, step)?;
                out.slots = escort.destination()?;
                out.orders.extend(escort.issue());
                if !escort.last() {
                    out.escort = Some(escort)
                }
                continue;
            }
            let mut order = Order::new(step.action).group(units.iter().map(|u| u.body.id).collect());
            if step.action.object() {
                order.target = g.target
            }
            if step.action.destination() {
                order = order.at(at);
                out.slots.push(at)
            }
            if matches!(step.action, Op::AutoFire | Op::Pursue | Op::Repeat) {
                order.on = Some(step.on.unwrap_or(true))
            }
            if step.action == Op::Move && out.orders.iter().any(|c| c.op == Op::Move) {
                order.append = true
            }
            out.orders.push(order);
        }
        if out.orders.is_empty() {
            return Err(if out.skipped.is_empty() { "EMPTY" } else { "RADIO" });
        }
        if out.orders.len() > 32 {
            return Err("SIZE");
        }
        for c in &out.orders {
            c.check()?
        }
        Ok(out)
    }
}
