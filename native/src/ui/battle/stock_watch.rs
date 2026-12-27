//! Optional field card for the blueprint currently open in the workshop.
//! A sighting is a remembered observation, never a promise of availability.
use super::*;
use crate::ui::stock::Available;
use w22_protocol::catalog::Blueprint;

struct Need {
    kind: Part,
    count: usize,
    sites: Vec<Id>,
}

#[derive(Default)]
pub(super) struct Watch {
    pub open: bool,
    tick: Option<i64>,
    original: Vec<Part>,
    parts: Vec<Part>,
    needs: Vec<Need>,
    found: usize,
    receiving: usize,
    sites: Vec<(i64, Id, usize)>,
    cursor: Option<(Part, Id)>,
    offset: usize,
}

const PAGE: usize = 3;

impl Watch {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.tick = None;
    }

    fn refresh(&mut self, v: &View, project: &Blueprint) {
        if self.original != project.parts {
            self.original.clone_from(&project.parts);
            let request = crate::ui::editor::shopping_list(project);
            self.parts.clear();
            self.parts
                .extend_from_slice(request.as_deref().unwrap_or(&project.parts));
            self.tick = None;
            self.cursor = None;
            self.offset = 0;
        }
        if self.tick == Some(v.tick) {
            return;
        }
        self.tick = Some(v.tick);
        let stock = Available::from(&v.warehouse);
        let mut counts = [0usize; w22_protocol::catalog::PARTS.len()];
        self.found = self.parts.len() - stock.missing(&self.parts).count();
        self.receiving = self.parts.len() - self.found;
        for kind in stock.with_delivery(v).missing(&self.parts) {
            counts[kind as usize] += 1;
            self.receiving -= 1;
        }
        // Keep the existing buffers on the usual frame, where the order of
        // missing part kinds hasn't changed.
        let mut n = 0;
        for &kind in &self.parts {
            let count = std::mem::take(&mut counts[kind as usize]);
            if count == 0 {
                continue;
            }
            if n == self.needs.len() {
                self.needs.push(Need {
                    kind,
                    count,
                    sites: vec![],
                })
            }
            let need = &mut self.needs[n];
            need.kind = kind;
            need.count = count;
            need.sites.clear();
            n += 1;
        }
        self.needs.truncate(n);
        self.offset = self.offset.min(n.saturating_sub(1) / PAGE * PAGE);
        if self.needs.is_empty() {
            self.cursor = None;
            return;
        }
        // Build one list per kind from already revealed items. Do not query
        // the static map or assume anything about unexplored piles.
        let mut lookup = [None; w22_protocol::catalog::PARTS.len()];
        for (i, need) in self.needs.iter().enumerate() {
            lookup[need.kind as usize] = Some(i)
        }
        let home = v.shop.receiving();
        // Sort known nonempty sites by distance once, irrespective of how
        // many kinds are missing or how many copies are stacked together.
        self.sites.clear();
        self.sites.extend(
            v.piles
                .iter()
                .enumerate()
                .filter(|(_, site)| !site.empty && (site.top.is_some() || !site.items.is_empty()))
                .map(|(index, site)| (home.range2(site.at), site.id, index)),
        );
        self.sites.sort_unstable();
        for &(_, _, index) in &self.sites {
            let site = &v.piles[index];
            for item in site.top.iter().chain(&site.items) {
                if let Some(i) = lookup[item.kind as usize]
                    && item.acceptable()
                {
                    let ids = &mut self.needs[i].sites;
                    if ids.last() != Some(&site.id) {
                        ids.push(site.id)
                    }
                }
            }
        }
        if let Some((kind, id)) = self.cursor
            && !self
                .needs
                .iter()
                .any(|need| need.kind == kind && need.sites.contains(&id))
        {
            self.cursor = None
        }
    }

    fn next(&mut self, i: usize) -> Option<Id> {
        let row = self.needs.get(i)?;
        if row.sites.is_empty() {
            return None;
        }
        let n = self
            .cursor
            .filter(|(kind, _)| *kind == row.kind)
            .and_then(|(_, id)| row.sites.iter().position(|&a| a == id))
            .map_or(0, |k| (k + 1) % row.sites.len());
        let next = row.sites[n];
        self.cursor = Some((row.kind, next));
        Some(next)
    }

    pub fn marked(&self, id: Id) -> bool {
        self.open && self.cursor.is_some_and(|(_, a)| id == a)
    }
}

impl Battle {
    pub(in crate::ui) fn tracking(&self) -> bool {
        self.watch.open
    }
    pub(in crate::ui) fn toggle_watch(&mut self) {
        self.watch.toggle()
    }

    pub(super) fn project_card(
        &mut self,
        ui: &Ui,
        p: &Pen,
        r: Frames,
        v: &View,
        project: &Blueprint,
        enabled: bool,
        out: &mut Vec<Action>,
    ) {
        if !self.watch.open || v.eliminated {
            return;
        }
        self.watch.refresh(v, project);
        let watch = &mut self.watch;
        let s = r.s;
        let c = p.c;
        let pages = watch.needs.len().div_ceil(PAGE);
        let lines = watch.needs.len().clamp(1, PAGE) as f32;
        let rect = box_at(
            r.area.left() + 11. * s,
            r.area.top() + 48. * s,
            334. * s,
            (98. + lines * 30.) * s,
        );
        // Consume gestures even over the blank parts of the card.
        ui.interact(
            rect,
            egui::Id::unique("stock-card"),
            egui::Sense::click_and_drag(),
        );
        p.p.rect(rect, 8. * s, c.panel, (1.2 * s, c.border), StrokeKind::Inside);
        let area =
            |x: f32, y: f32, w: f32, h: f32| box_at(rect.left() + x * s, rect.top() + y * s, w * s, h * s);
        let kind = if enabled { Kind::Normal } else { Kind::Disabled };
        p.icon("pin", area(9., 6., 22., 24.).center(), 16. * s, c.accent);
        let title = area(36., 5., 203., 26.);
        let name = if project.name.is_empty() {
            "Новый проект"
        } else {
            project.name.as_str()
        };
        p.clip(title).left(title, name, bold(14. * s), c.text);
        p.hit(ui, "tracking-name", title, false).on_hover_text(name);
        let color = if watch.needs.is_empty() && watch.receiving == 0 && !watch.parts.is_empty() {
            c.good
        } else {
            c.accent
        };
        let count = area(242., 5., 48., 26.);
        p.right(
            count,
            format!("{}/{}", watch.found, watch.parts.len()),
            mono(13. * s),
            color,
        );
        p.hit(ui, "tracking-count", count, false).on_hover_text(format!(
            "На складе {} · На приёмке {}",
            watch.found, watch.receiving
        ));
        if p.button(ui, "tracking-close", area(300., 6., 25., 23.), "x", "", kind) {
            watch.toggle();
            return;
        }
        let line = area(11., 35., 312., 3.);
        p.p.rect_filled(line, 1., c.border);
        if watch.receiving > 0 {
            let from = line.width() * watch.found as f32 / watch.parts.len() as f32;
            let size = line.width() * watch.receiving as f32 / watch.parts.len() as f32;
            p.p.rect_filled(
                Rect::from_min_size(line.min + vec2(from, 0.), vec2(size, line.height())),
                1.,
                c.soft,
            );
        }
        if watch.found > 0 {
            p.p.rect_filled(
                Rect::from_min_size(
                    line.min,
                    vec2(
                        line.width() * watch.found as f32 / watch.parts.len() as f32,
                        line.height(),
                    ),
                ),
                1.,
                color,
            );
        }

        let mut go = None;
        if watch.needs.is_empty() {
            let label = if watch.parts.is_empty() {
                "Добавьте детали в проект"
            } else if watch.receiving > 0 {
                "Осталось дождаться приёмки"
            } else {
                "Нужное количество есть на складе"
            };
            p.left(area(13., 47., 300., 25.), label, font(13. * s), color);
        }
        for (row, (index, item)) in watch
            .needs
            .iter()
            .enumerate()
            .skip(watch.offset)
            .take(PAGE)
            .enumerate()
        {
            let y = 45. + 30. * row as f32;
            let block = area(8., y, 318., 28.);
            let active = watch.cursor.is_some_and(|(k, _)| k == item.kind);
            let near = !item.sites.is_empty();
            let response = p.hit(ui, ("tracking-part", index), block, enabled && near);
            if active || response.hovered() {
                p.p.rect_filled(block, 4. * s, c.focused);
            }
            p.art.part(&p.p, item.kind.key(), area(10., y, 36., 28.));
            let part = area(50., y, 161., 28.);
            p.clip(part)
                .left(part, item.kind.spec().name, font(12.8 * s), c.text);
            p.right(
                area(212., y, 36., 28.),
                format!("×{}", item.count),
                mono(12. * s),
                c.amber,
            );
            let (label, col) = if near {
                let n = watch
                    .cursor
                    .filter(|(k, _)| *k == item.kind)
                    .and_then(|(_, id)| item.sites.iter().position(|&a| a == id));
                let count = item.sites.len();
                let text = n.map_or_else(|| format!("{count}  ›"), |j| format!("{}/{count}  ›", j + 1));
                (text, c.good)
            } else {
                ("Не видно".to_string(), c.soft)
            };
            if near && !active {
                p.icon("pin", area(263., y, 18., 28.).center(), 13.2 * s, col)
            }
            p.right(area(249., y, 69., 28.), label, bold(12.4 * s), col);
            if enabled && near && response.clicked() {
                go = Some(index)
            }
            if response.hovered() {
                let note = if near {
                    "Показать известную кучу. Повторный клик выберет следующую. Состав мог измениться."
                } else {
                    "В известных кучах подходящая деталь ещё не замечена."
                };
                response.on_hover_text(format!("{}  ×{}\n{note}", item.kind.spec().name, item.count));
            }
        }
        let y = lines * 30. + 54.;
        let room = if pages > 1 { 106. } else { 151. };
        if pages > 1 {
            let indicator = format!("{}/{}  ›", watch.offset / PAGE + 1, pages);
            if p.button(ui, "tracking-page", area(10., y, 71., 33.), "", &indicator, kind) {
                watch.offset = (watch.offset + PAGE) % (pages * PAGE);
            }
        }
        let opened = !watch.needs.is_empty();
        let filter = opened
            && p.button(
                ui,
                "tracking-filter",
                area(
                    if pages > 1 { 87. } else { 10. },
                    y,
                    if pages > 1 { 125. } else { 156. },
                    33.,
                ),
                "filter",
                "Найти детали",
                kind,
            );
        if p.button(
            ui,
            "tracking-shop",
            area(
                if opened { 324. - room } else { 10. },
                y,
                if opened { room } else { 314. },
                33.,
            ),
            "factory",
            if opened {
                "В цех"
            } else {
                "Открыть в цехе"
            },
            if !enabled {
                Kind::Disabled
            } else if opened {
                Kind::Normal
            } else {
                Kind::Primary
            },
        ) {
            out.push(Action::WorkshopProject);
        }
        if let Some(id) = go.and_then(|i| watch.next(i))
            && let Some(site) = v.site(id)
        {
            self.cam.jump(site.at);
        }
        if filter && !self.open_filter(v, Some(project)) {
            out.push(Action::Tip("Для поиска нужен сборщик на связи"))
        }
    }
}
