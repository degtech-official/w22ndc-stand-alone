mod assistant;
mod battle;
mod editor;
mod lobby;
mod menu;
mod messages;
mod sessions;
mod settings;
pub mod skin;
mod sounds;
mod updates;
mod widgets;
use crate::adaptive::Adaptive;
use crate::audio::{Audio, Cue};

use crate::{
    bridge::{self, Bridge},
    film::Reel,
    profile::{Profile, Quality},
};
use anyhow::Result;
use egui::{Align2, Context, Key, Rect, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};
use egui_wgpu::RenderState;
use skin::*;
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use w22_protocol::{
    math::{Id, Pos, seed_number},
    orders::{Op, Order},
    state::View,
    wire::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Home,
    Create,
    Connect,
    Lobby,
    Presets,
    Assistant,
    Settings,
    Graphics,
    Network,
    Sound,
    Updates,
    Profile,
    Replays,
    Battle,
    Workshop,
    Pause,
    Results,
}

struct Connect {
    ip: String,
    port: String,
    seed: String,
    seats: usize,
    local: bool,
    busy: bool,
    name: String,
    map: Option<(String, TextureHandle)>,
}
impl Connect {
    fn new(profile: &Profile) -> Self {
        Self {
            ip: String::new(),
            port: profile.port.to_string(),
            seed: "482731".into(),
            seats: 2,
            local: false,
            busy: false,
            name: profile.name.clone(),
            map: None,
        }
    }
}
pub struct Client {
    pub profile: Profile,
    ai: assistant::Assistant,
    audio: Audio,
    adaptive: Adaptive,
    updates: updates::Updates,
    activate: bool,
    prefs: Option<settings::Draft>,
    sessions: sessions::Sessions,
    pub quit: bool,
    scene: Option<crate::scene::Renderer>,
    preparing: Option<crate::scene::Warmup>,
    pub display_millihertz: Option<u32>,
    battle: Option<battle::Battle>,
    editor: Option<editor::Editor>,
    assets: PathBuf,
    graphics: RenderState,
    art: Arc<Art>,
    bridge: Option<Bridge>,
    online: bool,
    core_ready: bool,
    page: Page,
    history: Vec<Page>,
    reel: Option<Reel>,
    connect: Connect,
    library: Vec<ReplayInfo>,
    room: Option<Room>,
    view: Option<Box<View>>,
    previous: Option<Box<View>>,
    received: Instant,
    paused: bool,
    waiting: Vec<usize>,
    rate: u8,
    last: Instant,
    age: Instant,
    toast: Option<(String, Instant, bool)>,
    alert: Option<(String, Option<usize>)>,
    serial: u64,
    testing: String,
}
impl Client {
    pub fn new(ctx: &Context, graphics: RenderState, interactive: bool) -> Result<Self> {
        let mut profile = Profile::load();
        let card = graphics.adapter.get_info();
        if profile.auto_quality {
            profile.quality = settings::detect(&graphics.adapter)
        }
        let testing = if cfg!(debug_assertions) {
            std::env::var("W22_TEST_PAGE").unwrap_or_default()
        } else {
            String::new()
        };
        if !testing.is_empty() {
            eprintln!("Adapter {} {:?}", card.name, card.backend)
        }
        let art = Arc::new(Art::new(ctx)?);
        let assets = bridge::assets()?;
        let start = Bridge::spawn();
        let error = start.as_ref().err().map(|e| e.to_string());
        let bridge = start.ok();
        let now = Instant::now();
        let mut client = Self {
            activate: std::env::args().nth(1).as_deref() == Some("--activate"),
            updates: Default::default(),
            adaptive: Adaptive::new(profile.quality, profile.auto_quality, profile.fps),
            connect: Connect::new(&profile),
            ai: assistant::Assistant::new(&profile),
            profile,
            audio: Audio::new(interactive),
            prefs: None,
            sessions: Default::default(),
            quit: false,
            battle: None,
            editor: None,
            scene: None,
            preparing: None,
            display_millihertz: None,
            graphics,
            assets,
            art,
            bridge,
            online: false,
            core_ready: false,
            page: Page::Home,
            history: vec![],
            reel: None,
            library: vec![],
            room: None,
            view: None,
            previous: None,
            received: now,
            paused: false,
            waiting: vec![],
            rate: 1,
            last: now,
            age: now,
            toast: None,
            alert: None,
            serial: 0,
            testing,
        };
        if let Some(s) = error {
            client.report(&s, true)
        }
        Ok(client)
    }
    fn push(&mut self, page: Page) {
        if page != self.page {
            if self.updates.installing() {
                return;
            }
            if self.page == Page::Updates {
                self.updates.leave()
            }
            if page.preferences() && !self.page.preferences() {
                self.prefs = None
            }
            if page == Page::Pause {
                self.pause_game()
            }
            if self.history.len() > 10 {
                self.history.remove(0);
            }
            self.history.push(self.page);
            self.page = page;
        }
    }
    fn back(&mut self) {
        if self.updates.installing() {
            return;
        }
        if self.page == Page::Updates {
            self.updates.leave()
        }
        if matches!(self.page, Page::Lobby | Page::Results) {
            self.sessions.open_library = self.is_replay();
            self.request(Request::Leave);
            return;
        }
        if self.page == Page::Pause && !self.unpause() {
            return;
        }
        self.page = self.history.pop().unwrap_or(if self.view.is_some() {
            Page::Battle
        } else {
            Page::Home
        });
    }
    fn goto(&mut self, page: Page) {
        self.history.clear();
        self.page = page
    }
    fn incoming(&mut self, m: Response) {
        match m {
            Response::Home { available, .. } => {
                self.core_ready = true;
                self.online = available;
                self.connect.busy = false;
                if self.room.is_some() || self.view.is_some() {
                    self.ai.leave(&self.profile);
                    self.goto(Page::Home)
                }
                self.room = None;
                self.battle = None;
                self.editor = None;
                self.scene = None;
                self.preparing = None;
                self.view = None;
                self.previous = None;
                self.alert = None;
                self.paused = false;
                self.waiting.clear();
                self.rate = 1;
                if std::mem::take(&mut self.sessions.open_library) {
                    self.request(Request::Library);
                    self.push(Page::Replays)
                }
                self.sessions = Default::default();
            }
            Response::Room { room } => {
                let new = self.room.is_none()
                    || self.page == Page::Results
                    || self.page == Page::Replays
                    || room.mode == Mode::Replay
                    || self.view.as_ref().is_some_and(|v| v.finished.is_some());
                let changed = self
                    .room
                    .as_ref()
                    .is_none_or(|old| old.code != room.code || old.seed != room.seed);
                if changed {
                    self.connect.seed = room.seed.clone();
                    self.connect.seats = room.capacity
                }
                if new {
                    self.battle = None;
                    self.view = None;
                    self.previous = None;
                    self.paused = false;
                    self.rate = 1;
                    self.waiting.clear();
                    self.alert = None;
                    self.sessions = Default::default();
                    if self.scene.is_none() && self.preparing.is_none() {
                        self.preparing =
                            crate::scene::Renderer::warm(&self.graphics, &self.assets, self.profile.quality);
                    }
                    self.goto(Page::Lobby);
                }
                self.room = Some(room);
                self.connect.busy = false;
            }
            Response::Frame { view } => {
                self.listen(&view);
                if let Some(battle) = &mut self.battle {
                    for order in battle.release(&view) {
                        self.local_input(order)
                    }
                }
                if view.finished.is_some() {
                    if self.page != Page::Results {
                        self.ai.leave(&self.profile)
                    }
                    self.goto(Page::Results)
                } else if self.view.is_none() || self.page == Page::Lobby || self.page == Page::Results {
                    self.goto(Page::Battle)
                }
                self.received = Instant::now();
                self.previous = self.view.replace(view);
            }
            Response::State {
                paused,
                waiting,
                rate,
            } => {
                self.paused = paused;
                self.rate = rate;
                self.waiting = waiting
            }
            Response::Alert { code, side } => {
                self.connect.busy = false;
                if matches!(
                    code.as_str(),
                    "CONFLICT"
                        | "DRIFT"
                        | "COMBAT_DRIFT"
                        | "STOCK_DRIFT"
                        | "FOG_DRIFT"
                        | "DRIVE_DRIFT"
                        | "INVALID_PACKET"
                        | "SEED_DRIFT"
                        | "HISTORY"
                ) {
                    self.alert = Some((code, side))
                } else {
                    self.report(messages::why(&code), true)
                }
            }
            Response::Receipt { code, number } => {
                self.ai.state.receipt(number, &code);
                let build = self.editor.as_mut().is_some_and(|e| e.delivered(number, &code));
                if code != "OK" {
                    self.audio.cue(Cue::Reject);
                    self.report(messages::why(&code), true)
                } else if build {
                    self.report("Заказ принят в цехе", false)
                }
            }
            Response::Library { items } => self.library = items,
            Response::Saved { key } => self.sessions.saved = Some(key),
        }
    }
    fn request(&mut self, r: Request) -> bool {
        if self.bridge.as_ref().is_some_and(|b| b.request(r)) {
            return true;
        }
        self.connect.busy = false;
        self.report("Нет связи с ядром игры", true);
        false
    }
    fn order(&mut self, mut order: Order) {
        if self.is_replay() {
            return;
        }
        self.ai.state.override_orders(&order);
        if order.op.unit()
            && let (Some(b), Some(v)) = (&mut self.battle, &self.view)
        {
            match b.hold(v, &mut order) {
                0 => {}
                usize::MAX => self.report("Нет связи. Очередь ожидания заполнена", true),
                n => self.report(&format!("Ждём связи  ·  машин {n}"), false),
            }
            if order.units.is_empty() {
                return;
            }
        }
        self.audio.cue(Cue::Order);
        self.local_input(order);
    }
    fn is_replay(&self) -> bool {
        self.room.as_ref().is_some_and(|r| r.mode == Mode::Replay)
    }
    fn save(&mut self) {
        if self.profile.save().is_err() {
            self.report("Не удалось сохранить профиль", true)
        }
    }
    fn report(&mut self, message: &str, bad: bool) {
        self.toast = Some((
            message.to_owned(),
            Instant::now() + Duration::from_secs(if bad { 5 } else { 3 }),
            bad,
        ))
    }
    pub fn presented(&mut self) {
        if self.activate && self.online && self.settled() {
            self.activate = false;
            if w22_delivery::activate().is_ok() {
                self.report("Новая версия установлена", false)
            } else {
                self.report("Не удалось сохранить выбор версии", true)
            }
        }
    }
    pub fn background(&mut self) {
        if self.updates.poll() && self.room.is_none() && self.view.is_none() {
            drop(self.bridge.take());
            match w22_delivery::restart() {
                Ok(()) => self.quit = true,
                Err(_) => {
                    self.bridge = Bridge::spawn().ok();
                    self.report("Не удалось запустить обновление", true)
                }
            }
        }
        while let Some(m) = self.bridge.as_mut().and_then(Bridge::next) {
            self.incoming(m)
        }
        self.poll_ai();
    }
    pub fn pause_sampling(&mut self) {
        self.adaptive.pause_sampling();
    }
    pub fn settled(&self) -> bool {
        let drawn = matches!(
            self.page,
            Page::Presets | Page::Workshop | Page::Battle | Page::Graphics
        );
        let mut delay = 900;
        if cfg!(debug_assertions)
            && let Ok(v) = std::env::var("W22_TEST_STABLE_MS")
        {
            delay = v.parse::<u128>().unwrap_or(900).min(50000)
        }
        self.core_ready
            && self.testing.is_empty()
            && self.age.elapsed().as_millis() > delay
            && (!drawn || self.scene.as_ref().is_none_or(|s| !s.busy()))
            && self.reel.as_ref().is_none_or(|r| r.texture.is_some())
    }
    pub fn frame_time(&mut self, cpu: Duration, interval: Duration) {
        if self.page != Page::Battle {
            self.adaptive.pause_sampling();
            return;
        }
        if let Some(scene) = &mut self.scene {
            let time = scene.take_gpu_time();
            self.adaptive.observe(cpu, time, interval, scene.busy());
            #[cfg(debug_assertions)]
            if std::env::var_os("W22_TEST_TIMING").is_some() {
                let plan = self.adaptive.plan(self.profile.quality);
                eprintln!(
                    "frame {} {} {} {} {:?} {} {}",
                    cpu.as_micros(),
                    interval.as_micros(),
                    time.unwrap_or(-1.),
                    scene.busy(),
                    plan.path,
                    plan.quality.models,
                    plan.quality.scale
                );
            }
        }
    }
    pub fn fps(&self) -> u16 {
        if self.view.is_some() || self.page == Page::Presets {
            crate::adaptive::display_limit(self.profile.fps, self.display_millihertz)
        } else if self.reel.is_some() && !self.profile.reduced {
            48
        } else {
            30
        }
    }
    pub fn show(&mut self, ui: &mut Ui) {
        self.audio.configure(&self.profile, self.view.is_some());
        if ui.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(Key::Space)) {
            self.ai.close();
            self.report("Управление у вас. MCP отключён.", false)
        }
        self.background();
        if self.page != Page::Battle && ui.input(|i| i.pointer.primary_clicked()) {
            self.audio.cue(Cue::Click)
        }
        let art = self.art.clone();
        let mut pen = Pen::new(ui, &art, self.profile.light, self.profile.scale as f32 / 100.);
        pen.s = pen
            .s
            .min(pen.bounds.width() / 1090.)
            .min(pen.bounds.height() / 695.);
        self.check_test();
        self.ai.apply_skin(&mut pen);
        if self.ai.alert {
            self.wall(&pen);
            self.control_warning(ui, &pen);
            return;
        }
        if self.ai.review && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.ai.review = false;
            return;
        }
        if !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(Key::Escape)) {
            match self.page {
                Page::Battle => {
                    if let Some(b) = &mut self.battle
                        && b.dismiss()
                    {
                    } else {
                        self.push(Page::Pause)
                    }
                }
                Page::Workshop | Page::Presets
                    if self.editor.as_mut().is_some_and(editor::Editor::dismiss_detail) => {}
                page if page.preferences()
                    && self.prefs.as_mut().is_some_and(settings::Draft::cancel_key) => {}
                Page::Results => self.back(),
                _ => self.back(),
            }
        }
        let wanted = match self.page {
            Page::Home => Some("hero"),
            Page::Results => Some("result"),
            Page::Connect | Page::Create => Some("orbit"),
            _ => None,
        };
        if self.reel.as_ref().map(|r| r.name) != wanted {
            self.reel = wanted.and_then(|key| Reel::open(&self.assets, key).ok());
        }
        if let Some(r) = &mut self.reel {
            r.poll(ui.ctx(), self.profile.reduced)
        }
        if self.ai.review && self.ai.state.offer.is_some() {
            self.wall(&pen);
            self.review_plan(ui, &pen);
            return;
        }
        if self.page != Page::Battle {
            self.wall(&pen);
            self.header(ui, &pen);
        }
        match self.page {
            Page::Battle => self.battlefield(ui, &pen),
            Page::Home => self.home(ui, &pen),
            Page::Assistant => self.assistant_page(ui, &pen),
            Page::Connect | Page::Create => self.connect_page(ui, &pen),
            Page::Lobby => self.lobby(ui, &pen),
            Page::Profile => self.player_name(ui, &pen),
            Page::Pause => self.pause_page(ui, &pen),
            Page::Results => self.results_page(ui, &pen),
            Page::Replays => self.records(ui, &pen),
            Page::Presets | Page::Workshop => self.workbench(ui, &pen),
            page if page.preferences() => self.settings_page(ui, &pen),
            _ => {}
        }
        if let Some((s, due, bad)) = &self.toast
            && Instant::now() < *due
        {
            let c = if *bad { pen.c.red } else { pen.c.good };
            let galley = pen.p.layout_no_wrap(s.to_string(), bold(15. * pen.s), c);
            let area = Rect::from_center_size(
                pen.bounds.center_top() + vec2(0., 111. * pen.s),
                galley.size() + vec2(42., 22.) * pen.s,
            );
            pen.p.rect(
                area,
                18. * pen.s,
                pen.c.field,
                Stroke::new(1., c),
                StrokeKind::Inside,
            );
            pen.p.galley(area.center() - galley.size() * 0.5, galley, c);
        }
        self.last = Instant::now();
    }
    fn check_test(&mut self) {
        if !cfg!(debug_assertions) || self.testing.is_empty() {
            return;
        }
        #[cfg(debug_assertions)]
        if let Some(name) = self.testing.strip_prefix("bay-") {
            if !self.core_ready {
                return;
            }
            let path = std::env::var_os("W22_TEST_CAPTURE").expect("output path");
            let path = std::path::Path::new(&path).with_file_name(format!("bay-{name}.json"));
            let v: Box<View> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            let mut field = battle::Battle::new(&v);
            self.profile.auto_quality = std::env::var_os("W22_TEST_AUTO").is_some();
            self.profile.quality = Quality::level(
                std::env::var("W22_TEST_QUALITY")
                    .ok()
                    .and_then(|v| v.parse::<u8>().ok())
                    .unwrap_or(2)
                    .min(2),
            );
            field
                .cam
                .set(v.home.at.offset(v.home.sx * 17300, -v.home.sy * 2500), 36900.);
            field.selection.clear();
            field.focus = Some(battle::Focus::Workshop);
            field.inspect = name.ends_with("built") || name.ends_with("half");
            self.battle = Some(field);
            self.view = Some(v);
            self.goto(Page::Battle);
            self.testing.clear();
            self.age = Instant::now();
            return;
        }
        if matches!(self.testing.as_str(), "results" | "pause" | "library") {
            self.request(Request::Local {
                name: "Север".into(),
                seed: "482731".into(),
                count: 3,
            });
            self.testing = format!("launch-{}", self.testing);
            return;
        }
        if self.testing.starts_with("launch-") {
            if self.room.is_some() {
                self.request(Request::Start);
                self.testing = self.testing.replace("launch-", "render-")
            }
            return;
        }
        if self.testing.starts_with("render-") {
            if self.view.is_none() {
                return;
            }
            self.age = Instant::now();
            let case = std::mem::take(&mut self.testing);
            match case.as_str() {
                "render-pause" => self.push(Page::Pause),
                "render-results" => {
                    self.request(Request::Pause { yes: true });
                    let v = self.view.as_mut().unwrap();
                    v.finished = Some(w22_protocol::state::ResultView {
                        winner: Some(v.side),
                        tick: v.tick,
                        stats: vec![v.stats.clone()],
                        incomplete: false,
                    });
                    self.goto(Page::Results)
                }
                _ => {
                    self.sessions.open_library = true;
                    self.request(Request::Leave);
                }
            }
            return;
        }
        if self.testing == "workshop" {
            self.request(Request::Local {
                name: "Север".into(),
                seed: "482731".into(),
                count: 2,
            });
            self.testing = "begin-workshop".into();
            return;
        }
        if self.testing == "begin-workshop" {
            if self.room.is_some() {
                self.request(Request::Start);
                self.testing = "seen-workshop".into()
            }
            return;
        }
        if self.testing == "seen-workshop" {
            if self.view.is_some() {
                self.testing.clear();
                self.age = Instant::now();
                self.push(Page::Workshop);
            }
            return;
        }
        #[cfg(debug_assertions)]
        if matches!(
            self.testing.as_str(),
            "mcp" | "mcp-pilot" | "mcp-panel" | "mcp-advice"
        ) {
            let name = self.testing.clone();
            self.request(Request::Local {
                name: "Север".into(),
                seed: "482731".into(),
                count: 3,
            });
            self.testing = format!("start-{name}");
            return;
        }
        #[cfg(debug_assertions)]
        if self.testing.starts_with("start-mcp") {
            if self.room.is_some() {
                self.request(Request::Start);
                self.testing = self.testing.replace("start-", "view-")
            }
            return;
        }
        #[cfg(debug_assertions)]
        if self.testing.starts_with("view-mcp") {
            if let Some(v) = self.view.as_deref() {
                let mut field = battle::Battle::new(v);
                field.selection = v.units.iter().map(|u| u.body.id).collect();
                self.battle = Some(field);
                self.change_access(
                    if self.testing == "view-mcp-pilot" {
                        w22_companion::session::Role::Pilot
                    } else {
                        w22_companion::session::Role::Advisor
                    },
                    true,
                );
                if self.testing == "view-mcp-panel" {
                    self.push(Page::Assistant)
                }
                if self.testing == "view-mcp-advice" {
                    self.ai.review = true
                }
                self.testing.clear();
                self.age = Instant::now()
            }
            return;
        }
        #[cfg(debug_assertions)]
        if let Some(name) = self.testing.strip_prefix("orders-").map(str::to_owned) {
            self.request(Request::Local {
                name: "Север".into(),
                seed: "482731".into(),
                count: 2,
            });
            self.testing = format!("load-panel-{name}");
            return;
        }
        #[cfg(debug_assertions)]
        if self.testing.starts_with("load-panel-") {
            if self.room.is_some() {
                self.request(Request::Start);
                self.testing = self.testing.replace("load-panel-", "see-panel-")
            }
            return;
        }
        #[cfg(debug_assertions)]
        if let Some(name) = self.testing.strip_prefix("see-panel-") {
            if let Some(v) = self.view.as_deref() {
                let mut field = battle::Battle::new(v);
                field.sample_panel(v, name);
                self.battle = Some(field);
                self.testing.clear();
                self.age = Instant::now()
            }
            return;
        }
        if self.testing.starts_with("field") {
            self.profile.auto_quality = std::env::var_os("W22_TEST_AUTO").is_some();
            self.profile.quality = Quality::level(self.testing[5..].parse::<u8>().unwrap_or(1).min(2));
            self.request(Request::Local {
                name: "Север".into(),
                seed: "482731".into(),
                count: 2,
            });
            self.testing = "begin".into();
            return;
        }
        if self.testing == "begin" {
            if self.room.is_some() {
                self.request(Request::Start);
                self.testing = "seen".into()
            }
            return;
        }
        if self.testing == "seen" {
            if self.view.is_some() {
                self.testing.clear();
                self.age = Instant::now();
            }
            return;
        }
        if self.testing == "lobby" {
            self.request(Request::Local {
                name: "Север".into(),
                seed: "482731".into(),
                count: 4,
            });
            self.testing.clear();
            return;
        }
        if self.testing == "spider" {
            self.testing = "preview5".into();
        }
        if let Some(t) = self.testing.strip_prefix("preview") {
            self.profile.quality = Quality::level(2);
            let i = t
                .parse::<usize>()
                .unwrap_or(0)
                .min(self.profile.projects.len().saturating_sub(1));
            self.profile.projects.swap(0, i);
            self.page = Page::Presets;
            self.testing.clear();
            return;
        }
        let page = match self.testing.as_str() {
            "assistant" => Page::Assistant,
            "records" => Page::Replays,
            "settings" => Page::Settings,
            "graphics" => Page::Graphics,
            "updates" => Page::Updates,
            "network" => Page::Network,
            "sound" => Page::Sound,
            "presets" => Page::Presets,
            "connect" => Page::Connect,
            "create" => Page::Create,
            _ => Page::Home,
        };
        self.page = page;
        self.testing.clear();
    }
}
