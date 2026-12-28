use super::*;
use crate::{
    audio::{Ambience, Cue, Machine, Mood},
    scene::camera::Camera,
};
use w22_protocol::{
    catalog::{Hull, Weapon},
    state::{Body, EffectKind},
};
fn tension(v: &View) -> Mood {
    if v.finished.is_some() {
        return Mood::Explore;
    }
    // A firing line near a command centre makes the battle theme escalate.
    // Contacts outside the current observation never feed the director.
    let mut result = Mood::Explore;
    for e in v.effects.iter().rev().take_while(|e| e.tick >= v.tick - 60) {
        if e.hit == v.center.id
            || (e.hit != 0 && e.hit <= v.participants as Id)
            || (e.kind == EffectKind::Burst && e.at.dist(v.center.at) < 18_000)
        {
            return Mood::Assault;
        }
        result = Mood::Fight;
    }
    if result == Mood::Explore
        && v.contacts
            .iter()
            .any(|c| c.visible && c.body.hp > 0 && c.body.hull.is_some())
    {
        Mood::Contact
    } else {
        result
    }
}

fn signature(w: Option<Weapon>) -> Cue {
    match w {
        Some(Weapon::Aa) => Cue::Aa,
        Some(Weapon::Light) => Cue::Light,
        Some(Weapon::Heavy) => Cue::Heavy,
        Some(Weapon::Precision) => Cue::Precision,
        Some(Weapon::Art) => Cue::Art,
        _ => Cue::Medium,
    }
}

fn cue_at(audio: &Audio, cam: &Camera, at: Pos, cue: Cue, strength: f32) {
    if !cam.contains(at, 12_000) {
        return;
    }
    let dx = (at.x - cam.at.x) as f32;
    let dy = (at.y - cam.at.y) as f32;
    let gain = (1. - dx.hypot(dy) / (cam.span + 25_000.)).clamp(0.06, 1.) * (80000. / cam.span).min(1.);
    audio.place(cue, gain * strength, dx / (cam.width() * 0.55).max(1.));
}
fn drive(cam: &Camera, engines: &mut Ambience, before: &Body, now: &Body) {
    if now.hp == 0 || now.riding != 0 || now.hull.is_none() {
        return;
    }
    let air = now.air && now.lift > 0;
    let moving = now.travel != before.travel
        || now.at != before.at
        || now.heading != before.heading
        || now.lift != before.lift;
    if !moving && !air {
        return;
    }
    let slot = if air {
        Machine::Turbine
    } else if now.hull == Some(Hull::XS) {
        Machine::Spider
    } else {
        Machine::Track
    };
    let pan = (now.at.x - cam.at.x) as f32 / (cam.width() * 0.52).max(1.);
    let level = (1. - now.at.dist(cam.at) as f32 / 47000.).max(0.) * (1. - cam.span / 65000.).max(0.);
    engines.add(slot, level * if moving { 1. } else { 0.4 }, pan)
}

fn close_up(audio: &Audio, cam: &Camera, old: &View, v: &View) -> Ambience {
    let mut engines = Ambience::default();
    engines.field((1. - cam.span / 245000.).clamp(0.13, 0.82));
    if cam.icons || cam.span >= 65000. {
        return engines;
    }
    let shop = v.shop.storage.at;
    let proximity = (1. - shop.dist(cam.at) as f32 / 46000.).max(0.);
    if proximity > 0. {
        let working = v
            .lines
            .iter()
            .chain(v.recycler.iter())
            .any(|line| line.job.is_some());
        let pan = (shop.x - cam.at.x) as f32 / (cam.width() * 0.55).max(1.);
        engines.add(
            Machine::Factory,
            proximity * (1. - cam.span / 65000.) * if working { 0.92 } else { 0.43 },
            pan,
        );
    }
    let prior = crate::scene::frame::by_id(&old.units, |u| u.body.id);
    let enemy = crate::scene::frame::by_id(&old.contacts, |u| u.body.id);
    let moving = (v.tick - old.tick) <= 12;
    let mut budget = 8u8;
    let mut emit = |cue, at, gain| {
        if budget > 0 {
            cue_at(audio, cam, at, cue, gain * (1. - cam.span / 65000.));
            budget -= 1;
        }
    };
    for u in &v.units {
        let b = &u.body;
        if b.side != v.side || !u.linked || !cam.contains(b.at, 2300) || b.hp <= 0 {
            continue;
        }
        let Some(last) = prior(b.id).filter(|q| q.linked) else {
            continue;
        };
        if moving {
            drive(cam, &mut engines, &last.body, b);
        }
        if let Some(cue) = cargo_cue(last, u) {
            emit(cue, b.at, 1.);
        } else if u.systems.last_lift.is_some_and(|t| t > old.tick && t <= v.tick) {
            emit(Cue::Secure, b.at, 0.83);
        }
        if (!last.loaded && u.loaded)
            || u.secondary
                .iter()
                .zip(&last.secondary)
                .any(|(a, b)| a.loaded && !b.loaded && a.mag == b.mag)
        {
            emit(Cue::Reload, b.at, 0.79);
        }
        if u.scan_until > v.tick && u.scan_at > old.tick && u.scan_at <= v.tick {
            emit(Cue::Sweep, b.at, 0.53);
        }
    }
    for unit in &v.contacts {
        if !unit.visible || !cam.contains(unit.body.at, 2300) {
            continue;
        }
        let Some(last) = enemy(unit.body.id).filter(|q| q.visible) else {
            continue;
        };
        if moving {
            drive(cam, &mut engines, &last.body, &unit.body);
        }
        if unit
            .loading
            .and_then(|m| m.lifted)
            .is_some_and(|t| t > old.tick && t <= v.tick)
        {
            emit(Cue::Secure, unit.body.at, 0.68);
        }
    }
    for flight in &v.reception.flights {
        let interval = old.tick + 1..=v.tick;
        if interval.contains(&flight.started) {
            emit(Cue::Service, flight.pad, 0.57);
        }
        if interval.contains(&flight.pickup) {
            emit(Cue::Latch, flight.at, 0.71);
        }
    }
    if v.log
        .iter()
        .rev()
        .take_while(|e| e.tick > old.tick)
        .any(|e| e.code == "DELIVERED")
    {
        emit(Cue::Drop, v.shop.storage.at, 0.89);
    }
    engines
}

fn combat(audio: &Audio, cam: &Camera, old: &View, v: &View) {
    let mut shots = 0;
    let mut passes = 0;
    for e in v.effects.iter().rev() {
        if e.tick > v.tick {
            continue;
        }
        if e.kind == EffectKind::Shot
            && e.weapon == Some(Weapon::Art)
            && (old.tick + 1..=v.tick).contains(&(e.tick + e.flight))
            && shots < 14
            && cam.contains(e.end, 12_000)
        {
            cue_at(audio, cam, e.end, Cue::Explosion, 0.95);
            shots += 1;
        }
        if e.kind == EffectKind::Shot && passes < 4 {
            let art = e.weapon == Some(Weapon::Art);
            let delay = if art { (e.flight - 67).max(0) } else { e.flight / 2 };
            if (old.tick + 1..=v.tick).contains(&(e.tick + delay)) {
                let at = if art {
                    e.end
                } else {
                    Pos {
                        x: (e.at.x + e.end.x) / 2,
                        y: (e.at.y + e.end.y) / 2,
                    }
                };
                let cue = if art {
                    Cue::Incoming
                } else if e.weapon == Some(Weapon::Heavy) {
                    Cue::Pass
                } else {
                    Cue::Zip
                };
                if cam.contains(at, 6000) && (art || e.flight >= 2) {
                    cue_at(audio, cam, at, cue, if art { 0.91 } else { 0.58 });
                    passes += 1;
                }
            }
        }
        if shots >= 14 || e.tick <= old.tick || !cam.contains(e.at, 12_000) {
            continue;
        }
        let cue = match e.kind {
            EffectKind::Shot => signature(e.weapon),
            EffectKind::Miss => Cue::Dust,
            EffectKind::Hit => {
                let gun = crate::scene::visible_caliber(v, e);
                match gun {
                    Some(Weapon::Light | Weapon::Aa) => Cue::Nick,
                    Some(Weapon::Precision) => Cue::Pierce,
                    Some(Weapon::Heavy | Weapon::Art) => Cue::Hull,
                    _ if e.id % 2 == 0 => Cue::Clang,
                    _ => Cue::Impact,
                }
            }
            EffectKind::Burst | EffectKind::Detonation => Cue::Explosion,
        };
        cue_at(audio, cam, e.at, cue, 1.);
        shots += 1;
    }
}

fn cargo_cue(old: &w22_protocol::state::Unit, u: &w22_protocol::state::Unit) -> Option<Cue> {
    if !old.linked || !u.linked || u.body.hp <= 0 || u.body.side != old.body.side {
        return None;
    }
    if old.train().count() < u.train().count() {
        return Some(Cue::Latch);
    }
    use crate::scene::has_load;
    match (has_load(old), has_load(u)) {
        (false, true) => Some(Cue::Extend),
        (true, false) => Some(Cue::Retract),
        (true, true) if u.cargo.len() > old.cargo.len() => Some(Cue::Secure),
        _ => None,
    }
}
impl Client {
    pub(super) fn listen(&mut self, v: &View) {
        let Some(old) = self.view.as_deref() else { return };
        if v.side != old.side
            || v.seed != old.seed
            || v.tick < old.tick
            || v.tick - old.tick > 60
            || (v.tick == old.tick && v.finished.is_none())
        {
            self.audio.field(v.tick, Mood::Explore, Ambience::default());
            return;
        }
        if let Some(result) = &v.finished {
            self.audio.field(0, Mood::Explore, Ambience::default());
            if old.finished.is_none() && !result.incomplete {
                self.audio.cue(if result.winner == Some(v.side) {
                    Cue::Success
                } else {
                    Cue::Defeat
                })
            }
            return;
        }
        let threshold = old.log.last().map_or(0, |e| e.id);
        let mut notice = None;
        for e in v.log.iter().filter(|e| e.id > threshold) {
            let (cue, text) = match e.code.as_str() {
                "BUILT" => (Cue::Ready, Some(messages::event(e, &v.deployment.colors))),
                "REPAIRED" | "COMPLETE" => (Cue::Ready, None),
                "DELIVERED" => (Cue::Arrival, None),
                "UNDER_ATTACK" if e.object == v.center.id => {
                    (Cue::Alert, Some("Командный центр под огнём".to_owned()))
                }
                "LOST" | "ELIMINATED" => (Cue::Alert, Some(messages::event(e, &v.deployment.colors))),
                _ => continue,
            };
            if self.rate <= 2 {
                self.audio.cue(cue)
            }
            if let Some(message) = text {
                let kind = if cue == Cue::Alert {
                    Notice::Alarm
                } else {
                    Notice::Ready
                };
                if kind == Notice::Alarm || !matches!(notice, Some((_, Notice::Alarm))) {
                    notice = Some((message, kind));
                }
            }
        }
        let mut drives = Ambience::default();
        if let Some(cam) = self.battle.as_ref().map(|b| &b.cam)
            && self.rate <= 2
        {
            combat(&self.audio, cam, old, v);
            if self.rate == 1 {
                drives = close_up(&self.audio, cam, old, v);
            }
        }
        self.audio.field(v.tick, tension(v), drives);
        if self.profile.subtitles
            && self.page == Page::Battle
            && let Some((message, kind)) = notice
            && self.toast.as_ref().is_none_or(|t| {
                Instant::now() >= t.until
                    || (t.notice != Notice::Error && (t.notice != Notice::Alarm || kind == Notice::Alarm))
            })
        {
            self.toast = Some(Toast::new(message, kind))
        }
    }
}
