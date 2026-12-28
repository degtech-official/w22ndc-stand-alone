mod auto_build;
mod diagnostics;
mod library;
mod picking;
mod production;
use w22_companion::purpose;
mod recycling;
use super::*;
use crate::scene::Renderer;
use egui::{Color32, CursorIcon, Sense};
use std::collections::{BTreeMap, BTreeSet};
use w22_orders::selection::{Choice, Locks, choose};
use w22_protocol::{
    catalog::{Blueprint, EXTEND, Hull, Item, PARTS, Part, RECYCLER, UPGRADE, defaults, salvage},
    fitting::{measure, measures},
    math::HZ,
    orders::clean,
};

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Rig,
    Storage,
    Parts,
    Factory,
}
#[derive(PartialEq, Eq, Clone, Copy)]
enum Detail {
    Rows,
    Review,
    Add,
    Replace(usize),
    Manual(usize),
}
#[derive(PartialEq, Eq)]
struct CacheKey {
    project: Blueprint,
    stock: Vec<Item>,
    supply: Option<diagnostics::Supply>,
    tier: i64,
    locks: Locks,
}
#[derive(Clone)]
struct Evaluation {
    choice: Choice,
    actual: Vec<Item>,
    problems: std::sync::Arc<[diagnostics::Problem]>,
    shopping: Option<std::sync::Arc<[Part]>>,
    notes: std::sync::Arc<[String]>,
}
impl Evaluation {
    fn new(project: &Blueprint, stock: Option<&View>, locks: &Locks) -> Self {
        let nominal: Vec<_> = project
            .parts
            .iter()
            .enumerate()
            .map(|(i, &kind)| Item::new(kind, i as i64 + 1))
            .collect();
        let (choice, actual) = if let Some(v) = stock {
            let choice = choose(project, &v.warehouse, v.tier, locks);
            let actual = nominal
                .iter()
                .enumerate()
                .map(|(i, n)| choice.slots[i].unwrap_or(*n))
                .collect();
            (choice, actual)
        } else {
            let choice = Choice {
                slots: nominal.iter().copied().map(Some).collect(),
                missing: vec![],
                status: measure(&nominal),
            };
            (choice, nominal)
        };
        let mut eval = Self {
            choice,
            actual,
            problems: Default::default(),
            shopping: None,
            notes: Default::default(),
        };
        if eval.choice.status.is_err() || !clean(&project.name, 40) {
            diagnostics::explain(project, &mut eval, stock, locks);
        }
        eval
    }
}

/// For presets opened directly from a collector, use the same repair list
/// as the workshop. Exclude only the rows explicitly marked as surplus.
pub(super) fn shopping_list(project: &Blueprint) -> Option<std::sync::Arc<[Part]>> {
    w22_protocol::fitting::inspect(&project.parts).err()?;
    Evaluation::new(project, None, &Locks::new()).shopping
}

pub(super) struct Editor {
    draft: Blueprint,
    locks: Locks,
    cache: Option<(CacheKey, Evaluation)>,
    tab: Tab,
    detail: Detail,
    editing: bool,
    search: String,
    term: String,
    stock_term: String,
    scroll: f32,
    vertical: f32,
    stock_y: f32,
    export_y: f32,
    yaw: f32,
    spin: bool,
    selected: Option<Id>,
    pick: Part,
    detail_y: f32,
    confirm: Option<String>,
    scrap: Option<Id>,
    recycling: Option<recycling::Panel>,
    last_view: Option<String>,
    built: Option<u64>,
    scroll_parts: f32,
}
impl Editor {
    pub(super) fn new(profile: &Profile) -> Self {
        Self {
            draft: profile
                .projects
                .first()
                .cloned()
                .unwrap_or_else(|| defaults().remove(0)),
            locks: Locks::new(),
            cache: None,
            tab: Tab::Rig,
            detail: Detail::Rows,
            editing: false,
            search: String::new(),
            term: String::new(),
            stock_term: String::new(),
            scroll: 0.,
            vertical: 0.,
            stock_y: 0.,
            export_y: 0.,
            yaw: -0.74,
            spin: true,
            selected: None,
            pick: Part::Cell,
            detail_y: 0.,
            confirm: None,
            scrap: None,
            recycling: None,
            last_view: None,
            built: None,
            scroll_parts: 0.,
        }
    }
    pub(super) fn project(&self) -> &Blueprint {
        &self.draft
    }
    pub(super) fn show_project(&mut self) {
        self.recycling = None;
        self.tab = Tab::Rig;
    }
    // Do not discard a personal draft or manual serial assignments just
    // because a training objective opens the workshop.
    pub(super) fn suggest(&mut self, profile: &Profile, role: w22_orders::guidance::Project) -> bool {
        use w22_orders::guidance::Project;
        self.show_project();
        if self.editing || !self.locks.is_empty() || !profile.projects.contains(&self.draft) {
            return false;
        }
        let id = match role {
            Project::Guard => "LIGHT",
            Project::Scout => "SCOUT",
            Project::Collector => "COLLECTOR",
            Project::Tank => "MEDIUM",
        };
        let Some(project) = profile.projects.iter().find(|p| p.id == id) else {
            return false;
        };
        self.select(project);
        self.search.clear();
        self.scroll = 0.;
        true
    }
    fn select(&mut self, project: &Blueprint) {
        self.draft = project.clone();
        self.locks.clear();
        self.cache = None;
        self.detail = Detail::Rows;
        self.tab = Tab::Rig;
        self.editing = false;
        self.vertical = 0.;
        self.term.clear();
        self.confirm = None;
        self.scrap = None;
    }
    fn reset_work(&mut self, seed: Option<&str>) {
        if self.last_view.as_deref() != seed {
            self.locks.clear();
            self.cache = None;
            self.last_view = seed.map(str::to_owned);
            self.recycling = None;
            self.selected = None;
            self.built = None;
        }
    }
    fn evaluate(&mut self, stock: Option<&View>) -> Evaluation {
        let supply = stock.map(diagnostics::Supply::from);
        if let Some((key, value)) = &self.cache
            && key.supply == supply
            && key.project == self.draft
            && key.locks == self.locks
            && key.tier == stock.map_or(-1, |v| v.tier)
            && key.stock.as_slice() == stock.map_or(&[][..], |v| v.warehouse.as_slice())
        {
            return value.clone();
        }
        let key = CacheKey {
            supply,
            project: self.draft.clone(),
            stock: stock.map(|v| v.warehouse.clone()).unwrap_or_default(),
            tier: stock.map_or(-1, |v| v.tier),
            locks: self.locks.clone(),
        };
        let value = Evaluation::new(&self.draft, stock, &self.locks);
        self.cache = Some((key, value.clone()));
        value
    }
    fn next_id(profile: &Profile) -> String {
        (1..)
            .map(|id| format!("P-{id:04}"))
            .find(|k| profile.projects.iter().all(|p| p.id != *k))
            .unwrap()
    }
    fn save(&mut self, profile: &mut Profile, copy: bool) -> Result<(), &'static str> {
        let mut next = profile.clone();
        let mut draft = self.draft.clone();
        draft.name = draft.name.trim().to_owned();
        if !clean(&draft.name, 40) {
            return Err("Укажите название до 40 символов");
        }
        if draft.parts.len() > 58 {
            return Err("В проекте слишком много деталей");
        }
        if copy || draft.id.is_empty() {
            if next.projects.len() >= 128 {
                return Err("В библиотеке уже 128 проектов");
            }
            draft.id = Self::next_id(profile);
            if copy && next.projects.iter().any(|b| b.name == draft.name) {
                let mut name = draft.name.clone();
                while name.encode_utf16().count() > 31 {
                    name.pop();
                }
                draft.name = format!("{name} · копия");
            }
            next.projects.push(draft.clone());
        } else if let Some(item) = next.projects.iter_mut().find(|p| p.id == draft.id) {
            *item = draft.clone()
        } else {
            return Err("Проект уже удалён");
        }
        if next.save().is_err() {
            return Err("Не удалось записать библиотеку");
        }
        *profile = next;
        self.draft = draft;
        self.editing = false;
        self.search.clear();
        Ok(())
    }
    fn detach(&mut self, i: usize) {
        if i >= self.draft.parts.len() {
            return;
        }
        self.draft.parts.remove(i);
        self.locks = std::mem::take(&mut self.locks)
            .into_iter()
            .filter(|(k, _)| *k != i)
            .map(|(k, id)| (if k > i { k - 1 } else { k }, id))
            .collect();
        self.editing = true;
    }
    fn insert(&mut self, part: Part, slot: Option<usize>) {
        let present = self.draft.parts.iter().position(|k| k.hull().is_some());
        if let Some(i) = if part.hull().is_some() {
            present.or(slot)
        } else {
            slot
        } {
            self.draft.parts[i] = part;
            self.locks.remove(&i);
        } else if self.draft.parts.len() < 58 {
            if part.hull().is_some() {
                self.draft.parts.insert(0, part);
                self.locks = std::mem::take(&mut self.locks)
                    .into_iter()
                    .map(|(i, id)| (i + 1, id))
                    .collect();
            } else {
                self.draft.parts.push(part);
                self.vertical = f32::MAX;
            }
        }
        self.detail = Detail::Rows;
        self.editing = true;
    }
    // Reorder only occupied weapon rows. Move the assigned serial with
    // its part, even when two barrels share a calibre but not a magazine.
    fn promote(&mut self, index: usize) {
        let mut pairs = w22_protocol::fitting::pairs(&self.draft.parts);
        if index == 0 || index >= pairs.len() || pairs.iter().any(|(_, m)| m.is_none()) {
            return;
        }
        let primary = pairs.remove(index);
        pairs.insert(0, primary);
        let source: Vec<_> = pairs.iter().flat_map(|&(gun, mag)| [gun, mag.unwrap()]).collect();
        let mut target = source.clone();
        target.sort_unstable();
        let parts = self.draft.parts.clone();
        let locks = self.locks.clone();
        for (old, new) in source.into_iter().zip(target) {
            self.draft.parts[new] = parts[old];
            self.locks.remove(&new);
            if let Some(serial) = locks.get(&old) {
                self.locks.insert(new, *serial);
            }
        }
        self.editing = true;
    }
    fn pick_lock(&mut self, i: usize, item: Id) {
        self.locks.retain(|_, v| *v != item);
        self.locks.insert(i, item);
        self.detail = Detail::Rows;
        self.editing = true;
    }
}

// A second commander may reserve a serial between the preview and
// acceptance. Explain that race without changing the open tab or draft.
pub(super) fn refusal(code: &str) -> &'static str {
    match code {
        "RESERVED" | "MISSING" => {
            "Склад изменился. Откройте «Что исправить» или соберите заново с доступными деталями"
        }
        "QUEUE" => "Очередь цеха заполнена. Дождитесь свободного места или отмените один из заказов",
        "LIMIT" => "Достигнут лимит машин стороны с учётом уже заказанных",
        "PRESS_LIMIT" => "Ударный пресс уже собран или заказан. Снимите его и детали механизма",
        _ => messages::why(code),
    }
}

fn kilogram(g: i64) -> String {
    if g >= 1000000 {
        format!("{:.2} т", g as f64 / 1e6)
    } else {
        format!("{:.1} кг", g as f64 / 1000.)
    }
    .replace('.', ",")
}
pub(super) fn cost(g: i64) -> String {
    format!("{:.2}", g as f64 * 0.01).replace('.', ",")
}
fn size(g: i64) -> String {
    format!("{:.4}", g as f64 / 10000.).replace('.', ",")
}
fn time(n: i64) -> String {
    format!("{} с", (n + HZ - 1) / HZ)
}
fn label_item(item: Item) -> String {
    format!("№ {}", item.id)
}
fn row(r: Rect, top: f32, height: f32) -> Rect {
    box_at(r.left(), r.top() + top, r.width(), height)
}
fn column(r: Rect, x: f32, w: f32) -> Rect {
    box_at(r.left() + x, r.top(), w, r.height())
}
fn level(tier: i64) -> &'static str {
    ["S", "M", "L"][tier.clamp(0, 2) as usize]
}
fn tone(p: &Pen<'_>, score: i64) -> Color32 {
    if score < 75 {
        p.c.red
    } else if score < 86 {
        p.c.amber
    } else {
        p.c.good
    }
}

impl Editor {
    pub(super) fn dismiss_detail(&mut self) -> bool {
        if self.confirm.take().is_some() || self.scrap.take().is_some() || self.recycling.take().is_some() {
            true
        } else if self.detail != Detail::Rows {
            self.detail = Detail::Rows;
            true
        } else {
            false
        }
    }
    pub(super) fn delivered(&mut self, number: u64, code: &str) -> bool {
        if self.built != Some(number) {
            return false;
        }
        self.built = None;
        if code == "OK" {
            self.locks.clear();
            // A receipt must not change the tab the player is using.
            self.cache = None;
            return true;
        }
        true
    }
    fn header(&mut self, ui: &mut Ui, p: &Pen<'_>, header: Rect, stock: Option<&View>) -> bool {
        let s = p.s;
        let c = p.c;
        let name = if stock.is_some() {
            if self.editing && self.tab == Tab::Rig {
                "Изменить комплект"
            } else {
                "Цех и склад"
            }
        } else {
            "Пресеты"
        };
        let modifying = self.editing && stock.is_some() && self.tab == Tab::Rig;
        let x = if modifying { 335. } else { 187. };
        let heading = Rect::from_min_size(header.min, vec2((x - 10.) * s, header.height()));
        p.headline(heading, name, 25. * s);
        let tag = stock.map_or("Вне матча".to_owned(), |v| {
            if self.editing && self.tab == Tab::Rig {
                "Одна машина".into()
            } else {
                format!("Класс {}", level(v.tier))
            }
        });
        if !modifying || header.width() >= 1050. * s {
            p.label(
                box_at(
                    header.left() + x * s,
                    header.center().y - 12. * s,
                    109. * s,
                    24. * s,
                ),
                &tag,
                if self.editing && stock.is_some() {
                    c.amber
                } else {
                    c.accent
                },
            );
        }
        if stock.is_some() {
            let tabs = [
                (Tab::Rig, "grid", "Сборка"),
                (Tab::Storage, "box", "Склад"),
                (Tab::Parts, "wrench", "Детали"),
                (Tab::Factory, "factory", "Линии"),
            ];
            for (i, (tab, icon, name)) in tabs.into_iter().enumerate() {
                let r = box_at(
                    header.right() + (-595. + 134. * i as f32) * s,
                    header.center().y - 17. * s,
                    126. * s,
                    34. * s,
                );
                if p.button(
                    ui,
                    ("worktab", i),
                    r,
                    icon,
                    name,
                    if self.tab == tab {
                        Kind::Active
                    } else {
                        Kind::Quiet
                    },
                ) {
                    self.tab = tab;
                    self.recycling = None;
                    self.confirm = None;
                    self.scrap = None;
                }
            }
        } else if let Some(b) = defaults().into_iter().find(|b| b.id == self.draft.id) {
            let r = box_at(
                header.right() - 264. * s,
                header.center().y - 17. * s,
                207. * s,
                34. * s,
            );
            if p.button(ui, "factory-reset", r, "undo", "Вернуть исходный", Kind::Normal) {
                self.select(&b);
                self.editing = true;
            }
        } else if !self.draft.id.is_empty() {
            let r = box_at(
                header.right() - 240. * s,
                header.center().y - 17. * s,
                182. * s,
                34. * s,
            );
            if p.button(ui, "drop-project", r, "bin", "Удалить пресет", Kind::Danger) {
                self.confirm = Some(self.draft.id.clone())
            }
        }
        p.button(
            ui,
            "editor-close",
            centred(header.right() - 16. * s, header.center().y, 32. * s),
            "x",
            "",
            Kind::Normal,
        )
    }
}

impl Client {
    pub(super) fn workbench(&mut self, ui: &mut Ui, p: &Pen<'_>) {
        let s = p.s;
        let c = p.c;
        let r = p.page(1298., 715.);
        let header = row(r.shrink2(vec2(25. * s, 0.)), 8. * s, 60. * s);
        let footer = row(r.shrink2(vec2(25. * s, 0.)), r.height() - 68. * s, 68. * s);
        let body = Rect::from_min_max(
            pos2(header.left(), r.top() + 88. * s),
            pos2(footer.right(), footer.top() - 16. * s),
        );
        let mut editor = self.editor.take().unwrap_or_else(|| Editor::new(&self.profile));
        let stock = if self.page == Page::Workshop {
            self.view.as_deref()
        } else {
            None
        };
        editor.reset_work(stock.map(|v| v.seed.as_str()));
        if stock.is_none() {
            editor.tab = Tab::Rig;
        }
        let mut send = None;
        let mut message = None;
        let mut go = None;
        p.card(r);
        for y in [r.top() + 74. * s, footer.top()] {
            p.line(pos2(r.left(), y), pos2(r.right(), y), c.border)
        }
        let close = editor.header(ui, p, header, stock);
        let mut gate = None;
        let mut source = false;
        let mut save = None;
        if let Some(v) = stock
            && editor.tab != Tab::Rig
        {
            gate = editor.production(ui, p, body, footer, v, &mut send);
        } else {
            let library = column(body, 0., body.width() * 0.219);
            let center = column(body, library.width() + 36. * s, body.width() * 0.31);
            let right = Rect::from_min_max(pos2(center.right() + 34. * s, body.top()), body.max);
            for x in [library.right() + 16. * s, center.right() + 17. * s] {
                p.line(pos2(x, body.top()), pos2(x, body.bottom()), c.border)
            }
            if self.ai.state.layout.presets.is_empty() {
                editor.shelf(ui, p, library, &self.profile, stock)
            } else {
                let mut local = self.profile.clone();
                local
                    .projects
                    .extend(self.ai.state.layout.presets.iter().cloned().map(|mut b| {
                        b.id = format!("AI-{}", b.id);
                        b
                    }));
                editor.shelf(ui, p, library, &local, stock);
            }
            let mut rows = right;
            if let Some(v) = stock
                && !v.eliminated
                && !self.read_only()
                && let Some(battle) = &mut self.battle
            {
                let panel = row(right, right.height() - 53. * s, 53. * s);
                if let Some(note) = editor.auto_build(ui, p, panel, v, &mut battle.fabrication) {
                    message = Some(note);
                }
                rows.max.y = panel.top() - 4. * s;
            }
            let first = editor.evaluate(stock);
            let wanted = editor.rows(ui, p, rows, stock, &first);
            let value = editor.evaluate(stock);
            let q = self.profile.quality;
            let scene = self.scene.get_or_insert_with(|| {
                Renderer::acquire(&mut self.preparing, &self.graphics, &self.assets, q)
            });
            editor.inspect_rig(
                ui,
                p,
                center,
                scene,
                &self.profile,
                &value,
                stock.map_or(0, |v| v.side),
                self.age.elapsed().as_secs_f32(),
                self.last.elapsed().as_secs_f32().min(0.10),
            );
            if let Some(e) = scene.error() {
                message = Some((e.to_string(), true))
            }
            let control = |offset: f32, w: f32| {
                box_at(
                    footer.right() - offset * s,
                    footer.center().y - 18. * s,
                    w * s,
                    36. * s,
                )
            };
            let in_game = stock.is_some();
            let compact = in_game && footer.width() < 1200. * s;
            if let Some(v) = stock {
                // Place related actions from the same edge. Reserve the right
                // side for the build and save controls even before editing.
                let mut next = footer.left() + if compact { 119. } else { 173. } * s;
                let mut nav = |width: f32| {
                    let r = box_at(next, footer.center().y - 18. * s, width * s, 36. * s);
                    next = r.right() + 10. * s;
                    r
                };
                let library = nav(114.);
                let track = nav(98.);
                let source_button = nav(if compact { 123. } else { 166. });
                let free = v.lines.iter().filter(|x| x.job.is_none()).count();
                let text = if free == 0 {
                    format!("В очереди  {}", v.queue.len())
                } else if compact {
                    format!("Свободно  {free}/{}", v.lines.len())
                } else {
                    format!("Свободно линий  {} / {}", free, v.lines.len())
                };
                p.left(
                    footer,
                    text,
                    bold(13.3 * s),
                    if free == 0 { c.amber } else { c.good },
                );
                if p.button(ui, "library", library, "book", "Пресеты", Kind::Normal) {
                    go = Some(Page::Presets)
                }
                if let Some(b) = self.battle.as_mut()
                    && !v.eliminated
                {
                    let pinned = b.tracking();
                    if p.button(
                        ui,
                        "track-stock",
                        track,
                        "pin",
                        if pinned { "Снять" } else { "На поле" },
                        if pinned { Kind::Active } else { Kind::Normal },
                    ) {
                        b.toggle_watch()
                    }
                    if ui.rect_contains_pointer(track) {
                        p.hit(ui,"tracking-about",track,false).on_hover_text(
                            "Показывать на поле, что есть на складе для текущего проекта и какие детали нужно найти"
                        );
                    }
                }
                let missing = crate::ui::stock::Available::from(&v.warehouse)
                    .with_delivery(v)
                    .missing(value.shopping.as_deref().unwrap_or(&editor.draft.parts))
                    .count();
                let find = if compact {
                    "Найти"
                } else {
                    "Найти детали"
                };
                let find_all = missing > 0
                    && !v.eliminated
                    && p.button(
                        ui,
                        "source-parts",
                        source_button,
                        "filter",
                        &format!("{find}  ·  {missing}"),
                        Kind::Normal,
                    );
                if !v.eliminated && (find_all || wanted.is_some()) {
                    if self.battle.as_mut().is_some_and(|b| match wanted {
                        Some(k) => b.find_part(v, k),
                        None => b.open_filter(v, Some(&editor.draft)),
                    }) {
                        source = true;
                    } else {
                        message = Some(("Для поиска нужен сборщик на связи".into(), true));
                    }
                }
                let automatic = self
                    .battle
                    .as_ref()
                    .and_then(|b| b.fabrication.as_ref())
                    .is_some_and(|a| a.same(&editor.draft));
                let filled = editor.built.is_none()
                    && !automatic
                    && value.choice.status.is_ok()
                    && clean(&editor.draft.name, 40)
                    && !v.eliminated;
                let label = if automatic {
                    "Заказ оформлен"
                } else if editor.built.is_some() {
                    "Заказ принят…"
                } else if editor.editing {
                    "Собрать один раз"
                } else {
                    "Собрать"
                };
                let review = !value.problems.is_empty() && editor.built.is_none();
                if p.button(
                    ui,
                    "build-once",
                    control(209., 209.),
                    if review { "warn" } else { "plus" },
                    if review {
                        "Что исправить"
                    } else {
                        label
                    },
                    if review {
                        Kind::Normal
                    } else if filled {
                        Kind::Primary
                    } else {
                        Kind::Disabled
                    },
                ) {
                    if review {
                        editor.detail(Detail::Review);
                    } else {
                        match value.choice.order(&editor.draft) {
                            Ok(order) => send = Some(order),
                            Err(why) => message = Some((messages::why(why).into(), true)),
                        }
                    }
                }
                if !editor.editing
                    && p.button(
                        ui,
                        "alter",
                        control(456., 233.),
                        "edit",
                        "Изменить перед сборкой",
                        Kind::Normal,
                    )
                {
                    editor.editing = true
                }
            } else {
                p.icon(
                    "info",
                    footer.left_center() + vec2(10. * s, 0.),
                    17. * s,
                    c.accent,
                );
                p.left(
                    column(footer, 27. * s, 472. * s),
                    "В пресете сохраняется состав без складских номеров.",
                    font(13.1 * s),
                    c.soft,
                );
            }
            if !in_game || editor.editing {
                let offset = if in_game { 222. } else { 0. };
                let copy_width = if compact { 134. } else { 198. };
                let update_width = if compact { 123. } else { 184. };
                if !editor.draft.id.is_empty()
                    && !editor.draft.id.starts_with("AI-")
                    && p.button(
                        ui,
                        "update-blueprint",
                        control(offset + copy_width + 11. + update_width, update_width),
                        "save",
                        if compact {
                            "Обновить"
                        } else {
                            "Обновить пресет"
                        },
                        Kind::Normal,
                    )
                {
                    save = Some(false)
                }
                let copy = !editor.draft.id.is_empty();
                let label = if copy && compact {
                    "Создать копию"
                } else if copy {
                    "Сохранить копию"
                } else {
                    "Сохранить"
                };
                if p.button(
                    ui,
                    "copy-blueprint",
                    control(offset + copy_width, copy_width),
                    "copy",
                    label,
                    if in_game { Kind::Normal } else { Kind::Primary },
                ) {
                    save = Some(copy)
                }
            }
        }
        if let Some(copy) = save {
            message = Some(match editor.save(&mut self.profile, copy) {
                Ok(_) => ("Пресет сохранён".into(), false),
                Err(why) => (why.to_string(), true),
            })
        }
        if let Some(id) = editor.confirm.clone() {
            p.p.rect_filled(p.bounds, 0., Color32::from_black_alpha(148));
            let pop = Rect::from_center_size(p.bounds.center(), vec2(440., 166.) * s);
            p.card(pop);
            let area = pop.shrink(23. * s);
            p.left(
                row(area, 0., 41. * s),
                "Удалить свой пресет?",
                bold(19. * s),
                c.text,
            );
            if p.button(
                ui,
                "keep",
                box_at(area.left(), area.bottom() - 36. * s, 183. * s, 36. * s),
                "",
                "Оставить",
                Kind::Normal,
            ) {
                editor.confirm = None;
            }
            if p.button(
                ui,
                "confirm-project",
                box_at(
                    area.right() - 183. * s,
                    area.bottom() - 36. * s,
                    183. * s,
                    36. * s,
                ),
                "bin",
                "Удалить",
                Kind::Danger,
            ) {
                let mut next = self.profile.clone();
                next.projects.retain(|p| p.id != id || !p.id.starts_with("P-"));
                if next.save().is_ok() {
                    self.profile = next;
                    editor.select(&self.profile.projects[0]);
                } else {
                    message = Some(("Не удалось сохранить библиотеку".into(), true))
                }
            }
        }
        if let Some(order) = send {
            let once = order.op == Op::Build;
            self.order(order);
            if once {
                editor.built = Some(self.serial)
            }
        }
        self.editor = Some(editor);
        if let Some((note, bad)) = message {
            self.report(&note, bad)
        }
        if let Some(lane) = gate {
            if let (Some(b), Some(v)) = (self.battle.as_mut(), self.view.as_deref()) {
                b.locate_gate(v, lane);
            }
            self.back()
        } else if close || source {
            self.back()
        } else if let Some(page) = go {
            self.push(page)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_change_to_one_machine_does_not_change_the_shelf_or_an_accepted_job() {
        let profile = Profile::default();
        let mut editor = Editor::new(&profile);
        let mut stock = editor
            .draft
            .parts
            .iter()
            .enumerate()
            .map(|(i, &kind)| Item::new(kind, i as i64 + 201))
            .collect::<Vec<_>>();
        let first = choose(&editor.draft, &stock, 0, &editor.locks);
        let order = first.order(&editor.draft).unwrap();
        editor.locks = first.assigned();
        editor.draft.best = false;
        let old = editor.draft.parts.iter().position(|k| *k == Part::Cell).unwrap();
        let mut alternative = Item::new(Part::Cell, 50);
        alternative.condition = 91;
        stock.push(alternative);
        editor.pick_lock(old, 50);
        assert!(
            choose(&editor.draft, &stock, 0, &editor.locks)
                .order(&editor.draft)
                .unwrap()
                .items
                .contains(&50)
        );
        editor.insert(Part::Cell, None);
        assert_eq!(profile.projects, defaults());
        assert!(!order.items.contains(&50));
        editor.detach(old);
        assert_eq!(editor.locks.len(), first.assigned().len() - 1);
    }
    #[test]
    fn promoting_a_gun_keeps_the_serial_locks_and_its_ammo() {
        use Part::*;
        let mut editor = Editor::new(&Profile::default());
        editor.draft.parts = vec![
            HullL,
            GunLight,
            AmmoAp,
            GunMedium,
            AmmoLight,
            Cell,
            GunPrecision,
            AmmoMedium,
        ];
        editor.locks = Locks::from([(6, 307), (7, 308), (5, 201), (2, 445)]);
        editor.promote(2);
        assert_eq!(
            editor.draft.parts,
            [
                HullL,
                GunPrecision,
                AmmoMedium,
                GunLight,
                AmmoLight,
                Cell,
                GunMedium,
                AmmoAp
            ]
        );
        assert_eq!(
            editor.locks,
            Locks::from([(1, 307), (2, 308), (5, 201), (7, 445)])
        );
        assert!(editor.editing);
    }
    #[test]
    fn drafts_report_missing_control_and_wrong_chassis() {
        let mut e = Editor::new(&Profile::default());
        let index = e.draft.parts.iter().position(|p| *p == Part::Cpu).unwrap();
        e.detach(index);
        assert_eq!(e.evaluate(None).choice.status.unwrap_err(), "CONTROL");
        e.insert(Part::Cpu, None);
        assert!(e.evaluate(None).choice.status.is_ok());
        e.insert(Part::HullL, Some(0));
        assert!(e.evaluate(None).choice.status.is_err());
    }
}
