mod alerts;
mod ammunition;
mod arrival;
mod briefing;
mod commands;
mod equipment;
mod events;
use w22_orders::harvest;
mod hud;
mod input;
mod labels;
mod links;
mod march;
mod march_ui;
mod orders;
mod outbox;
mod overlay;
mod personal;
mod radar_map;
mod ranges;
mod sightings;
mod sourcing;
mod squad;
mod stock_watch;
use equipment::Sheet;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Mode {
    #[default]
    Normal,
    Relay,
    Component,
    Serial,
    Mount(Id, usize),
}
use w22_companion::controls::{Aim, Gesture, Layout};
pub(super) fn command_name(op: Op) -> &'static str {
    order_name(op)
}
use super::*;
use commands::{on, order_name, step_name, usable, wait_name};
use egui::Color32 as Color;
enum Action {
    Send(Order),
    March(Box<march::Plan>),
    CancelLocal(usize, Id),
    Local(w22_companion::controls::Action),
    Open(Page),
    WorkshopProject,
    Suggested(w22_orders::guidance::Project),
    Tip(&'static str),
    Harvest(Vec<Id>, bool),
    Request(Request),
}
use crate::scene::{
    Display, Renderer,
    camera::{Camera, mini, unmini},
    frame::Sample,
};
use egui::{Pos2, Vec2};
use w22_protocol::{
    catalog::Part,
    math::{EDGE, HZ, pt},
    state::{Body, TaskKind, Unit, Wait},
    terrain::Map,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Focus {
    Unit(Id),
    Center,
    Workshop,
    Pile(Id),
    Contact(Id),
    Shop(usize),
}

fn role(u: &Unit) -> usize {
    if harvest::armed(u) {
        3
    } else if u.component(Part::Manipulator) {
        1
    } else if u.body.air {
        2
    } else {
        0
    }
}
fn ready_for_orders(u: &Unit) -> bool {
    u.linked && u.online() && u.idle()
}

pub(super) struct Battle {
    pending: outbox::Outbox,
    pub(super) fabrication: Option<fabrication::Plan>,
    pub(super) harvest: harvest::Harvest,
    #[cfg(all(test, debug_assertions))]
    pub(super) spawn: Vec<Body>,
    march: march::March,
    watch: stock_watch::Watch,
    briefing: briefing::Briefing,
    arrival: Vec<(Id, Pos)>,
    sheet: Option<Sheet>,
    special: Mode,
    pub cam: Camera,
    pub selection: Vec<Id>,
    selected_rows: Vec<usize>,
    presets: std::collections::BTreeMap<Id, Vec<Part>>,
    last_clicked: Option<Id>,
    pub focus: Option<Focus>,
    pub last_group: Option<(usize, Instant)>,
    pub groups: [Vec<Id>; 10],
    fixed: [bool; 10],
    pub custom: Option<usize>,
    pub mode: Option<Op>,
    pub page: usize,
    pub inspect: bool,
    ranges: bool,
    alarm: Option<alerts::Alarm>,
    sightings: sightings::Sightings,
    pub target: Option<(Pos, Instant, Op)>,
    pub hover: Option<Focus>,
    pub dragging: Option<Pos2>,
    journal: events::Journal,
    filters: Option<sourcing::Picker>,
    pub mini: Option<TextureHandle>,
    pub mini_tick: i64,
    lens: radar_map::Lens,
    squad_tab: squad::Tab,
    pub group_scroll: f32,
    pub industry_scroll: f32,
    pub task_scroll: f32,
}
impl Battle {
    pub(super) fn schedule(&mut self, v: &View, order: Order) -> Result<(Vec<Order>, usize), &'static str> {
        let spread = order.units.len() > 1 && matches!(order.op, Op::Move | Op::AttackMove | Op::Patrol);
        let slots = if spread {
            let obstacles = w22_companion::formation::obstacles(v, &self.cam.map);
            let Some(result) = arrival::destinations(v, obstacles, &order) else {
                self.target = None;
                return Err("Для отряда мало места. Укажите свободный участок.");
            };
            result
        } else {
            Vec::new()
        };
        let replacing = self.march.active().then(|| order.clone());
        let result = self.pending.queue(v, order, &slots)?;
        if let Some(sent) = replacing {
            self.march.replace(&sent)
        }
        self.arrival = slots;
        Ok(result)
    }
    pub(super) fn supersede(&mut self, order: &Order) {
        self.march.replace(order);
        self.pending.replace(order)
    }

    // Automatic role groups follow production. An explicit assignment from
    // either keyboard or assistant belongs to the player for the rest of play.
    pub(super) fn set_group(&mut self, n: usize, ids: Vec<Id>) {
        self.groups[n] = ids;
        self.fixed[n] = true;
    }
    fn roster(&mut self, v: &View) {
        let lookup = crate::scene::frame::by_id(&v.units, |u| u.body.id);
        for (n, ids) in self.groups.iter_mut().enumerate() {
            if self.fixed[n] {
                ids.retain(|&id| lookup(id).is_some());
            } else {
                ids.clear();
            }
        }
        // Record the build before any field replacements. Neither serial numbers,
        // wear, ammunition nor cargo identify a preset.
        self.presets.retain(|&id, _| lookup(id).is_some());
        for u in &v.units {
            self.presets.entry(u.body.id).or_insert_with(|| {
                let mut kinds: Vec<_> = u
                    .parts
                    .iter()
                    .map(|p| p.kind)
                    .filter(|k| k.gun().is_none() && !k.ammo())
                    .collect();
                kinds.sort_unstable();
                // Main vs exposed is a different configuration, even when
                // the same two modules were used and the names match.
                for mount in u.stations() {
                    kinds.push(mount.weapon.module());
                    if let Some(m) = u.parts.iter().find(|k| k.id == mount.mag) {
                        kinds.push(m.kind);
                    }
                }
                kinds
            });
            let n = role(u);
            if n > 0 && !self.fixed[n] {
                self.groups[n].push(u.body.id);
            }
        }
    }
    pub(super) fn sync_harvest(&mut self, settings: &[(Id, bool)]) {
        for &(id, on) in settings {
            self.harvest.toggle(&[id], on);
        }
    }
    pub(super) fn defer_harvest(&mut self, order: &Order, tick: i64) {
        if outbox::route(order.op) || matches!(order.op, Op::Stop | Op::Cancel | Op::Repeat | Op::Filter) {
            self.harvest.manual(order, tick);
        }
    }
    pub(super) fn gather(&mut self, v: &View, allowed: impl Fn(Id) -> bool) -> Vec<Order> {
        let reserved = self
            .pending
            .entries
            .iter()
            .flat_map(|o| o.units.iter().copied())
            .collect();
        self.harvest.step(v, &reserved, allowed)
    }
    fn toggle_harvest(&mut self, v: &View, out: &mut Vec<Action>) {
        if v.eliminated {
            return;
        }
        let ids = self.eligible(v, Op::Collect);
        if ids.is_empty() {
            return;
        }
        let enable = !self
            .units(v)
            .filter(|u| usable(u, Op::Collect))
            .all(|u| self.harvest.enabled(u));
        self.mode = None;
        self.custom = None;
        self.special = Mode::Normal;
        out.push(Action::Harvest(ids, enable));
    }
    pub(super) fn release(&mut self, v: &View, previous: Option<&View>) -> Vec<Order> {
        self.listen_for_attacks(v, previous);
        self.roster(v);
        let mut orders = self.pending.release(v);
        orders.extend(self.march.advance(v, &self.cam.map, &mut self.pending));
        orders
    }
    pub(super) fn new(view: &View) -> Self {
        let map = Arc::new(Map::at_corners(
            seed_number(&view.seed).unwrap_or_default(),
            &view.deployment.corners[..view.participants],
        ));
        let mut cam = Camera::new(map, view.home.at.offset(view.home.sx * 3100, -view.home.sy * 500));
        cam.span = 35400.;
        let id = view.units.first().map(|u| u.body.id);
        let mut result = Self {
            pending: outbox::Outbox::default(),
            fabrication: None,
            harvest: Default::default(),
            #[cfg(all(test, debug_assertions))]
            spawn: view.units.iter().map(|u| u.body).collect(),
            march: march::March::default(),
            watch: Default::default(),
            briefing: Default::default(),
            arrival: vec![],
            sheet: None,
            special: Mode::Normal,
            cam,
            selection: id.into_iter().collect(),
            selected_rows: Vec::new(),
            presets: Default::default(),
            last_clicked: None,
            focus: id.map(Focus::Unit),
            groups: Default::default(),
            fixed: std::array::from_fn(|n| !(1..=3).contains(&n)),
            last_group: None,
            mode: None,
            custom: None,
            page: 0,
            inspect: false,
            ranges: false,
            alarm: None,
            sightings: Default::default(),
            target: None,
            hover: None,
            dragging: None,
            journal: Default::default(),
            filters: None,
            mini: None,
            mini_tick: -1,
            lens: Default::default(),
            squad_tab: Default::default(),
            group_scroll: 0.,
            industry_scroll: 0.,
            task_scroll: 0.,
        };
        result.roster(view);
        result
    }
    pub(super) fn dismiss(&mut self) -> bool {
        if self.filters.as_mut().is_some_and(|f| f.back()) {
            return true;
        }
        if self.sheet.take().is_some() || self.filters.take().is_some() {
            return true;
        }
        if std::mem::take(&mut self.journal.open) {
            return true;
        }
        self.dragging = None;
        self.march.quick = false;
        self.special = Mode::Normal;
        self.custom.take().is_some() || self.mode.take().is_some()
    }
    #[cfg(debug_assertions)]
    pub(super) fn sample_panel(&mut self, v: &View, name: &str) {
        let Some(id) = v.units.first().map(|u| u.body.id) else {
            return;
        };
        let air = v
            .units
            .iter()
            .find(|u| u.body.air)
            .map(|u| u.body.id)
            .unwrap_or(id);
        match name {
            "more" => self.page = 1,
            "next" => self.page = 2,
            "air" => self.choose(Some(Focus::Unit(air)), false),
            "height" => {
                self.choose(Some(Focus::Unit(air)), false);
                self.sheet = Some(Sheet::new(v, air, Some(Op::Move), 0))
            }
            "raw" => self.sheet = Some(Sheet::new(v, id, Some(Op::LoadRaw), 0)),
            "inventory" => self.sheet = Some(Sheet::new(v, id, None, 0)),
            _ => {}
        }
    }
    fn validate(&mut self, v: &View) {
        self.sightings.retain(v);
        self.journal.observe(v);
        if v.finished.is_some() || v.eliminated {
            self.sheet = None;
            self.filters = None
        }
        if self.mode.is_none() {
            self.special = Mode::Normal
        }
        // Only row offsets are cached. Every use below checks the ID
        // against this view, including selection changes during input.
        let matches_rows = self.selection.len() == self.selected_rows.len()
            && self
                .selection
                .iter()
                .zip(&self.selected_rows)
                .all(|(&id, &i)| v.units.get(i).is_some_and(|u| u.body.id == id));
        if !matches_rows {
            self.selected_rows.clear();
            let lookup = crate::scene::frame::positions(&v.units, |u| u.body.id);
            self.selection.retain(|&id| {
                let Some(i) = lookup(id) else {
                    return false;
                };
                self.selected_rows.push(i);
                true
            });
        }
        if self.focus.is_some_and(|f| match f {
            Focus::Unit(id) => v.unit(id).is_none(),
            Focus::Contact(id) => {
                !v.contact(id).is_some_and(|c| self.sightings.show(c))
                    && !v.radar.iter().any(|r| r.unit == id)
            }
            Focus::Pile(id) => v.site(id).is_none(),
            Focus::Shop(side) => !v.shops.iter().any(|b| b.side == side),
            _ => false,
        }) {
            self.focus = self.selection.first().copied().map(Focus::Unit)
        }
        if let Mode::Mount(id, number) = self.special
            && (self.selection != [id]
                || v.unit(id)
                    .is_none_or(|u| u.station(number).and_then(|a| a.barrel(u)).is_none()))
        {
            self.special = Mode::Normal;
            self.mode = None;
        }
        if self.mode == Some(Op::Formation) && (self.selection.len() < 2 || v.eliminated) {
            self.mode = None;
            self.dragging = None;
        }
        if self.mode != Some(Op::Formation) {
            self.march.quick = false
        }
        if self.selection.is_empty() {
            self.custom = None;
            if self.mode != Some(Op::Rally) {
                self.mode = None
            }
        }
    }
}
#[derive(Clone, Copy)]
struct Frames {
    top: Rect,
    bottom: Rect,
    area: Rect,
    s: f32,
}
impl Frames {
    fn new(pen: &Pen<'_>) -> Self {
        let all = pen.bounds;
        let s = pen.s.min(all.width() / 1540.).min(all.height() / 817.);
        let top = box_at(all.left(), all.top(), all.width(), 32. * s);
        let bottom = box_at(all.left(), all.bottom() - 139. * s, all.width(), 139. * s);
        let area = Rect::from_min_max(top.left_bottom(), bottom.right_top());
        Self { top, bottom, area, s }
    }

    // Work in window coordinates, independent of the field and the HUD scale.
    fn edge_band(self) -> Vec2 {
        let bounds = self.top.union(self.bottom);
        let reference = (bounds.width() / 1280.).min(bounds.height() / 720.);
        vec2(10., 7.) * reference.clamp(0.75, 2.)
    }

    fn view_button(self, row: usize) -> Rect {
        let s = self.s;
        let inset = (10. * s).max(self.edge_band().x + 2. * s);
        Rect::from_center_size(
            self.area.right_top() + vec2(-inset - 13.5 * s, (24. + 32. * row as f32) * s),
            Vec2::splat(27. * s),
        )
    }
}

impl Client {
    // All clients display the winning setting from the signed input window.
    // Avoid starting a local trip from a switch a teammate may override.
    pub(super) fn set_harvest(&mut self, ids: Vec<Id>, enabled: bool) -> w22_protocol::fitting::Check<bool> {
        if self.read_only() {
            return Err("OBSERVER");
        }
        let v = self.view.as_ref().ok_or("NO_MATCH")?;
        if v.eliminated || v.finished.is_some() {
            return Err("READ_ONLY");
        }
        if v.crew.is_some() {
            return self
                .request(Request::Collection { ids, enabled })
                .then_some(true)
                .ok_or("CONNECTION");
        }
        // Keep the local switch as responsive as before. The core records
        // the preference only so that saving a training game preserves it.
        if !self.request(Request::Collection {
            ids: ids.clone(),
            enabled,
        }) {
            return Err("CONNECTION");
        }
        self.battle
            .as_mut()
            .ok_or("NO_MATCH")?
            .harvest
            .toggle(&ids, enabled);
        Ok(false)
    }

    pub(super) fn battlefield(&mut self, ui: &mut Ui, pen: &Pen<'_>) {
        let Some(v) = self.view.as_deref() else { return };
        let replay = self.read_only();
        let frames = Frames::new(pen);
        let fps = self.fps();
        let state = self.battle.get_or_insert_with(|| Battle::new(v));
        state.validate(v);
        self.adaptive
            .reset_if_changed(self.profile.quality, self.profile.auto_quality, fps);
        let plan = self.adaptive.plan(self.profile.quality);
        let q = plan.quality;
        state.cam.resize(frames.area, q.distance);
        let dt = self.last.elapsed().as_secs_f32().min(0.10);
        let sample = self.timeline.sample(v, self.previous.as_deref(), Instant::now());
        state.track_camera(v, &sample);
        let restored = self.page == Page::Battle
            && self.paused
            && self
                .room
                .as_ref()
                .is_some_and(|r| r.mode == w22_protocol::wire::Mode::Local && r.continuation.is_some())
            && state.sheet.is_none()
            && state.filters.is_none();
        let resume = Rect::from_center_size(
            pos2(frames.area.center().x, frames.area.top() + 78. * frames.s),
            vec2(240., 40.) * frames.s,
        );
        let blocked = ui.input(|i| {
            i.pointer
                .latest_pos()
                .is_some_and(|p| self.saves.hit(p) || (restored && resume.contains(p)))
        });
        let active = self.page == Page::Battle && !blocked;
        let mut actions = vec![];
        if let Some(reason) = state.march.notice.take() {
            actions.push(Action::Tip(reason))
        }
        if active && state.filters.is_none() && state.sheet.is_none() {
            state.control(
                ui,
                v,
                &sample,
                &self.profile,
                &self.ai.state.layout,
                frames,
                dt,
                replay,
                &mut actions,
            )
        }
        let scene = self
            .scene
            .get_or_insert_with(|| Renderer::acquire(&mut self.preparing, &self.graphics, &self.assets, q));
        scene.set_plan(plan.path);
        #[cfg(debug_assertions)]
        if let Ok(path) = std::env::var("W22_TEST_RENDER") {
            use crate::adaptive::Path;
            scene.set_plan(match path.as_str() {
                "cpu" => Path::Processor,
                "gpu" => Path::Graphics,
                _ => plan.path,
            });
        }
        let texture = scene.field(Display {
            camera: &state.cam,
            state: v,
            frame: &sample,
            quality: q,
            dt,
            reduced: self.profile.reduced,
            // The roof can hide the apron in the two south-facing camera views.
            opened: state.inspect
                || (v.shop.sy > 0 && v.lines.iter().any(|l| l.job.as_ref().is_some_and(|j| j.blocked))),
            pixels: ui.ctx().pixels_per_point(),
        });
        let p = &pen.p;
        p.image(
            texture,
            frames.area,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            egui::Color32::WHITE,
        );
        let briefing = active
            && !replay
            && !state.watch.open
            && state.sheet.is_none()
            && state.filters.is_none()
            && self
                .room
                .as_ref()
                .is_some_and(|r| r.mode == w22_protocol::wire::Mode::Local);
        state.briefing.refresh(v, briefing);
        state.briefing.route(pen, frames, &state.cam, v);
        state.overlay(ui, v, pen, &sample, frames, replay, &scene.waiting_units);
        if !replay {
            state.personal_overlay(ui, v, pen, frames, &self.ai.state)
        }
        p.rect_filled(frames.top, 0., pen.c.panel);
        p.rect_filled(frames.bottom, 0., pen.c.bg);
        state.hud(
            ui,
            pen,
            frames,
            v,
            self.room.as_ref(),
            &self.profile,
            &self.ai.state.layout,
            self.ai.badge(),
            active && state.filters.is_none() && state.sheet.is_none(),
            replay,
            self.paused,
            self.rate,
            &mut actions,
        );
        if briefing {
            state.show_objective(
                ui,
                pen,
                frames,
                v,
                state.mode.is_none() && state.custom.is_none(),
                &mut actions,
            );
        }
        if active
            && !replay
            && state.watch.open
            && state.filters.is_none()
            && state.sheet.is_none()
            && let Some(project) = self
                .editor
                .as_ref()
                .map(editor::Editor::project)
                .or_else(|| self.profile.projects.first())
        {
            state.project_card(
                ui,
                pen,
                frames,
                v,
                project,
                state.mode.is_none() && state.custom.is_none(),
                &mut actions,
            );
        }
        if active && state.journal.open && state.filters.is_none() && state.sheet.is_none() {
            state.history(ui, pen, frames, v, replay || v.eliminated);
        }
        if active
            && !replay
            && let Some(mut sheet) = state.sheet.take()
            && sheet.show(ui, pen, v, &mut actions)
        {
            state.sheet = Some(sheet)
        }
        if active && state.filters.is_some() {
            state.filter_dialog(
                ui,
                pen,
                v,
                &self.profile.projects,
                &self.ai.state.layout.presets,
                &mut actions,
            )
        }
        if restored
            && (pen.button(
                ui,
                "resume-position",
                resume,
                "play",
                "Продолжить  ·  Enter",
                Kind::Primary,
            ) || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)))
        {
            actions.push(Action::Request(Request::Pause { yes: false }));
        }
        if let Some(e) = scene.error() {
            pen.left(frames.top, e, font(12. * frames.s), pen.c.red);
            if cfg!(debug_assertions) {
                eprintln!("{e}");
            }
        }
        for action in actions {
            match action {
                Action::Send(order) => self.order(order),
                Action::March(plan) => {
                    let (Some(battle), Some(v)) = (&mut self.battle, &self.view) else {
                        continue;
                    };
                    if replay || v.finished.is_some() || v.eliminated {
                        continue;
                    }
                    let members = Order::new(Op::Move).group(plan.route.ids.clone());
                    let skipped = plan.skipped;
                    match battle.dispatch_march(v, *plan) {
                        Ok(orders) => {
                            self.ai.state.override_orders(&members);
                            for o in orders {
                                self.local_input(o);
                            }
                            self.audio.cue(Cue::Order);
                            if skipped > 0 {
                                self.report(
                                    &format!(
                                        "В строю {} из {} · остальные недоступны",
                                        members.units.len(),
                                        members.units.len() + skipped
                                    ),
                                    true,
                                )
                            }
                        }
                        Err(reason) => self.report(reason, true),
                    }
                }
                Action::CancelLocal(i, id) => {
                    if let Some(b) = self.battle.as_mut() {
                        b.pending.cancel(i, id)
                    }
                }
                Action::Local(plan) => {
                    let skipped = plan.skipped.len();
                    for order in plan.orders {
                        self.ai.state.override_orders(&order);
                        if let Some(b) = &mut self.battle {
                            b.supersede(&order);
                        }
                        self.local_input(order);
                    }
                    self.ai.state.escort = plan.escort;
                    self.audio.cue(Cue::Order);
                    if skipped > 0 {
                        self.report(&format!("Вне связи  ·  {}", skipped), true)
                    }
                }
                Action::Open(Page::Assistant) if self.ai.state.offer.is_some() => self.ai.review = true,
                Action::Suggested(role) => {
                    let editor = self
                        .editor
                        .get_or_insert_with(|| editor::Editor::new(&self.profile));
                    let changed = editor.suggest(&self.profile, role);
                    self.push(Page::Workshop);
                    if !changed {
                        self.report("Открыт ваш текущий проект. Выберите пресет в списке.", false);
                    }
                }
                Action::WorkshopProject => {
                    if let Some(editor) = &mut self.editor {
                        editor.show_project()
                    }
                    self.push(Page::Workshop)
                }
                Action::Open(page) => self.push(page),
                Action::Tip(t) => self.report(t, false),
                Action::Harvest(ids, enabled) => {
                    let claim = self.ai.state.role == w22_companion::session::Role::Pilot;
                    if claim {
                        self.ai.state.manual.extend(&ids);
                    }
                    match self.set_harvest(ids, enabled) {
                        Ok(true) => self.report(
                            if enabled {
                                "Включаем автосбор"
                            } else {
                                "Выключаем автосбор"
                            },
                            false,
                        ),
                        Ok(false) => self.report(
                            if enabled {
                                "Автосбор включён"
                            } else {
                                "Автосбор выключен"
                            },
                            false,
                        ),
                        Err("CONNECTION") => (),
                        Err(_) => self.report("Автосбор недоступен", true),
                    }
                }
                Action::Request(r) => {
                    self.request(r);
                }
            }
        }
    }
}

#[cfg(all(test, debug_assertions))]
pub(in crate::ui) use input::check_selection;
#[cfg(all(test, debug_assertions))]
pub(in crate::ui) use links::check as check_links;

// Exercise the client's group picker on two copies of an observed fighter.
// No sample object or order is ever sent to the running game.
#[cfg(all(test, debug_assertions))]
pub(in crate::ui) fn check_supply_selection(v: &View, fighter: Id) {
    use w22_protocol::catalog::Item;
    let mut sample = v.clone();
    let mut gun = v.unit(fighter).unwrap().clone();
    gun.body.at = v.shop.lanes[0].at;
    gun.queue.clear();
    gun.cargo.clear();
    gun.body.id = 101;
    let mag = gun.parts.iter_mut().find(|p| p.id == gun.mag).unwrap();
    mag.rounds = 0;
    let kind = mag.kind;
    sample.units = vec![gun.clone(), gun];
    sample.units[1].body.id = 102;
    sample.warehouse = vec![Item::new(kind, 201), Item::new(kind, 202)];
    let plan = equipment::reload_orders(&sample, &[102, 101], &[]);
    assert_eq!(plan.len(), 2);
    assert_eq!(plan[0].units, [101]);
    assert_eq!(plan[1].units, [102]);
    assert_eq!((plan[0].item, plan[1].item), (201, 202));
    sample.warehouse.pop();
    assert_eq!(equipment::reload_orders(&sample, &[101, 102], &[]).len(), 1);
    assert!(equipment::reload_orders(&sample, &[102], &plan[..1]).is_empty());
}
