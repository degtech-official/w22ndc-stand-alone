//! Optional, local-only battle objectives. Looking at a route never sends an order.
use super::*;
use w22_orders::guidance::{self, Brief, Objective, Post, Project};

#[derive(Default)]
pub(super) struct Briefing {
    last: Option<i64>,
    opportunities: Vec<Brief>,
    picked: Option<Objective>,
    folded: bool,
    route: Option<Pos>,
    posts: Vec<Post>,
    highlighted: bool,
}

impl Briefing {
    fn index(&self) -> usize {
        self.opportunities
            .iter()
            .position(|o| Some(o.kind) == self.picked)
            .unwrap_or_default()
    }
    fn current(&self) -> Option<&Brief> {
        self.opportunities.get(self.index())
    }
    pub(super) fn refresh(&mut self, v: &View, show: bool) {
        self.highlighted = show && !self.folded;
        if !show || self.last == Some(v.tick) {
            return;
        }
        self.last = Some(v.tick);
        let old_priority = self.opportunities.first().map(|b| b.kind);
        self.opportunities = guidance::opportunities(v);
        let priority = self.opportunities.first().map(|b| b.kind);
        if priority != old_priority && matches!(priority, Some(Objective::Defend | Objective::Assault))
            || !self.opportunities.iter().any(|b| Some(b.kind) == self.picked)
        {
            self.picked = None;
        }
        let goal = self
            .current()
            .filter(|o| o.kind == Objective::Recon)
            .map(|o| o.at);
        if goal != self.route {
            self.route = None
        }
        self.posts = goal.map_or_else(Vec::new, |at| guidance::chain(v, at));
    }
    pub(super) fn minimap(&self, pen: &egui::Painter, r: Rect, v: &View, s: f32) {
        if !self.highlighted {
            return;
        }
        let Some(o) = self.current() else { return };
        if self.route.is_some() {
            pen.line_segment([mini(r, v.home.at), mini(r, o.at)], (1.2 * s, BLUE));
        }
        let at = mini(r, o.at);
        let color = match o.kind {
            Objective::Defend | Objective::Contact => RED,
            Objective::Assault | Objective::Salvage => AMBER,
            _ => BLUE,
        };
        let d = 6. * s;
        let points = [
            at - vec2(d, 0.),
            at - vec2(0., d),
            at + vec2(d, 0.),
            at + vec2(0., d),
        ];
        for i in 0..4 {
            let leg = [points[i], points[(i + 1) % 4]];
            pen.line_segment(leg, (3. * s, DARK));
            pen.line_segment(leg, (1.25 * s, color));
        }
    }
    pub(super) fn route(&self, p: &Pen, f: Frames, cam: &Camera, v: &View) {
        let Some(goal) = self.route.filter(|_| self.highlighted) else {
            return;
        };
        let s = f.s;
        let p = p.clip(f.area);
        let mut last = cam.project(v.home.at, 0);
        let connect = |a: Pos2, b: Pos2, tint, margin| {
            let d = b - a;
            if d.length() > s * (15. + margin) {
                let step = d.normalized() * s;
                overlay::trail(&p, a + step * 13., b - step * margin, tint, s, true);
            }
        };
        for (i, post) in self.posts.iter().enumerate() {
            let at = cam.project(post.at, 0);
            let tint = if post.ready {
                GREEN
            } else if post.unit.is_some() {
                BLUE
            } else {
                AMBER
            };
            connect(last, at, tint, 13.);
            last = at;
            if !f.area.contains(at) {
                continue;
            }
            p.p.circle(at, 11. * s, DARK, (1.5 * s, tint));
            p.text(
                at,
                Align2::CENTER_CENTER,
                (i + 1).to_string(),
                bold(12. * s),
                tint,
            );
        }
        let dest = cam.project(goal, 0);
        connect(last, dest, AMBER, 16.);
        p.p.circle(dest, 14. * s, DARK, (1.5 * s, AMBER));
        p.icon("flag", dest, 16. * s, AMBER);
    }
}

fn category(b: &Brief, p: &Palette) -> (&'static str, Color) {
    match b.kind {
        Objective::Defend => ("guard", p.red),
        Objective::Contact => ("focus", p.amber),
        Objective::Assault => ("attack", p.amber),
        Objective::Escort => ("guard", p.good),
        Objective::Salvage => ("box", p.good),
        Objective::Recon => ("signal", p.accent),
        Objective::Equipment => ("factory", p.accent),
        Objective::Resupply => ("ammo", p.amber),
    }
}

impl Battle {
    pub(super) fn show_objective(
        &mut self,
        ui: &Ui,
        p: &Pen,
        f: Frames,
        v: &View,
        enabled: bool,
        out: &mut Vec<Action>,
    ) {
        let s = f.s;
        let c = p.c;
        let state = &mut self.briefing;
        let Some(b) = state.current() else { return };
        let (icon, tint) = category(b, &c);
        let route = b.kind == Objective::Recon;
        let details = route || b.health.is_some();
        let height = if state.folded {
            31.
        } else if details {
            111.
        } else {
            90.
        };
        let width = if state.folded { 205. } else { 332. };
        let card = Rect::from_min_size(f.area.left_top() + vec2(11., 48.) * s, vec2(width, height) * s);
        let cell =
            |x: f32, y: f32, w: f32, h: f32| box_at(card.left() + s * x, card.top() + s * y, w * s, h * s);
        ui.interact(
            card,
            egui::Id::unique("brief-card"),
            egui::Sense::click_and_drag(),
        );
        p.p.rect(card, 7. * s, c.panel, (1.2 * s, c.border), StrokeKind::Inside);
        p.icon(icon, cell(7., 4., 22., 23.).center(), 16. * s, tint);
        let header = cell(33., 2., width - if state.folded { 68. } else { 129. }, 27.);
        p.fitted_left(header, b.title.into(), bold(13.5 * s), c.text);
        let button = |ok| if ok { Kind::Normal } else { Kind::Disabled };
        if p.button(
            ui,
            "brief-fold",
            cell(width - 30., 3., 25., 25.),
            if state.folded { "plus" } else { "minus" },
            "",
            if enabled { Kind::Quiet } else { Kind::Disabled },
        ) {
            state.folded = !state.folded;
            state.route = None;
            return;
        }
        if state.folded {
            return;
        }
        if state.opportunities.len() > 1 {
            let next = cell(237., 4., 59., 23.);
            let hit = p
                .hit(ui, "brief-next", next, enabled)
                .on_hover_text("Другая цель");
            p.paint_button(next, button(enabled), hit.hovered());
            p.left(
                cell(245., 4., 33., 23.),
                format!("{}/{}", state.index() + 1, state.opportunities.len()),
                mono(11.5 * s),
                c.soft,
            );
            p.icon("next", cell(275., 5., 15., 21.).center(), 13. * s, c.accent);
            if enabled && hit.clicked() {
                let i = (state.index() + 1) % state.opportunities.len();
                state.picked = Some(state.opportunities[i].kind);
                state.last = None;
                state.route = None;
                return;
            }
        }
        let preview = state.route == Some(b.at) && route;
        let count = state.posts.iter().filter(|m| m.unit.is_some()).count();
        let inbound = state.posts.iter().filter(|p| p.inbound).count();
        let staffed = state.posts.iter().filter(|m| m.ready).count() + inbound;
        let total = state.posts.len();
        let text = if inbound > 0 && staffed == total {
            format!("Разведчики летят к позициям · {inbound}")
        } else if preview && count < total {
            format!("Нужны свободные разведчики у базы · ещё {}", total - count)
        } else if preview && staffed < total {
            format!("На позиции полетят разведчики у базы · {}", total - staffed)
        } else {
            b.reason.clone()
        };
        p.fitted_left(cell(12., 28., 308., 22.), text, font(12.7 * s), c.soft);
        if details {
            if let Some((hp, max)) = b.health {
                let fill = cell(12., 57., 188., 6.);
                p.p.rect_filled(fill, 3. * s, c.rule);
                p.p.rect_filled(
                    Rect::from_min_size(
                        fill.min,
                        vec2(fill.width() * hp as f32 / max.max(1) as f32, fill.height()),
                    ),
                    3. * s,
                    tint,
                );
                p.right(
                    cell(206., 49., 113., 21.),
                    format!("{hp} / {max}"),
                    mono(12.5 * s),
                    tint,
                );
            } else if total > 0 {
                let w = 192. / total as f32;
                for (i, post) in state.posts.iter().enumerate() {
                    let fill = if post.ready {
                        c.good
                    } else if post.unit.is_some() {
                        c.accent
                    } else {
                        c.rule
                    };
                    p.p.rect_filled(cell(12. + i as f32 * w, 57., w - 4., 6.), 2. * s, fill);
                }
                let line = cell(207., 49., 112., 21.);
                p.right(line, format!("Звенья  {count} / {total}"), bold(12. * s), tint);
                p.hit(ui,"brief-explain",cell(12.,48.,308.,22.),false)
                    .on_hover_text("Зелёные отметки — занятые позиции. Голубые — свободные разведчики у базы. Серые — недостающие звенья.");
            }
        }
        let left = cell(10., height - 36., 151., 28.);
        let right = cell(169., height - 36., 153., 28.);
        let (ic, label) = match b.kind {
            Objective::Recon if !preview => ("route", "Показать путь"),
            Objective::Recon => ("back", "Закрыть путь"),
            Objective::Equipment if b.project == Project::Collector => ("home", "К базе"),
            Objective::Escort | Objective::Equipment => ("focus", "К сборщику"),
            Objective::Defend | Objective::Contact | Objective::Assault => ("attack", "К бою"),
            _ => ("pin", "На карте"),
        };
        let look = p.button(ui, "brief-view", left, ic, label, button(enabled));
        let dispatch = preview && count == total && staffed < total;
        let (symbol, action) = if dispatch {
            ("signal", format!("Развернуть · {}", total - staffed))
        } else if !b.selection.is_empty() {
            ("select", format!("Выбрать · {}", b.selection.len()))
        } else {
            (
                "factory",
                match b.project {
                    Project::Guard => "Боевой S",
                    Project::Scout => "Разведчик XS",
                    Project::Collector => "Сборщик S",
                    Project::Tank => "Гусеничный М",
                }
                .to_owned(),
            )
        };
        let task = if dispatch {
            "brief-dispatch"
        } else {
            "brief-action"
        };
        let act = p.button(
            ui,
            task,
            right,
            symbol,
            &action,
            if enabled { Kind::Active } else { Kind::Disabled },
        );
        if !enabled {
            return;
        }
        let at = b.at;
        if act {
            if dispatch {
                let orders = guidance::dispatch(v, at);
                if orders.is_empty() {
                    out.push(Action::Tip("Проверьте доступность разведчиков"))
                } else {
                    out.extend(orders.into_iter().map(Action::Send))
                }
                state.route = None;
            } else if !b.selection.is_empty() {
                let ids = b.selection.clone();
                self.choose(Some(Focus::Unit(ids[0])), false);
                self.selection = ids;
                self.cam.jump(at);
                self.cam.set(at, 74000.);
            } else {
                out.push(Action::Suggested(b.project))
            }
        } else if look {
            if route {
                if preview {
                    state.route = None;
                    self.cam.jump(v.home.at);
                    self.cam.set(v.home.at, 55000.);
                } else {
                    let home = v.home.at;
                    let mid = home.towards(at, home.dist(at) / 2);
                    self.cam.jump(mid);
                    self.cam.set(mid, home.dist(at) as f32 * 1.24);
                    state.route = Some(at);
                }
            } else {
                self.cam.jump(at);
                self.cam.set(at, if b.health.is_some() { 84000. } else { 56000. });
            }
        }
    }
}
