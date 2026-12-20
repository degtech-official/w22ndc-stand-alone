mod commands;
mod equipment;
mod hud;
mod input;
mod labels;
mod orders;
mod outbox;
mod overlay;
mod personal;
use equipment::Sheet;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Mode {
    #[default]
    Normal,
    Relay,
    Component,
    Serial,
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
    CancelLocal(usize, Id),
    Local(w22_companion::controls::Action),
    Open(Page),
    Tip(&'static str),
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
pub(super) struct Battle {
    pending: outbox::Outbox,
    sheet: Option<Sheet>,
    special: Mode,
    pub cam: Camera,
    pub selection: Vec<Id>,
    pub focus: Option<Focus>,
    pub last_group: Option<(usize, Instant)>,
    pub groups: [Vec<Id>; 10],
    pub custom: Option<usize>,
    pub mode: Option<Op>,
    pub page: usize,
    pub inspect: bool,
    pub target: Option<(Pos, Instant, Op)>,
    pub hover: Option<Focus>,
    pub dragging: Option<Pos2>,
    pub expand: bool,
    pub filters: Option<Vec<Part>>,
    pub mini: Option<TextureHandle>,
    pub mini_tick: i64,
    pub group_scroll: f32,
    pub industry_scroll: f32,
    pub event_scroll: f32,
    pub task_scroll: f32,
}
impl Battle {
    pub(super) fn hold(&mut self, v: &View, order: &mut Order) -> usize {
        self.pending.hold(v, order)
    }
    pub(super) fn release(&mut self, v: &View) -> Vec<Order> {
        self.pending.release(v)
    }
    pub(super) fn new(view: &View) -> Self {
        let map = Arc::new(Map::for_sides(
            seed_number(&view.seed).unwrap_or_default(),
            view.participants,
        ));
        let mut cam = Camera::new(
            map,
            view.home.at.offset(view.home.sx * 5700, -view.home.sy * 2200),
        );
        cam.span = 65700.;
        let mut groups: [Vec<Id>; 10] = Default::default();
        for u in &view.units {
            if u.component(Part::Manipulator) {
                groups[1].push(u.body.id)
            }
            if u.body.weapon.is_some() {
                groups[3].push(u.body.id)
            } else if u.body.air {
                groups[2].push(u.body.id)
            }
        }
        let id = view.units.first().map(|u| u.body.id);
        Self {
            pending: outbox::Outbox::default(),
            sheet: None,
            special: Mode::Normal,
            cam,
            selection: id.into_iter().collect(),
            focus: id.map(Focus::Unit),
            groups,
            last_group: None,
            mode: None,
            custom: None,
            page: 0,
            inspect: false,
            target: None,
            hover: None,
            dragging: None,
            expand: false,
            filters: None,
            mini: None,
            mini_tick: -1,
            group_scroll: 0.,
            industry_scroll: 0.,
            event_scroll: 0.,
            task_scroll: 0.,
        }
    }
    pub(super) fn dismiss(&mut self) -> bool {
        if self.sheet.take().is_some() || self.filters.take().is_some() {
            return true;
        }
        self.special = Mode::Normal;
        self.custom.take().is_some() || self.mode.take().is_some() || std::mem::take(&mut self.expand)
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
        if v.finished.is_some() || v.eliminated {
            self.sheet = None;
            self.filters = None
        }
        if self.mode.is_none() {
            self.special = Mode::Normal
        }
        self.selection.retain(|&id| v.unit(id).is_some());
        if self.focus.is_some_and(|f| match f {
            Focus::Unit(id) => v.unit(id).is_none(),
            Focus::Contact(id) => v.contact(id).is_none() && !v.radar.iter().any(|r| r.unit == id),
            Focus::Pile(id) => v.site(id).is_none(),
            Focus::Shop(side) => !v.shops.iter().any(|b| b.side == side),
            _ => false,
        }) {
            self.focus = self.selection.first().copied().map(Focus::Unit)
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
}

impl Client {
    pub(super) fn battlefield(&mut self, ui: &mut Ui, pen: &Pen<'_>) {
        let Some(v) = self.view.as_deref() else { return };
        let replay = self.is_replay();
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
        let sample = Sample::new(
            v,
            self.previous.as_deref(),
            self.received.elapsed().as_secs_f32(),
            self.rate as f32,
        );
        let active = self.page == Page::Battle;
        let mut actions = vec![];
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
            opened: state.inspect,
            pixels: ui.ctx().pixels_per_point(),
        });
        let p = &pen.p;
        p.image(
            texture,
            frames.area,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            egui::Color32::WHITE,
        );
        state.overlay(ui, v, pen, &sample, frames, replay);
        if !replay {
            state.personal_overlay(ui, v, pen, frames, &self.ai.state)
        }
        p.rect_filled(frames.top, 0., pen.c.panel);
        p.rect_filled(frames.bottom, 0., pen.c.panel);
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
        if active
            && !replay
            && let Some(mut sheet) = state.sheet.take()
            && sheet.show(ui, pen, v, &mut actions)
        {
            state.sheet = Some(sheet)
        }
        if active && state.filters.is_some() {
            state.filter_dialog(ui, pen, v, &mut actions)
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
                Action::CancelLocal(i, id) => {
                    if let Some(b) = self.battle.as_mut() {
                        b.pending.cancel(i, id)
                    }
                }
                Action::Local(plan) => {
                    let skipped = plan.skipped.len();
                    for order in plan.orders {
                        self.ai.state.override_orders(&order);
                        self.local_input(order);
                    }
                    self.ai.state.escort = plan.escort;
                    self.audio.cue(Cue::Order);
                    if skipped > 0 {
                        self.report(&format!("Вне связи  ·  {}", skipped), true)
                    }
                }
                Action::Open(Page::Assistant) if self.ai.state.offer.is_some() => self.ai.review = true,
                Action::Open(page) => self.push(page),
                Action::Tip(t) => self.report(t, false),
                Action::Request(r) => {
                    self.request(r);
                }
            }
        }
    }
}
