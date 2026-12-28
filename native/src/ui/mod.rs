mod assistant;
mod battle;
mod editor;
mod fabrication;
#[cfg(all(test, debug_assertions))]
mod journey;
mod lobby;
mod match_link;
mod menu;
mod messages;
mod saves;
mod sessions;
mod settings;
pub mod skin;
mod sounds;
mod stock;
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
    Saves,
    Battle,
    Workshop,
    Pause,
    MatchNetwork,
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
    guest: String,
    invitation: String,
    issue: Option<&'static str>,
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
            guest: lobby::suggested_name(&profile.name),
            invitation: String::new(),
            issue: None,
            map: None,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Notice {
    Info,
    Ready,
    Alarm,
    Error,
}

#[derive(Debug)]
struct Toast {
    text: String,
    until: Instant,
    notice: Notice,
    cancelled_vote: bool,
}

impl Toast {
    fn new(text: String, notice: Notice) -> Self {
        let seconds = if notice == Notice::Error { 5 } else { 3 };
        Self {
            text,
            notice,
            cancelled_vote: false,
            until: Instant::now() + Duration::from_secs(seconds),
        }
    }
    fn alert(code: &str) -> Self {
        Self {
            cancelled_vote: matches!(code, "SAVE_DECLINED" | "SAVE_EXPIRED"),
            ..Self::new(messages::why(code).into(), Notice::Error)
        }
    }
    fn show(&self, p: &Pen, header: Option<Rect>) {
        let (c, s) = (p.c, p.s);
        let (icon, tint) = match self.notice {
            Notice::Info => ("info", c.soft),
            Notice::Ready => ("ok", c.good),
            Notice::Alarm => ("warn", c.amber),
            Notice::Error => ("warn", c.red),
        };
        let width = header
            .map_or(p.bounds.width() * 0.34, |r| r.width())
            .min(620. * s);
        let line =
            p.p.layout(self.text.clone(), bold(14.5 * s), c.text, width - 54. * s);
        let size = line.size() + vec2(54., 17.) * s;
        let mut center = p.bounds.center_top() + vec2(0., 106. * s);
        if let Some(slot) = header {
            // Use the gap between the logo and the profile. A status message
            // must not hide the tabs or the next action after navigation.
            let slack = ((slot.width() - size.x) * 0.5).max(0.);
            center.x = slot.center().x + (center.x - slot.center().x).clamp(-slack, slack);
            center.y = slot.center().y.max(slot.top() + size.y * 0.5);
        }
        let area = Rect::from_center_size(center, size);
        p.p.rect(
            area,
            5. * s,
            c.field,
            Stroke::new(1., c.border),
            StrokeKind::Inside,
        );
        p.icon(icon, area.left_center() + vec2(19., 0.) * s, 18. * s, tint);
        p.p.galley(
            area.left_center() + vec2(37. * s, -line.size().y * 0.5),
            line,
            c.text,
        );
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
    core_diagnostic: Option<String>,
    page: Page,
    history: Vec<Page>,
    reel: Option<Reel>,
    night_unavailable: bool,
    cinema: bool,
    film_hint: Option<Instant>,
    connect: Connect,
    library: Vec<ReplayInfo>,
    saves: saves::Saves,
    room: Option<Room>,
    view: Option<Box<View>>,
    previous: Option<Box<View>>,
    timeline: crate::scene::frame::Timeline,
    paused: bool,
    waiting: Vec<usize>,
    rate: u8,
    last: Instant,
    age: Instant,
    toast: Option<Toast>,
    link: match_link::Link,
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
            core_diagnostic: None,
            page: Page::Home,
            history: vec![],
            reel: None,
            night_unavailable: false,
            cinema: false,
            film_hint: None,
            library: vec![],
            saves: Default::default(),
            room: None,
            view: None,
            previous: None,
            timeline: Default::default(),
            paused: false,
            waiting: vec![],
            rate: 1,
            last: now,
            age: now,
            toast: None,
            link: Default::default(),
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
            if matches!(page, Page::Connect | Page::Create) {
                self.connect.issue = None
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
        if self.page == Page::Results && std::mem::take(&mut self.sessions.show_report) {
            return;
        }
        if self.connect.busy && matches!(self.page, Page::Connect | Page::Create | Page::Saves) {
            self.request(Request::Leave);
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
    #[cfg(all(test, debug_assertions))]
    fn incoming(&mut self, m: Response) {
        self.incoming_at(m, Instant::now());
    }

    fn incoming_at(&mut self, m: Response, arrived: Instant) {
        match m {
            Response::Home {
                available, reason, ..
            } => {
                self.core_diagnostic = reason;
                self.core_ready = true;
                self.online = available;
                self.connect.busy = false;
                if self.room.is_some() || self.view.is_some() {
                    self.ai.leave(&self.profile);
                    self.goto(Page::Home)
                }
                self.room = None;
                self.saves.clear();
                self.battle = None;
                self.editor = None;
                self.scene = None;
                self.preparing = None;
                self.view = None;
                self.previous = None;
                self.timeline = Default::default();
                self.link = Default::default();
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
                    self.saves.clear();
                    self.toast = None;
                    self.battle = None;
                    self.view = None;
                    self.previous = None;
                    self.timeline = Default::default();
                    self.paused = false;
                    self.rate = 1;
                    self.waiting.clear();
                    self.link = Default::default();
                    self.sessions = Default::default();
                    if self.scene.is_none() && self.preparing.is_none() {
                        self.preparing =
                            crate::scene::Renderer::warm(&self.graphics, &self.assets, self.profile.quality);
                    }
                    self.goto(Page::Lobby);
                }
                self.connect.invitation.clear();
                self.room = Some(room);
                self.connect.busy = false;
            }
            Response::Collection { settings } => {
                if let Some(battle) = &mut self.battle {
                    battle.sync_harvest(&settings);
                } else {
                    self.saves.collection = settings;
                }
            }
            Response::Frame { view } => {
                let battle = self.battle.get_or_insert_with(|| battle::Battle::new(&view));
                if !self.saves.collection.is_empty() {
                    battle.harvest.restore(&self.saves.collection);
                    self.saves.collection.clear();
                }
                self.listen(&view);
                if let Some(battle) = &mut self.battle {
                    for order in battle.release(&view, self.view.as_deref()) {
                        self.local_input(order)
                    }
                }
                if !self.read_only()
                    && !self.is_replay()
                    && !self.paused
                    && self.waiting.is_empty()
                    && let Some(battle) = &mut self.battle
                {
                    // Collection is shared even with a pilot attached. A local
                    // escort already owns its route between formation legs.
                    let escort = self.ai.state.escort.as_ref();
                    for trip in battle.gather(&view, |id| !escort.is_some_and(|e| e.ids.contains(&id))) {
                        self.submit_local(trip);
                    }
                }
                if view.finished.is_some() {
                    self.waiting.clear();
                    self.link.waiting(false, Instant::now());
                    if self.page != Page::Results {
                        if self.toast.as_ref().is_some_and(|t| t.notice != Notice::Error) {
                            self.toast = None;
                        }
                        self.ai.leave(&self.profile)
                    }
                    self.goto(Page::Results)
                } else if self.view.is_none() || self.page == Page::Lobby || self.page == Page::Results {
                    self.goto(Page::Battle)
                }
                self.timeline.observe(
                    self.previous.as_deref(),
                    self.view.as_deref(),
                    &view,
                    arrived,
                    self.rate,
                    self.fps(),
                );
                self.advance_assembly(&view);
                self.previous = self.view.replace(view);
            }
            Response::State {
                paused,
                waiting,
                rate,
            } => {
                if paused != self.paused || rate != self.rate || self.waiting.is_empty() != waiting.is_empty()
                {
                    self.timeline = Default::default();
                }
                self.paused = paused;
                self.rate = rate;
                self.waiting = waiting;
                if self.link.waiting(!self.waiting.is_empty(), Instant::now()) {
                    self.report("Матч продолжается", false);
                }
            }
            Response::Alert { code, side } => {
                if code.starts_with("SAVE_") {
                    self.saves.writing = false;
                }
                if code == "REMATCH_CLOSED" {
                    self.sessions.rematch_closed = true;
                }
                self.connect.busy = false;
                if self.page == Page::Connect && self.room.is_none() {
                    self.connect.issue = match code.as_str() {
                        "INVITATION" => Some("Код не подходит. Скопируйте новое приглашение у командующего."),
                        "FULL" => Some("Нет свободной стороны. Для совместной игры нужен код участника."),
                        "NAME" => Some("Такое имя уже занято. Измените имя в матче и подключитесь снова."),
                        "RULES" | "WIRE" | "START_HASH" => Some(
                            "Версии не совпадают. Сверьте номер ядра с друзьями и откройте «Обновления».",
                        ),
                        _ => self.connect.issue,
                    };
                }
                let online = self
                    .room
                    .as_ref()
                    .is_some_and(|r| matches!(r.mode, Mode::Host | Mode::Join));
                let observed = self.view.as_ref().map_or(0, |v| v.tick);
                if !online || !self.link.receive(&code, side, observed) {
                    self.toast = Some(Toast::alert(&code));
                }
            }
            Response::Receipt { code, number } => {
                self.ai.state.receipt(number, &code);
                if self.assembly_receipt(number, &code) {
                    return;
                }
                let build = self.editor.as_mut().is_some_and(|e| e.delivered(number, &code));
                if code != "OK" {
                    self.audio.cue(Cue::Reject);
                    let note = if build {
                        editor::refusal(&code)
                    } else {
                        messages::why(&code)
                    };
                    self.report(note, true)
                } else if build {
                    self.toast = Some(Toast::new("Заказ принят в цехе".into(), Notice::Ready))
                }
            }
            Response::Library { items } => self.library = items,
            Response::Saved { key } => self.sessions.saved = Some(key),
            Response::Saves { items, skipped } => self.saves.replace(items, skipped),
            Response::SavePrompt { pending } => {
                if let Some(next) = &pending
                    && self.saves.pending.as_ref().is_none_or(|old| old.id != next.id)
                {
                    if self.toast.as_ref().is_some_and(|t| t.cancelled_vote) {
                        self.toast = None;
                    }
                    self.audio.cue(Cue::Ready);
                }
                self.saves.writing = false;
                self.saves.pending = pending;
            }
            Response::Stored { info } => {
                self.saves.writing = false;
                if !info.automatic {
                    self.audio.cue(Cue::Secure);
                    self.report(
                        &format!("Матч сохранён  ·  {}", messages::clock(info.tick)),
                        false,
                    );
                }
                self.saves.last = Some(info);
            }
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
    fn read_only(&self) -> bool {
        self.room.as_ref().is_some_and(Room::observer)
    }
    fn order(&mut self, order: Order) {
        if self.read_only() {
            return;
        }
        self.ai.state.override_orders(&order);
        if order.op.unit()
            && let (Some(b), Some(v)) = (&mut self.battle, &self.view)
        {
            match b.schedule(v, order) {
                Err(message) => self.report(message, true),
                Ok((commands, lost)) => {
                    if lost != 0 {
                        self.report(&format!("Ждём связи  ·  машин {lost}"), false);
                    }
                    self.audio.cue(Cue::Order);
                    for command in commands {
                        self.local_input(command);
                    }
                }
            }
        } else {
            self.audio.cue(Cue::Order);
            self.local_input(order);
        }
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
        self.toast = Some(Toast::new(
            message.to_owned(),
            if bad { Notice::Error } else { Notice::Info },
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
    fn studio_day(&self) -> bool {
        self.profile.studio_day || self.night_unavailable
    }
    pub fn attack_cursor(&self) -> bool {
        matches!(
            self.battle.as_ref().and_then(|b| b.mode),
            Some(Op::Attack | Op::AttackMove | Op::Salvo | Op::Pulse)
        )
    }
    pub fn playing_field(&self) -> bool {
        self.page == Page::Battle
            && !self.quit
            && !self.paused
            && !self.ai.alert
            && !self.ai.review
            && !self.saves.name_open
            && self.room.as_ref().is_some_and(|room| room.mode != Mode::Replay)
            && self.view.as_ref().is_some_and(|view| view.finished.is_none())
    }
    pub fn minimized(&mut self) {
        self.pause_sampling();
        if let Some(reel) = self.reel.as_mut() {
            reel.suspend();
        }
        self.audio.suspend();
        self.background();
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
        while let Some((time, m)) = self.bridge.as_mut().and_then(Bridge::next) {
            self.incoming_at(m, time)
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
            && self.reel.as_ref().is_none_or(|r| r.ready() || r.error.is_some())
    }
    pub fn frame_time(&mut self, cpu: Duration, interval: Duration) {
        if self.page != Page::Battle {
            #[cfg(debug_assertions)]
            if self.reel.is_some() && std::env::var_os("W22_TEST_TIMING").is_some() {
                eprintln!("menu {} {}", cpu.as_micros(), interval.as_micros());
            }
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
        } else if self.reel.is_some() && (self.cinema || !self.profile.reduced) {
            let desired = if self.reel.as_ref().is_some_and(|r| r.name == crate::film::NIGHT) {
                crate::film::NIGHT_FPS as u16
            } else {
                48
            };
            crate::adaptive::display_limit(desired, self.display_millihertz)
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
        let theme = if pen.c.light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        };
        if theme != ui.ctx().theme() {
            ui.ctx().set_theme(theme);
        }
        if self.page != Page::Home || self.ai.alert || self.ai.review {
            self.cinema = false;
        }
        if self.ai.alert {
            self.audio.film(None);
            self.wall(&pen);
            self.control_warning(ui, &pen);
            return;
        }
        if self.ai.review && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.ai.review = false;
            return;
        }
        if !ui.ctx().text_edit_focused()
            && matches!(self.page, Page::Pause | Page::Battle | Page::Workshop)
            && !self.saves.name_open
            && ui.input(|i| {
                i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            key: Key::F5,
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    )
                })
            })
            && self.quick_key_free()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F5))
        {
            self.save_now(String::new());
        }
        if !self.cinema && !ui.ctx().text_edit_focused() && ui.input(|i| i.key_pressed(Key::Escape)) {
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
            #[cfg(debug_assertions)]
            Page::Home if self.testing.starts_with("bay-") => None,
            Page::Home if self.studio_day() => Some("hero"),
            Page::Home => Some(crate::film::NIGHT),
            Page::Results if !self.sessions.show_report => Some("result"),
            Page::Connect | Page::Create => Some("orbit"),
            _ => None,
        };
        if self.reel.as_ref().map(|r| r.name) != wanted {
            self.reel = wanted.and_then(|key| Reel::open(&self.assets, key).ok());
        }
        let still = self.profile.reduced && !self.cinema;
        let refresh = self.fps();
        if let Some(r) = &mut self.reel {
            let target = pen.bounds.width().min(pen.bounds.height() * 2.3) * ui.ctx().pixels_per_point();
            r.poll(ui.ctx(), still, target <= 960., refresh);
            if r.name == crate::film::NIGHT && r.error.is_some() {
                self.night_unavailable = true;
                self.cinema = false;
                self.report("Ночной ролик недоступен. Проверьте файлы игры.", true);
            }
        }
        let clock = self
            .reel
            .as_ref()
            .filter(|r| r.name == crate::film::NIGHT && !still && !self.ai.review && r.error.is_none())
            .and_then(Reel::epoch)
            .map(|t| (t, self.cinema));
        self.audio.film(clock);
        if self.cinema {
            self.cinema(ui, &pen);
            return;
        }
        self.film_hint = None;
        if self.ai.review && self.ai.state.offer.is_some() {
            self.wall(&pen);
            self.review_plan(ui, &pen);
            return;
        }
        let header = if self.page != Page::Battle {
            self.wall(&pen);
            self.backdrop(&pen);
            Some(self.header(ui, &pen))
        } else {
            None
        };
        match self.page {
            Page::Battle => self.battlefield(ui, &pen),
            Page::Home => self.home(ui, &pen),
            Page::Assistant => self.assistant_page(ui, &pen),
            Page::Connect | Page::Create => self.connect_page(ui, &pen),
            Page::Lobby => self.lobby(ui, &pen),
            Page::Profile => self.player_name(ui, &pen),
            Page::MatchNetwork => self.link_page(ui, &pen),
            Page::Pause => self.pause_page(ui, &pen),
            Page::Results => self.results_page(ui, &pen),
            Page::Replays => self.records(ui, &pen),
            Page::Saves => self.load_page(ui, &pen),
            Page::Presets | Page::Workshop => self.workbench(ui, &pen),
            page if page.preferences() => self.settings_page(ui, &pen),
            _ => {}
        }
        let (large, open) = if self.page == Page::Battle
            && let Some(room) = &self.room
        {
            self.link.banner(
                ui,
                &pen,
                room,
                &self.waiting,
                self.view.as_ref().and_then(|v| v.crew.as_ref()),
            )
        } else {
            (false, false)
        };
        if open {
            self.push(Page::MatchNetwork);
        }
        if !large
            && let Some(toast) = &self.toast
            && Instant::now() < toast.until
        {
            toast.show(&pen, header);
        }
        self.save_prompt(ui, &pen);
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
            let frames = std::fs::read(path).unwrap();
            let trace = name.starts_with("collect-");
            let v: Box<View> = if trace {
                let mut views: Vec<Box<View>> = serde_json::from_slice(&frames).unwrap();
                let last = views.pop().unwrap();
                let temp = self.scene.get_or_insert_with(|| {
                    crate::scene::Renderer::acquire(
                        &mut self.preparing,
                        &self.graphics,
                        &self.assets,
                        Quality::level(2),
                    )
                });
                for prior in views {
                    temp.prime_view(&prior);
                }
                last
            } else {
                serde_json::from_slice(&frames).unwrap()
            };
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
            field.inspect = name.ends_with("built") || name.ends_with("half") || name.ends_with("working");
            if trace {
                let unit = &v.units[0];
                let p = unit.body.at;
                let tip = unit
                    .program
                    .as_ref()
                    .and_then(|b| v.piles.iter().find(|t| t.id == b.target))
                    .map_or(p, |pile| pile.at);
                let (aim, span) = if let Some(hitch) = unit.train().last() {
                    (hitch.at, (p.dist(hitch.at) as f32 * 0.9 + 8000.).max(12000.))
                } else if p.dist(tip) > 8500 || unit.cargo.len() > 1 {
                    (p, 8500.)
                } else {
                    (tip, 10500.)
                };
                let center = p.offset((aim.x - p.x) / 2, (aim.y - p.y) / 2);
                field.cam.set(center, span);
                field.focus = None;
                field.selection = vec![unit.body.id];
            }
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
        match self.testing.as_str() {
            "cinema" => self.cinema = true,
            "still" => self.profile.reduced = true,
            "studio" => self.profile.studio_day = true,
            _ => {}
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
