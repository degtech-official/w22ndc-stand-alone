//! A collector can use a stock shortfall as an editable material filter.
//! Selecting a preset here neither reserves parts nor submits a build.
use super::*;
use crate::ui::stock::Available;
use w22_protocol::catalog::{Blueprint, PARTS};
use w22_protocol::state::Survey;

#[derive(Default)]
pub(super) struct Picker {
    targets: Vec<Id>,
    kinds: Vec<Part>,
    name: String,
    projects: bool,
    scroll: f32,
}

pub(super) fn known_match(site: &Survey, kinds: &[Part]) -> bool {
    !site.empty
        && !kinds.is_empty()
        && site
            .top
            .iter()
            .chain(&site.items)
            .any(|i| kinds.contains(&i.kind))
}

impl Picker {
    pub(super) fn back(&mut self) -> bool {
        std::mem::take(&mut self.projects)
    }
    fn projects(
        &mut self,
        ui: &Ui,
        p: &Pen<'_>,
        area: Rect,
        v: &View,
        local: &[Blueprint],
        extra: &[Blueprint],
    ) {
        let c = p.c;
        let s = p.s;
        let shelf = Available::from(&v.warehouse);
        let stock = shelf.with_delivery(v);
        let dy = 55. * s;
        p.scroll(
            ui,
            area,
            (local.len() + extra.len()) as f32 * dy,
            &mut self.scroll,
        );
        let pp = &p.clip(area);
        for (i, b) in local.iter().chain(extra).enumerate() {
            let item = box_at(
                area.left(),
                area.top() + i as f32 * dy - self.scroll,
                area.width() - 10. * s,
                dy - 5. * s,
            );
            if !item.intersects(area) {
                continue;
            }
            let request = crate::ui::editor::shopping_list(b);
            let parts = request.as_deref().unwrap_or(&b.parts);
            let n = stock.missing(parts).count();
            let need = stock.kinds(parts);
            let hit = pp.hit(ui, ("supply-preset", i), item, n > 0);
            let ink = if hit.hovered() && n > 0 {
                c.focused
            } else {
                c.field
            };
            pp.p.rect(item, 5. * s, ink, (s, c.rule), StrokeKind::Inside);
            let label = box_at(
                item.left() + 12. * s,
                item.top(),
                item.width() * 0.32,
                item.height(),
            );
            pp.left(label, &b.name, bold(14. * s), c.text);
            let list = box_at(
                label.right() + 12. * s,
                item.top(),
                item.width() * 0.44,
                item.height(),
            );
            if n == 0 {
                pp.left(
                    list,
                    if parts.is_empty() {
                        "Проверьте состав пресета"
                    } else if shelf.missing(parts).next().is_some() {
                        "Осталось дождаться приёмки"
                    } else {
                        "Все виды деталей есть на складе"
                    },
                    font(13. * s),
                    c.soft,
                );
                continue;
            }
            let mut names = need
                .iter()
                .take(3)
                .map(|k| k.spec().name)
                .collect::<Vec<_>>()
                .join(", ");
            if need.len() > 3 {
                names.push_str("…")
            }
            pp.left(list, names, font(12.9 * s), c.soft);
            let right = Rect::from_min_max(pos2(list.right(), item.top()), item.max - vec2(12. * s, 0.));
            pp.right(
                right,
                format!("Не хватает  {n} шт.   ›"),
                bold(13.3 * s),
                c.accent,
            );
            if hit.clicked() {
                self.kinds = need;
                self.name = b.name.clone();
                self.projects = false;
            }
        }
    }

    fn parts(&mut self, ui: &Ui, p: &Pen<'_>, area: Rect) {
        let height = area.height() / 14.;
        let width = area.width() / 3.;
        for (i, part) in PARTS.into_iter().enumerate() {
            let rect = box_at(
                area.left() + (i / 14) as f32 * width,
                area.top() + (i % 14) as f32 * height,
                width - 14. * p.s,
                height,
            );
            let mut selected = self.kinds.contains(&part);
            if p.check(ui, ("filter", i), rect, part.spec().name, &mut selected) {
                self.name.clear();
                if selected {
                    self.kinds.push(part)
                } else {
                    self.kinds.retain(|p| *p != part)
                }
            }
        }
    }
}

impl Battle {
    // When opened in the workshop the player may be inspecting the building.
    // Prefer a selected carrier and show the actual recipient before applying.
    pub(in crate::ui) fn open_filter(&mut self, v: &View, project: Option<&Blueprint>) -> bool {
        let filter = project.map(|b| {
            let request = crate::ui::editor::shopping_list(b);
            let parts = request.as_deref().unwrap_or(&b.parts);
            (
                b.name.clone(),
                Available::from(&v.warehouse).with_delivery(v).kinds(parts),
            )
        });
        self.prepare_filter(v, filter)
    }

    pub(in crate::ui) fn find_part(&mut self, v: &View, part: Part) -> bool {
        self.prepare_filter(v, Some((String::new(), vec![part])))
    }

    fn prepare_filter(&mut self, v: &View, request: Option<(String, Vec<Part>)>) -> bool {
        let mut targets = self.eligible(v, Op::Filter);
        if targets.is_empty()
            && request.is_some()
            && let Some(u) = v
                .units
                .iter()
                .filter(|u| u.online() && u.linked && usable(u, Op::Filter))
                .min_by_key(|u| (!u.idle(), u.body.at.range2(v.shop.receiving()), u.body.id))
        {
            targets.push(u.body.id)
        }
        let Some(u) = targets.first().and_then(|&id| v.unit(id)) else {
            return false;
        };
        if request.as_ref().is_some_and(|(_, parts)| parts.is_empty()) {
            return false;
        }
        let (name, kinds) = request.unwrap_or_else(|| (String::new(), u.filter.clone()));
        self.mode = None;
        self.custom = None;
        self.filters = Some(Picker {
            targets,
            kinds,
            name,
            ..Default::default()
        });
        true
    }

    pub(super) fn filter_dialog(
        &mut self,
        ui: &Ui,
        p: &Pen<'_>,
        v: &View,
        local: &[Blueprint],
        extra: &[Blueprint],
        out: &mut Vec<Action>,
    ) {
        let Some(mut f) = self.filters.take() else { return };
        let lookup = crate::scene::frame::by_id(&v.units, |u| u.body.id);
        f.targets
            .retain(|&id| lookup(id).is_some_and(|u| usable(u, Op::Filter)));
        if f.targets.is_empty() {
            out.push(Action::Tip("Сборщик больше недоступен"));
            return;
        }
        let (s, c) = (p.s, p.c);
        let r = p.page(1048., 664.);
        p.p.rect_filled(p.bounds, 0., Color::from_black_alpha(117));
        p.card(r);
        let left = r.left() + 29. * s;
        let top = r.top() + 19. * s;
        let target = if f.targets.len() == 1 {
            format!("СБОРЩИК  № {}", f.targets[0])
        } else {
            format!("СБОРЩИКОВ  ·  {}", f.targets.len())
        };
        p.heading(
            box_at(left, top, r.width() - 60. * s, 58. * s),
            if f.projects {
                "Для какой сборки"
            } else {
                "Что забирать"
            },
            &target,
        );
        if p.button(
            ui,
            "filter-cancel",
            centred(r.right() - 34. * s, r.top() + 36. * s, 32. * s),
            "x",
            "",
            Kind::Normal,
        ) {
            return;
        }
        if p.button(
            ui,
            "filter-presets",
            box_at(r.right() - 308. * s, top + 8. * s, 230. * s, 36. * s),
            if f.projects { "filter" } else { "book" },
            if f.projects {
                "Вернуться к фильтру"
            } else {
                "По пресету"
            },
            Kind::Normal,
        ) {
            f.projects = !f.projects;
        }
        let note = if f.projects {
            "Учтены склад и приёмка. Лишние детали исключены. Список можно изменить.".to_owned()
        } else if !f.name.is_empty() {
            format!(
                "«{}»  ·  Выбраны недостающие виды деталей. Список можно менять.",
                f.name
            )
        } else {
            "Сборщик забирает отмеченные виды деталей. Пустой список снимает ограничения.".to_owned()
        };
        p.left(
            box_at(left, r.top() + 79. * s, r.width() - 60. * s, 26. * s),
            note,
            font(13.7 * s),
            c.soft,
        );
        let area = Rect::from_min_max(pos2(left, r.top() + 115. * s), r.max - vec2(28., 80.) * s);
        let bottom = r.bottom() - 55. * s;
        if f.projects {
            f.projects(ui, p, area, v, local, extra);
            p.left(
                box_at(left, bottom, r.width() - 58. * s, 34. * s),
                "Комплект берётся для одной машины. Резерв на складе не создаётся.",
                font(13.1 * s),
                c.muted,
            );
        } else {
            f.parts(ui, p, area);
            if p.button(
                ui,
                "filter-any",
                box_at(left, bottom, 144. * s, 34. * s),
                "redo",
                "Брать всё",
                Kind::Normal,
            ) {
                f.kinds.clear();
                f.name.clear();
            }
            let info = if f.kinds.is_empty() {
                "Без ограничений".to_string()
            } else {
                let known = v.piles.iter().filter(|p| known_match(p, &f.kinds)).count();
                format!(
                    "Выбрано  {} из {}     ·     Совпадения в известных кучах  ·  {known}",
                    f.kinds.len(),
                    PARTS.len()
                )
            };
            p.left(
                box_at(left + 166. * s, bottom, 548. * s, 34. * s),
                info,
                font(13.8 * s),
                c.soft,
            );
            if p.button(
                ui,
                "filter-apply",
                box_at(r.right() - 234. * s, bottom, 204. * s, 34. * s),
                "ok",
                "Применить",
                Kind::Primary,
            ) {
                self.selection.clone_from(&f.targets);
                self.focus = self.selection.first().copied().map(Focus::Unit);
                out.push(Action::Send(Order {
                    filter: Some(f.kinds),
                    ..Order::new(Op::Filter).group(f.targets)
                }));
                return;
            }
        }
        self.filters = Some(f)
    }
}
