mod panel;
use super::*;
use crate::profile::{self, KEYS};
pub(super) use panel::symbol;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use w22_companion::{
    controls::{Layout, Theme},
    link::{Call, EndpointServer},
    session::{Context as Access, Effect, Role, Session, ok},
};
use w22_protocol::release::limited;

fn open_keys(profile: &Profile) -> Vec<String> {
    egui::Key::ALL
        .iter()
        .copied()
        .filter(|&key| {
            profile::assignable(key)
                && KEYS
                    .iter()
                    .all(|(action, _, _)| profile.key(action) != key.name())
        })
        .map(|key| key.name().into())
        .collect()
}
const FILE: &str = "controls.json";
fn stored(profile: &Profile) -> Result<Layout> {
    let path = Profile::folder()?.join(FILE);
    if !path.try_exists()? {
        return Ok(Layout::default());
    }
    let mut layout: Layout = serde_json::from_slice(&limited(&path, 256 * 1024)?)?;
    let available = open_keys(profile);
    // Installed keyboard bindings always take priority over an old extension.
    for button in &mut layout.buttons {
        if button.key.as_ref().is_some_and(|k| !available.contains(k)) {
            button.key = None
        }
    }
    layout.check(&available).map_err(anyhow::Error::msg)?;
    Ok(layout)
}
#[derive(Default)]
pub(super) struct Assistant {
    pub state: Session,
    endpoint: Option<EndpointServer>,
    pub review: bool,
    pub scroll: f32,
    pub details: Option<usize>,
    pub alert: bool,
    pub offer_scroll: f32,
    saved: u64,
    local_error: bool,
    last_poll: i64,
}
impl Assistant {
    pub fn new(profile: &Profile) -> Self {
        let mut a = Self::default();
        match stored(profile) {
            Ok(layout) => {
                a.saved = layout.revision;
                a.state.layout = layout
            }
            Err(_) => a.local_error = true,
        }
        a
    }
    pub fn close(&mut self) {
        self.endpoint = None;
        self.state.role = Role::Off;
        self.state.edit = false;
        self.state.offer = None;
        self.review = false;
        self.state.manual.clear();
        self.state.escort = None;
        self.state.calls = 0;
        self.state.last_call.clear()
    }
    pub fn leave(&mut self, profile: &Profile) {
        self.close();
        *self = Self::new(profile)
    }
    fn grant(&mut self, role: Role, edit: bool) -> Result<()> {
        // A permission change invalidates all requests that entered the old
        // inbox, even if a particular request would still be permitted.
        self.endpoint = None;
        self.state.role = Role::Off;
        self.state.edit = false;
        if role == Role::Off {
            self.close();
            return Ok(());
        }
        let endpoint = EndpointServer::open()?;
        self.endpoint = Some(endpoint);
        self.state.role = role;
        self.state.edit = edit;
        self.state.last_call.clear();
        self.state.calls = 0;
        if role != Role::Pilot {
            self.state.manual.clear()
        }
        Ok(())
    }
    pub fn apply_skin(&self, p: &mut Pen<'_>) {
        let dark = !p.c.light;
        let (light, bright) = match self.state.layout.theme {
            Theme::Ocean => return,
            Theme::Mint => (0x006952, 0x62efbc),
            Theme::Ember => (0xa63224, 0xff967e),
            Theme::Violet => (0x64309a, 0xd7b5ff),
            Theme::Amber => (0x884000, 0xffce6b),
        };
        p.c.accent = rgb(if dark { bright } else { light });
        p.c.brand = p.c.accent;
        p.c.action = if dark { DARK } else { WHITE };
        p.c.focused =
            p.c.control
                .lerp_to_gamma(p.c.accent, if dark { 0.12 } else { 0.10 });
    }
    pub fn badge(&self) -> &'static str {
        if self.state.offer.is_some() {
            if self.state.role == Role::Pilot {
                "ИИ · План"
            } else {
                "Совет"
            }
        } else {
            self.state.role.label()
        }
    }
}
impl Client {
    pub(super) fn change_access(&mut self, role: Role, edit: bool) {
        if self.is_replay() && role != Role::Off || self.read_only() && role == Role::Pilot {
            return;
        }
        if self.ai.grant(role, edit).is_err() {
            self.report(
                "Не удалось открыть MCP. Проверьте, не подключена ли другая копия игры.",
                true,
            );
        }
    }
    fn dispatch_ai(&mut self, call: &Call) -> Value {
        let state = self.battle.as_ref();
        let rights = Access {
            view: self.view.as_deref(),
            map: state.map(|s| &*s.cam.map),
            paused: self.paused || !self.waiting.is_empty(),
            projects: &self.profile.projects,
            keys: &open_keys(&self.profile),
            selected: state.map_or(&[], |s| s.selection.as_slice()),
            groups: state.map(|g| &g.groups),
            harvest: state.map(|g| &g.harvest),
        };
        let res = self.ai.state.call(call, &rights);
        match res {
            Err(code) => w22_companion::error(code),
            Ok(Effect::Data(mut value)) => {
                if call.name == "read_client" {
                    // Neither profile identifiers nor votes are MCP capabilities.
                    value["saving"] = json!({
                        "writing":self.saves.writing,
                        "lastTick":self.saves.last.as_ref().map(|s|s.tick),
                        "vote":self.saves.pending.as_ref().map(|p|json!({
                           "tick":p.tick,"approved":p.approved,"total":p.total,"voted":p.voted,
                           "seconds":p.seconds
                        }))
                    });
                }
                ok(value)
            }
            Ok(Effect::Submit(orders)) => {
                let mut numbers = Vec::new();
                for order in orders {
                    if let Some(b) = &mut self.battle {
                        b.supersede(&order);
                        b.defer_harvest(&order, self.view.as_ref().map_or(0, |v| v.tick));
                    }
                    self.serial += 1;
                    if !self.request(Request::Input {
                        number: self.serial,
                        order: Box::new(order),
                    }) {
                        break;
                    }
                    self.ai.state.remember(self.serial);
                    numbers.push(self.serial)
                }
                if numbers.is_empty() {
                    return w22_companion::error("CONNECTION");
                }
                ok(json!({"submitted":numbers}))
            }
            Ok(Effect::Collection(ids, enabled)) => {
                let count = ids.len();
                match self.set_harvest(ids, enabled) {
                    Ok(pending) => ok(json!({"count":count,"enabled":enabled,"pending":pending})),
                    Err(code) => w22_companion::error(code),
                }
            }
            Ok(Effect::Group(n, ids)) => {
                if let Some(b) = &mut self.battle {
                    b.set_group(n, ids);
                    ok(json!({"slot":n}))
                } else {
                    w22_companion::error("NO_MATCH")
                }
            }
            Ok(Effect::Revised) => {
                self.ai.details = None;
                if let Some(b) = &mut self.battle {
                    b.custom = None
                }
                self.report(
                    "Правки MCP применены. Отменить их можно в разделе «Нейросеть».",
                    false,
                );
                ok(json!({"revision":self.ai.state.layout.revision,"issued":false}))
            }
            Ok(Effect::Proposed) => {
                self.ai.offer_scroll = 0.;
                self.report("Советник предлагает план. Нажмите «Совет» для просмотра.", false);
                ok(json!({"accepted":false,"pending":true}))
            }
        }
    }
    pub(super) fn poll_ai(&mut self) {
        if self.ai.endpoint.is_some()
            && (self.is_replay() || self.read_only() && self.ai.state.role == Role::Pilot)
        {
            self.ai.close()
        }
        if let Some(pending) = self.ai.endpoint.as_ref().and_then(|e| e.inbox.try_recv().ok()) {
            let reply = if pending.fresh() {
                self.dispatch_ai(&pending.call)
            } else {
                w22_companion::error("STALE")
            };
            pending.finish(reply);
            if std::mem::take(&mut self.ai.state.protected_warning) {
                self.ai.close();
                self.ai.alert = true;
            }
        }
        let (Some(v), Some(b)) = (&self.view, &self.battle) else {
            return;
        };
        if self.ai.last_poll == v.tick {
            return;
        }
        self.ai.last_poll = v.tick;
        if !self.ai.state.manual.is_empty() {
            let ids = BTreeSet::<_>::from_iter(v.units.iter().map(|u| u.body.id));
            self.ai.state.manual.retain(|id| ids.contains(id))
        }
        if self.read_only() || self.paused || v.finished.is_some() || v.eliminated || !self.waiting.is_empty()
        {
            return;
        }
        if let Some(active) = &mut self.ai.state.escort {
            let result = active.advance(v, &b.cam.map);
            if active.last() || result.is_err() {
                self.ai.state.escort = None
            }
            match result {
                Ok(orders) => {
                    for o in orders {
                        self.local_input(o);
                    }
                }
                Err(code) => self.report(
                    match code {
                        "RADIO" => "Строй остановлен. Участник вне связи.",
                        "POWER" => "Строй остановлен. Не хватает заряда.",
                        _ => "Движение строем прервано. Проверьте маршрут и состав группы.",
                    },
                    true,
                ),
            }
        }
    }
    pub(super) fn local_input(&mut self, order: Order) {
        if let Some(b) = &mut self.battle {
            b.defer_harvest(&order, self.view.as_ref().map_or(0, |v| v.tick));
        }
        self.submit_local(order);
    }
    pub(super) fn submit_local(&mut self, order: Order) {
        self.submit_numbered(order);
    }
    pub(super) fn submit_numbered(&mut self, order: Order) -> Option<u64> {
        if self.read_only() {
            return None;
        }
        self.serial += 1;
        self.request(Request::Input {
            number: self.serial,
            order: Box::new(order),
        })
        .then_some(self.serial)
    }
    pub(super) fn control_warning(&mut self, ui: &Ui, p: &Pen<'_>) {
        if !self.ai.alert {
            return;
        }
        let (s, c) = (p.s, p.c);
        let r = Rect::from_center_size(p.bounds.center(), vec2(646., 268.) * s);
        p.p.rect_filled(p.bounds, 0., egui::Color32::from_black_alpha(158));
        p.card(r);
        let area = r.shrink(27. * s);
        p.left(
            box_at(area.left(), area.top(), area.width(), 34. * s),
            "Доступ нейросети остановлен",
            title(24. * s),
            c.red,
        );
        p.paragraph(
            Rect::from_min_max(area.min + vec2(0., 54. * s), area.max),
            w22_companion::STOP,
            font(16.2 * s),
            c.text,
        );
        p.left(
            box_at(area.left(), area.bottom() - 40. * s, 360. * s, 40. * s),
            "Матч продолжается. Управление у вас.",
            bold(14.1 * s),
            c.good,
        );
        if p.button(
            ui,
            "ack-stop",
            box_at(
                area.right() - 142. * s,
                area.bottom() - 40. * s,
                142. * s,
                40. * s,
            ),
            "ok",
            "Понятно",
            Kind::Primary,
        ) {
            self.ai.alert = false
        }
    }
}
