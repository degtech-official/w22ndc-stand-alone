use super::*;

fn thumbnail(p: &Blueprint) -> &'static str {
    if p.parts.contains(&Part::Press) {
        return "press-l";
    }
    if p.parts.contains(&Part::GunPrecision) {
        return "precision-m";
    }
    match p.parts.iter().find_map(|k| k.hull()) {
        Some(Hull::XS) if p.parts.contains(&Part::Tool) && !p.parts.contains(&Part::Jet) => "tool",
        Some(Hull::XS) => "scout-xs",
        Some(Hull::S) if p.parts.contains(&Part::Jet) => "light-s",
        Some(Hull::S) => "collector-s",
        Some(Hull::M) if p.parts.contains(&Part::GunMedium) => "medium-m",
        Some(Hull::M) => "collector-m",
        Some(Hull::L) => "heavy-l",
        None => "hull-xs",
    }
}

fn first_fit(stock: &[Item], project: &Blueprint) -> usize {
    let mut free = [0usize; 42];
    for i in stock.iter().filter(|i| i.acceptable()) {
        free[i.kind as usize] += 1
    }
    project
        .parts
        .iter()
        .filter(|&&kind| {
            let n = &mut free[kind as usize];
            if *n == 0 {
                false
            } else {
                *n -= 1;
                true
            }
        })
        .count()
}
impl Editor {
    pub(super) fn shelf(
        &mut self,
        ui: &mut Ui,
        p: &Pen<'_>,
        area: Rect,
        profile: &Profile,
        stock: Option<&View>,
    ) {
        let s = p.s;
        let c = p.c;
        p.left(
            row(area, 0., 26. * s),
            "Библиотека пресетов",
            bold(15.6 * s),
            c.text,
        );
        p.edit(
            ui,
            "projects",
            row(area, 33. * s, 33. * s),
            &mut self.search,
            "Поиск · имя или класс",
            font(13.1 * s),
            40,
        );
        let list = Rect::from_min_max(area.min + vec2(0., 78. * s), area.max - vec2(0., 51. * s));
        let query = self.search.trim().to_lowercase();
        let data = profile
            .projects
            .iter()
            .filter(|b| {
                query.is_empty()
                    || b.name.to_lowercase().contains(&query)
                    || b.parts
                        .iter()
                        .filter_map(|k| k.hull())
                        .any(|h| format!("{h:?}").to_lowercase() == query)
            })
            .collect::<Vec<_>>();
        let count = data.len();
        let custom = data.iter().any(|b| b.id.starts_with("P-"));
        let dy = 55. * s;
        let height = count as f32 * dy + 28. * s * if custom { 2. } else { 1. };
        p.scroll(ui, list, height, &mut self.scroll);
        let pp = &p.clip(list);
        let mut y = list.top() - self.scroll;
        for own in [false, true] {
            let section = data.iter().filter(|b| b.id.starts_with("P-") == own);
            if section.clone().next().is_none() {
                continue;
            }
            let header = box_at(list.left() + 3. * s, y, list.width() - 11. * s, 25. * s);
            pp.left(
                header,
                if own {
                    "Мои пресеты"
                } else {
                    "Стандартные"
                },
                bold(12.2 * s),
                c.soft,
            );
            y += 28. * s;
            for b in section {
                let r = box_at(list.left(), y, list.width() - 8. * s, dy - 4. * s);
                y += dy;
                if !list.intersects(r) {
                    continue;
                }
                let chosen = self.draft.id == b.id;
                let res = pp.hit(ui, ("project", &b.id), r, true);
                if chosen || res.hovered() {
                    pp.p.rect(
                        r,
                        8. * s,
                        if chosen { c.focused } else { c.control },
                        (1., if chosen { c.accent } else { c.border }),
                        StrokeKind::Inside,
                    );
                } else {
                    pp.line(
                        r.left_bottom() + vec2(6. * s, 0.),
                        r.right_bottom() - vec2(7. * s, 0.),
                        c.rule,
                    )
                }
                pp.art.part(&pp.p, thumbnail(b), column(r, 6. * s, 59. * s));
                let text = column(r, 71. * s, r.width() - 76. * s);
                let label = &pp.clip(text);
                label.left(row(text, 3.8 * s, 22. * s), &b.name, bold(13.1 * s), c.text);
                let (info, ink) = if let Some(v) = stock {
                    let n = first_fit(&v.warehouse, b);
                    (
                        format!("{} из {} деталей", n, b.parts.len()),
                        if n == b.parts.len() { c.good } else { c.amber },
                    )
                } else {
                    let m = b.parts.iter().map(|k| k.spec().grams).sum();
                    (format!("{} дет.  ·  {}", b.parts.len(), kilogram(m)), c.muted)
                };
                label.left(row(text, 26. * s, 18. * s), info, font(11.9 * s), ink);
                if res.clicked() {
                    self.select(b)
                }
            }
        }
        if count == 0 {
            pp.left(row(list, 0., 32. * s), "Нет совпадений", font(13.6 * s), c.muted);
        }
        let bottom = row(area, area.height() - 36. * s, 34. * s);
        if p.button(ui, "new-project", bottom, "plus", "Новый пресет", Kind::Normal) {
            self.select(&Blueprint {
                id: String::new(),
                name: "Новый дрон".into(),
                parts: vec![Part::HullXs],
                best: true,
            });
            self.editing = true;
            self.detail = Detail::Replace(0);
        }
    }

    pub(super) fn inspect_rig(
        &mut self,
        ui: &mut Ui,
        p: &Pen<'_>,
        area: Rect,
        scene: &mut Renderer,
        profile: &Profile,
        result: &Evaluation,
        side: usize,
        time_elapsed: f32,
        dt: f32,
    ) {
        let c = p.c;
        let s = p.s;
        let header = row(area, 0., 36. * s);
        let edit = column(header, 0., area.width() - 41. * s);
        let spin = centred(header.right() - 16. * s, header.center().y, 32. * s);
        let name = if self.editing {
            p.edit(
                ui,
                "draft-name",
                edit,
                &mut self.draft.name,
                "Имя машины",
                bold(16. * s),
                40,
            )
            .changed()
        } else {
            p.clip(edit).text(
                edit.center(),
                Align2::CENTER_CENTER,
                &self.draft.name,
                bold(19.2 * s),
                c.text,
            );
            if p.hit(ui, "edit-title", edit, true).clicked() {
                self.editing = true
            }
            false
        };
        if name {
            self.editing = true
        }
        if p.button(
            ui,
            "spin",
            spin,
            if self.spin { "pause" } else { "play" },
            "",
            Kind::Quiet,
        ) {
            self.spin = !self.spin
        }
        let field = Rect::from_min_max(
            header.left_bottom() + vec2(0., 12. * s),
            area.max - vec2(0., 173. * s),
        );
        let input = ui
            .interact(field, egui::Id::unique("spin-model"), Sense::drag())
            .on_hover_cursor(CursorIcon::Grab);
        if input.dragged() {
            self.yaw += input.drag_delta().x / (117. * s);
            self.spin = false;
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if self.spin && !profile.reduced {
            self.yaw = (self.yaw + dt * 0.215) % std::f32::consts::TAU
        }
        let mut quality = profile.quality;
        quality.models = quality.models.max(1);
        let scale = ui.ctx().pixels_per_point() * [1., 1.35, 1.73][quality.materials as usize];
        let wh = [field.width(), field.height()].map(|n| (n * scale).round().clamp(24., 2000.) as u32);
        if let Some(texture) = scene.preview(
            &self.draft.parts,
            side,
            quality,
            wh,
            self.yaw,
            if profile.reduced { 0. } else { time_elapsed },
        ) {
            p.p.image(
                texture,
                field,
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
            if scene.busy() {
                p.text(
                    field.left_bottom(),
                    Align2::LEFT_BOTTOM,
                    "Загрузка…",
                    font(11.8 * s),
                    c.muted,
                );
            }
        } else {
            p.text(
                field.center(),
                Align2::CENTER_CENTER,
                "Выберите корпус",
                bold(16. * s),
                c.soft,
            );
        }
        let totals = measures(&result.actual);
        let hull = self.draft.parts.iter().find_map(|k| k.hull()).map(Hull::spec);
        let values = [
            ("metal", "Масса", kilogram(totals.mass)),
            ("cell", "Питание", format!("{} Вт·ч", totals.energy)),
            (
                "timer",
                "Сборка",
                hull.map(|h| time(h.build)).unwrap_or_else(|| "—".into()),
            ),
        ];
        let top = area.height() - 160. * s;
        for (i, (key, name, value)) in values.into_iter().enumerate() {
            let w = area.width() / 3.;
            let x = area.left() + w * i as f32;
            let block = box_at(x, area.top() + top, w, 39. * s);
            if i > 0 {
                p.line(
                    block.left_top() + vec2(-4., 2.) * s,
                    block.left_bottom() - vec2(4., 2.) * s,
                    c.rule,
                );
            }
            p.icon(key, block.left_center() + vec2(13. * s, 0.), 19. * s, c.accent);
            let left = column(block, 28. * s, w - 28. * s);
            p.left(row(left, 0., 16. * s), name, font(11.7 * s), c.soft);
            p.left(row(left, 17. * s, 21. * s), value, mono(12.8 * s), c.text);
        }
        let limit = hull.map_or(0, |h| h.cm2);
        let color = if totals.area > limit {
            c.red
        } else if totals.area * 10 > limit * 9 {
            c.amber
        } else {
            c.accent
        };
        let line = row(area, top + 55. * s, 23. * s);
        p.left(line, "Монтажная площадь", bold(12.7 * s), c.text);
        p.right(
            line,
            format!("{} / {} м²", size(totals.area), size(limit)),
            mono(12.1 * s),
            color,
        );
        p.bar(
            row(area, top + 82. * s, 6.6 * s),
            totals.area as f32 / limit.max(1) as f32,
            color,
        );
        let mut info = match result.choice.status {
            Ok(kit) => format!(
                "{} · Класс {:?} · {} деталей",
                if kit.air {
                    "Воздушный дрон"
                } else if kit.hull == Hull::XS {
                    "Шагающая машина"
                } else {
                    "Гусеничная машина"
                },
                kit.hull,
                self.draft.parts.len()
            ),
            Err(code) => messages::why(code).to_owned(),
        };
        if result.choice.status == Err("MISSING") {
            let absent = result
                .choice
                .missing
                .iter()
                .take(3)
                .map(|p| p.name())
                .collect::<Vec<_>>();
            info = if self.draft.best {
                format!("Нужны {}", absent.join(", "))
            } else {
                "Выберите экземпляры со склада вручную".into()
            };
        }
        p.paragraph(
            row(area, top + 103. * s, 56. * s),
            info,
            font(12.5 * s),
            if result.choice.status.is_ok() {
                c.soft
            } else {
                c.amber
            },
        );
    }
}
