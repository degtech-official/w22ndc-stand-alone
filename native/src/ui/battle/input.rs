use super::*;
use crate::profile::KEYS;
use egui::{CursorIcon, PointerButton, Sense};

impl Frames {
    fn edge_motion(self, mouse: Pos2) -> Vec2 {
        let window = self.top.union(self.bottom);
        if !window.contains(mouse) {
            return Vec2::ZERO;
        }
        let band = self.edge_band();
        let axis = |low: f32, high: f32, margin: f32| {
            if low < margin {
                -1.
            } else if high < margin {
                1.
            } else {
                0.
            }
        };
        vec2(
            axis(mouse.x - window.left(), window.right() - mouse.x, band.x),
            axis(mouse.y - window.top(), window.bottom() - mouse.y, band.y),
        )
    }
}

fn pressed(ui: &Ui, key: &str) -> bool {
    let Some(key) = Key::from_name(key) else {
        return false;
    };
    ui.input(|i|i.events.iter().any(|e|matches!(e,egui::Event::Key{key:k,physical_key,pressed:true,repeat:false,..} if physical_key.unwrap_or(*k)==key)))
}
impl Battle {
    pub(super) fn where_is(v: &View, f: Option<Focus>) -> Option<Pos> {
        Some(match f? {
            Focus::Center => v.center.at,
            Focus::Unit(id) => v.unit(id)?.body.at,
            Focus::Pile(id) => v.site(id)?.at,
            Focus::Contact(id) => v
                .radar
                .iter()
                .find(|r| r.unit == id)
                .map(|r| r.at)
                .or_else(|| v.contact(id).map(|c| c.body.at))?,
            Focus::Workshop => v.shop.hall.at,
            Focus::Shop(side) => v.shops.iter().find(|shop| shop.side == side)?.shop.hall.at,
        })
    }
    pub(super) fn choose(&mut self, focus: Option<Focus>, extend: bool) {
        self.mode = None;
        self.custom = None;
        self.march.quick = false;
        self.dragging = None;
        self.special = Mode::Normal;
        self.page = 0;
        if let Some(Focus::Unit(id)) = focus {
            if !extend {
                self.selection.clear()
            }
            if extend && self.selection.contains(&id) {
                self.selection.retain(|n| *n != id)
            } else {
                self.selection.push(id)
            }
            self.focus = self.selection.first().copied().map(Focus::Unit)
        } else if !extend {
            self.selection.clear();
            self.focus = focus
        }
    }
    fn click_unit(&mut self, frame: &Sample, id: Id, extend: bool, double: bool) {
        let repeated = self.last_clicked.replace(id) == Some(id);
        if !double || !repeated {
            self.choose(Some(Focus::Unit(id)), extend);
            return;
        }
        let Some(clicked) = frame.actor(id).and_then(|a| a.unit()) else {
            return;
        };
        let mut keep = if extend {
            std::mem::take(&mut self.selection)
        } else {
            Vec::new()
        };
        self.choose(Some(Focus::Unit(id)), false);
        if let Some(parts) = self.presets.get(&id) {
            // Test the same displayed center as box selection. The simulation
            // can be several ticks ahead of the image on the monitor.
            self.selection.extend(frame.actors.iter().filter_map(|actor| {
                let u = actor.unit()?;
                let b = actor.body;
                (b.id != id
                    && b.side == clicked.body.side
                    && u.name == clicked.name
                    && u.hull == clicked.hull
                    && self.presets.get(&b.id) == Some(parts)
                    && self
                        .cam
                        .area
                        .contains(self.cam.project(b.at, b.lift + b.height / 2)))
                .then_some(b.id)
            }));
        }
        keep.retain(|other| !self.selection.contains(other));
        self.selection.append(&mut keep);
    }
    pub(super) fn jump(&mut self, v: &View, focus: Focus, select: bool) {
        if let Some(at) = Self::where_is(v, Some(focus)) {
            self.cam.jump(at);
            if select {
                self.choose(Some(focus), false)
            }
        }
    }
    pub(super) fn focus_camera(&mut self, v: &View, track: bool) {
        let Some(f) = self.focus else {
            self.cam.jump(v.center.at);
            return;
        };
        let old = self.cam.follow;
        self.jump(v, f, false);
        if track
            && let Focus::Unit(id) = f
            && old != Some(id)
            && v.unit(id).is_some_and(|u| u.linked && u.body.hp > 0)
        {
            self.cam.follow = Some(id);
        }
    }

    pub(super) fn track_camera(&mut self, v: &View, frame: &Sample) {
        let Some(id) = self.cam.follow else { return };
        if self.focus != Some(Focus::Unit(id)) || v.eliminated {
            self.cam.follow = None;
            return;
        }
        let Some(actor) = frame.actors.iter().find(|a| {
            a.body.side == v.side && a.body.id == id && a.body.hp > 0 && a.unit().is_some_and(|u| u.linked)
        }) else {
            self.cam.follow = None;
            return;
        };
        let body = actor.body;
        // Project the centre of a flying vehicle back onto the ground. Keep
        // using the interpolated pose even when the core publishes in batches.
        let z = body.lift + body.height / 2;
        let y = -(z as f32 * self.cam.sin / self.cam.cos).round() as i64;
        self.cam.set(body.at.offset(0, y), self.cam.span);
    }
    pub(super) fn group(&mut self, v: &View, n: usize, save: bool, center: bool) {
        if n > 9 {
            return;
        }
        if save {
            self.set_group(n, self.selection.clone());
            return;
        }
        let mut ids = self.groups[n].clone();
        ids.retain(|id| v.unit(*id).is_some());
        if let Some(&first) = ids.first() {
            let double = self
                .last_group
                .is_some_and(|(k, t)| k == n && t.elapsed().as_millis() < 420);
            self.last_group = Some((n, Instant::now()));
            self.choose(Some(Focus::Unit(first)), false);
            self.selection = ids;
            if center || double {
                self.jump(v, Focus::Unit(first), false)
            }
        }
    }
    fn locate(&self, v: &View, frame: &Sample, cursor: Pos2, s: f32) -> Option<Focus> {
        let mut result = None;
        let mut distance = f32::MAX;
        let k = self.cam.scale;
        let mut check = |at: Pos, h: i64, r: f32, focus: Focus| {
            let p = self.cam.project(at, h);
            let d = p.distance(cursor);
            if d <= r.max(11. * s) && d < distance {
                result = Some(focus);
                distance = d
            }
        };
        for a in &frame.actors {
            let b = a.body;
            check(
                b.at,
                b.lift + b.height / 2,
                b.radius as f32 * k * 1.27,
                if b.side == v.side {
                    Focus::Unit(b.id)
                } else {
                    Focus::Contact(b.id)
                },
            );
        }
        for r in &v.radar {
            if !v.contact(r.unit).is_some_and(|c| c.visible) {
                check(
                    r.at,
                    r.altitude - self.cam.map.ground(r.at),
                    14. * s,
                    Focus::Contact(r.unit),
                );
            }
        }
        check(v.center.at, 2800, 6840. * k, Focus::Center);
        for c in &v.contacts {
            let b = c.body;
            if (c.visible && b.hull.is_some())
                || !self.sightings.show(c)
                || (!c.visible && v.radar.iter().any(|r| r.unit == b.id))
            {
                continue;
            }
            check(
                b.at,
                if c.visible { b.lift + b.height / 2 } else { b.lift },
                b.radius as f32 * k,
                Focus::Contact(b.id),
            )
        }
        for p in v.piles.iter().filter(|p| !p.empty) {
            check(p.at, 740, 2400. * k, Focus::Pile(p.id))
        }
        if result.is_some() {
            return result;
        }
        for (f, shop) in std::iter::once((Focus::Workshop, &v.shop))
            .chain(v.shops.iter().map(|b| (Focus::Shop(b.side), &b.shop)))
        {
            let h = shop.hall;
            let a = self.cam.project(h.at.offset(-h.w, -h.d), h.h);
            let b = self.cam.project(h.at.offset(h.w, h.d), 0);
            let r = Rect::from_two_pos(a, b);
            if r.contains(cursor) || cursor.distance(r.center()) < 12. * s {
                return Some(f);
            }
        }
        None
    }
    fn shortcuts(
        &mut self,
        ui: &Ui,
        v: &View,
        profile: &Profile,
        layout: &Layout,
        replay: bool,
        out: &mut Vec<Action>,
    ) {
        // Tab can give a non-text HUD control focus. That must not lock
        // out overview, control groups or subsequent RTS shortcuts.
        if ui.ctx().text_edit_focused() {
            return;
        }
        // Keyboard pan and tactical overview own navigation in the field.
        // Leave focus navigation alone in menus and dialogs.
        if ui.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: Key::Tab | Key::ArrowUp | Key::ArrowRight | Key::ArrowLeft | Key::ArrowDown,
                        pressed: true,
                        ..
                    }
                )
            })
        }) {
            ui.memory_mut(|m| {
                m.move_focus(egui::FocusDirection::None);
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        let m = ui.input(|i| i.modifiers);
        for n in 0..10 {
            if pressed(ui, &n.to_string()) {
                self.group(v, n, m.command, false);
                return;
            }
        }
        if m.command || m.alt {
            return;
        }
        if !replay {
            let change =
                ui.input(|s| i64::from(s.key_pressed(Key::PageUp)) - i64::from(s.key_pressed(Key::PageDown)));
            if change != 0 {
                let mut count = 0;
                for u in self.units(v).filter(|u| u.body.air).take(32) {
                    let z = (u.altitude + 2000 * change).clamp(0, 24000);
                    out.push(Action::Send(equipment::height(u, z)));
                    count += 1;
                }
                if count == 0 {
                    out.push(Action::Tip("Выберите летающую машину"))
                }
                return;
            }
        }
        if !replay
            && let Some((n, _)) = layout
                .buttons
                .iter()
                .enumerate()
                .find(|(_, b)| b.key.as_ref().is_some_and(|k| pressed(ui, k)))
        {
            self.personal(v, layout, n, out);
            return;
        }
        for (name, _, _) in KEYS {
            if !pressed(ui, profile.key(name)) {
                continue;
            }
            match name {
                "overview" => self.cam.overview(),
                "idle" => self.idle_units(v, m.shift, out),
                "alarm" => self.go_to_alarm(out),
                "focus" => self.focus_camera(v, m.shift),
                "stock" if !replay && !v.eliminated => self.toggle_watch(),
                "workshop" if !replay => out.push(Action::Open(Page::Workshop)),
                _ if replay => {}
                "auto" if self.any(v, Op::Collect) => self.toggle_harvest(v, out),
                _ => {
                    let op = match name {
                        "move" => Op::Move,
                        "attack" if !self.any(v, Op::Attack) && self.any(v, Op::Salvo) => Op::Salvo,
                        "attack" => Op::Attack,
                        "advance" => Op::AttackMove,
                        "formation" => Op::Formation,
                        "guard" => Op::Guard,
                        "patrol" => Op::Patrol,
                        "hold" => Op::Hold,
                        "stop" => Op::Stop,
                        "auto" => Op::Pursue,
                        "collect" => Op::Collect,
                        "scan" => Op::Scan,
                        "inspect" => Op::Inspect,
                        "filter" => Op::Filter,
                        "deliver" => Op::Deliver,
                        "return" => Op::Return,
                        "reload" => Op::Reload,
                        _ => continue,
                    };
                    if self.any(v, op) {
                        self.arm(v, op, out)
                    }
                }
            }
            break;
        }
    }
    pub(super) fn control(
        &mut self,
        ui: &Ui,
        v: &View,
        sample: &Sample,
        profile: &Profile,
        layout: &Layout,
        frames: Frames,
        dt: f32,
        replay: bool,
        out: &mut Vec<Action>,
    ) {
        use PointerButton::*;
        self.shortcuts(ui, v, profile, layout, replay, out);
        self.hover = None;
        let area = frames.area;
        let response = ui.interact(area, egui::Id::unique("map-field"), Sense::click_and_drag());
        let Some(mouse) = ui.input(|i| i.pointer.latest_pos()) else {
            self.sightings.field(v, None);
            self.dragging = None;
            return;
        };
        let m = ui.input(|i| i.modifiers);
        let inside = area.contains(mouse);
        let mut motion = ui.input(|i| {
            let axis = |a, b| i.key_down(a) as i32 - i.key_down(b) as i32;
            vec2(
                axis(Key::ArrowRight, Key::ArrowLeft) as f32,
                axis(Key::ArrowDown, Key::ArrowUp) as f32,
            )
        });
        // The entire window scrolls. Hit testing on the map only owns
        // zoom and selection, so crossing either HUD seam cannot move it.
        if profile.edge && ui.input(|i| i.focused && !i.pointer.any_down()) {
            motion += frames.edge_motion(mouse);
        }
        if self.journal.open {
            let no_pin = replay || v.eliminated;
            if frames.journal_card(no_pin, v.log.len()).contains(mouse) {
                self.sightings.field(v, None);
                self.dragging = None;
                return;
            }
            if !frames.journal_button(no_pin).contains(mouse) && ui.input(|i| i.pointer.any_pressed()) {
                self.journal.open = false;
            }
        }
        if inside && response.hovered() {
            let (wheel, scale) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let flip = if profile.invert { -1. } else { 1. };
            let speed = profile.scroll_speed as f32 * 0.01;
            if (scale - 1.).abs() > 0.0001 {
                self.cam.zoom(mouse, 1. / scale.clamp(0.65, 1.52))
            } else if wheel.abs() > 0.001 {
                self.cam
                    .zoom(mouse, (-wheel * 0.0044 * flip * speed).clamp(-0.49, 0.49).exp())
            }
            self.hover = self.locate(v, sample, mouse, frames.s);
            if self.mode.is_some() || self.custom.is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair)
            } else if self.hover.is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand)
            }
        }
        self.sightings.field(v, self.hover);
        if response.dragged_by(Middle) {
            self.cam.pan(-ui.input(|i| i.pointer.delta()));
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        if motion != Vec2::ZERO {
            self.cam
                .pan(motion * (dt * frames.s * profile.scroll_speed as f32 * 6.6))
        }
        let alternate = profile.control_click && m.ctrl;
        if self.custom.is_some() && !replay {
            if response.secondary_clicked() || alternate && response.clicked_by(Primary) {
                self.custom = None;
                self.dragging = None;
                return;
            }
            if response.drag_started_by(Primary) {
                self.dragging = ui.input(|i| i.pointer.press_origin())
            }
            if response.clicked_by(Primary) || response.drag_stopped_by(Primary) {
                if inside {
                    self.commit_custom(v, layout, self.gesture(v, mouse), out)
                }
                self.dragging = None
            }
            return;
        }
        if !replay
            && !v.eliminated
            && self.mode.is_none()
            && self.selection.len() > 1
            && (response.drag_started_by(Secondary) || alternate && response.drag_started_by(Primary))
        {
            self.mode = Some(Op::Formation);
            self.march.quick = true;
            self.dragging = ui.input(|i| i.pointer.press_origin());
        }
        if self.mode == Some(Op::Formation) && !replay {
            if !self.march.quick
                && (response.secondary_clicked() || alternate && response.clicked_by(Primary))
            {
                self.mode = None;
                self.dragging = None;
                return;
            }
            if response.drag_started_by(Primary) {
                self.dragging = ui.input(|i| i.pointer.press_origin());
            }
            if response.clicked_by(Primary)
                || response.drag_stopped_by(Primary)
                || self.march.quick && response.drag_stopped_by(Secondary)
            {
                if inside {
                    let mut g = self.gesture(v, mouse);
                    g.at = g.at.bounded(0);
                    self.commit_march(v, g, out)
                } else {
                    if self.march.quick {
                        self.mode = None
                    }
                    self.dragging = None;
                    self.march.quick = false;
                }
            } else if !ui.input(|i| i.pointer.any_down()) {
                self.dragging = None;
                if std::mem::take(&mut self.march.quick) {
                    self.mode = None;
                }
            }
            return;
        }
        if response.drag_started_by(Primary) && !alternate && self.mode.is_none() {
            self.dragging = ui.input(|i| i.pointer.press_origin());
        }
        if response.drag_stopped_by(Primary)
            && let Some(start) = self.dragging.take()
        {
            let bounds = Rect::from_two_pos(mouse, start);
            let mut ids = if m.shift { self.selection.clone() } else { vec![] };
            for a in &sample.actors {
                let b = a.body;
                if b.side != v.side || !bounds.contains(self.cam.project(b.at, b.lift + b.height / 2)) {
                    continue;
                }
                if ids.contains(&b.id) {
                    ids.retain(|id| *id != b.id)
                } else {
                    ids.push(b.id)
                }
            }
            self.selection = ids;
            self.focus = self.selection.first().copied().map(Focus::Unit);
            self.page = 0;
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.dragging = None
        }
        if !inside {
            return;
        }
        let left = response.clicked_by(Primary);
        let right = response.clicked_by(Secondary) || (left && alternate);
        if left && !right && self.mode.is_none() {
            let double = response.double_clicked_by(Primary);
            if let Some(Focus::Unit(id)) = self.hover {
                self.click_unit(sample, id, m.shift, double);
            } else {
                self.last_clicked = None;
                if self.hover == Some(Focus::Workshop) && !replay {
                    self.choose(self.hover, false);
                    out.push(Action::Open(Page::Workshop))
                } else {
                    self.choose(self.hover, m.shift);
                }
            }
        } else if (left || right) && !replay {
            self.execute(v, self.hover, self.cam.pick(mouse), m.shift, out)
        }
    }
}

#[cfg(all(test, debug_assertions))]
pub(in crate::ui) fn check_selection(sample: &View) {
    // A copy of the first observation, kept out of the match and journal.
    let mut v = sample.clone();
    v.units = vec![sample.units[0].clone(); 2];
    v.units[0].body.id = 101;
    v.units[1].body.id = 102;
    let mut other = v.units[0].clone();
    other.body.id = 103;
    other.name.push_str(" II");
    v.units.push(other);
    let mut variant = v.units[0].clone();
    variant.body.id = 104;
    variant.parts.pop();
    v.units.push(variant);
    for u in &mut v.units {
        u.body.at = pt(0, 0);
    }
    v.units[1].body.at = pt(104_000, 0);
    v.units[1].parts.reverse();
    let mut b = Battle::new(&v);
    b.cam.resize(box_at(0., 35., 1280., 550.), 1);
    b.cam.set(pt(0, 0), 35_400.);
    assert!(!b.cam.contains(v.units[1].body.at, 0));
    v.units[1].parts.pop();
    b.roster(&v);
    let mut frame = Sample::new(&v, None, 0., 1.);
    b.click_unit(&frame, 103, false, false);
    b.click_unit(&frame, 101, false, true);
    assert_eq!(b.selection, [101]);
    b.click_unit(&frame, 101, false, true);
    assert_eq!(b.selection, [101]);
    b.cam.overview();
    b.click_unit(&frame, 101, false, true);
    assert_eq!(b.selection, [101, 102]);
    b.cam.overview();
    // A unit in the simulation's next position is not selected until its
    // displayed center moves above the HUD and onto the map.
    frame.actors[1].body.at = b.cam.pick(b.cam.area.center_bottom() + vec2(0., 42.));
    b.click_unit(&frame, 101, false, true);
    assert_eq!(b.selection, [101]);
    frame.actors[1].body.at = pt(2_000, 0);
    b.click_unit(&frame, 101, false, true);
    assert_eq!(b.selection, [101, 102]);
    b.click_unit(&frame, 103, false, false);
    b.click_unit(&frame, 102, true, false);
    b.click_unit(&frame, 102, true, true);
    assert_eq!(b.selection, [102, 101, 103]);
    assert_eq!(b.focus, Some(Focus::Unit(102)));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_outer_window_edges_pan_the_camera() {
        for (w, h, s) in [(2560., 1440., 1.66), (1280., 720., 0.83), (960., 600., 0.62)] {
            let top = box_at(17., 30., w, 32. * s);
            let bottom = box_at(top.left(), top.top() + h - 139. * s, w, 139. * s);
            let area = Rect::from_min_max(top.left_bottom(), bottom.right_top());
            let f = Frames { top, bottom, area, s };
            let screen = top.union(bottom);
            let x = Vec2::X;
            let y = Vec2::Y;
            for (p, d) in [
                (screen.left_center(), -x),
                (screen.right_center(), x),
                (screen.center_top(), -y),
                (screen.center_bottom(), y),
                (screen.left_top(), -x - y),
                (screen.right_bottom(), x + y),
                (screen.right_top(), x - y),
                (screen.left_bottom(), -x + y),
                (top.left_center(), -x),
                (bottom.right_center(), x),
            ] {
                assert_eq!(f.edge_motion(p), d);
                assert_eq!(f.edge_motion(p - d * 2.), d);
                assert_eq!(f.edge_motion(p + d), Vec2::ZERO);
            }
            for p in [area.center_top(), area.center_bottom()] {
                for n in [-1., 0., 1.] {
                    assert_eq!(f.edge_motion(p + n * y), Vec2::ZERO);
                }
            }
            for i in 0..8 {
                assert_eq!(f.edge_motion(f.view_button(i).right_center()), Vec2::ZERO);
            }
            if w == 2560. {
                assert_eq!(f.edge_motion(top.left_top() + vec2(19., 13.)), -x - y);
                assert_eq!(f.edge_motion(top.left_top() + vec2(21., 15.)), Vec2::ZERO);
            }
        }
    }

    #[test]
    fn every_configurable_binding_can_be_entered() {
        for (_, _, key) in KEYS {
            assert!(Key::from_name(key).is_some(), "{key}")
        }
        for n in 0..10 {
            assert!(Key::from_name(&n.to_string()).is_some())
        }
    }
}
