use super::*;
use crate::audio::Cue;
use w22_protocol::state::EffectKind;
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
        if let Some(result) = &v.finished {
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
        if let Some(cam) = self.battle.as_ref().map(|b| &b.cam)
            && self.rate <= 2
        {
            if self.rate == 1
                && !cam.icons
                && cam.span < 54600.
                && v.side == old.side
                && v.seed == old.seed
                && (1..=12).contains(&(v.tick - old.tick))
            {
                let mut played = 0;
                let prior = crate::scene::frame::by_id(&old.units, |u| u.body.id);
                for u in &v.units {
                    if u.body.side != v.side || !cam.contains(u.body.at, 400) {
                        continue;
                    }
                    let Some(cue) = prior(u.body.id).and_then(|b| cargo_cue(b, u)) else {
                        continue;
                    };
                    let dx = (u.body.at.x - cam.at.x) as f32;
                    let dy = (u.body.at.y - cam.at.y) as f32;
                    let gain = (1. - dx.hypot(dy) / 43200.).max(0.) * (1. - cam.span / 54600.);
                    self.audio.place(cue, gain, dx / cam.span);
                    played += 1;
                    if played >= 3 {
                        break;
                    }
                }
            }
            for fx in v
                .effects
                .iter()
                .rev()
                .filter(|f| f.tick > old.tick && f.tick <= v.tick)
                .take(16)
            {
                let cue = match fx.kind {
                    EffectKind::Shot => Cue::Gun,
                    EffectKind::Hit => Cue::Impact,
                    EffectKind::Burst | EffectKind::Detonation => Cue::Explosion,
                    _ => continue,
                };
                let center = if cue == Cue::Gun { fx.at } else { fx.end };
                if !cam.contains(center, 12000) {
                    continue;
                }
                let dx = (center.x - cam.at.x) as f32;
                let dy = (center.y - cam.at.y) as f32;
                let dist = dx.hypot(dy);
                let gain = (1. - dist / (cam.span + 25000.)).clamp(0.06, 1.) * (80000. / cam.span).min(1.);
                self.audio.place(cue, gain, dx / cam.span)
            }
        }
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
