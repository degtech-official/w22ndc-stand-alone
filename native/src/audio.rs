//! The mixer only receives cues derived from the local observation.
//! Its sample clock never drives input, simulation or replay.
mod bed;
#[cfg(test)]
mod listening;
use crate::profile::Profile;
pub use bed::{Ambience, Machine, Mood};
use bed::{Bed, Director};
use crossbeam_channel::{Receiver, Sender, bounded};
use rodio::{ChannelCount, SampleRate, Source};
use std::{
    f32::consts::TAU,
    thread,
    time::{Duration, Instant},
};

// The film's original stereo Foley is 24 kHz signed little-endian PCM. Keeping
// it embedded avoids file access and decoding on the audio callback.
const STUDIO_SAMPLES: usize = crate::film::NIGHT_FRAMES * SECOND / crate::film::NIGHT_FPS;
const STUDIO: &[u8; STUDIO_SAMPLES * 4] = include_bytes!("../sound/night-24k-stereo.bin");
type Projection = Option<(Instant, bool)>;

#[derive(Default)]
struct Foley {
    cursor: usize,
    gain: f32,
    level: f32,
}
impl Foley {
    fn sync(&mut self, clock: Projection) {
        if let Some((epoch, large)) = clock {
            // An audio device may take longer to open than the video.
            let elapsed = epoch.elapsed().as_nanos() * RATE as u128 / 1_000_000_000;
            self.cursor = (elapsed % STUDIO_SAMPLES as u128) as usize;
            self.level = if large { 1. } else { 0.235 };
        } else {
            self.level = 0.;
        }
    }
    fn sample(&mut self) -> [f32; 2] {
        if self.level == 0. && self.gain < 1e-5 {
            self.gain = 0.;
            return [0., 0.];
        }
        self.gain += (self.level - self.gain) * 0.0014;
        let pos = self.cursor * 4;
        self.cursor = (self.cursor + 1) % STUDIO_SAMPLES;
        [pos, pos + 2].map(|i| i16::from_le_bytes([STUDIO[i], STUDIO[i + 1]]) as f32 * (self.gain / 32768.))
    }
}

const RATE: u32 = 24000;
const SECOND: usize = RATE as usize;
const POLYPHONY: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Click,
    Order,
    Reject,
    Arrival,
    Ready,
    Alert,
    Success,
    Defeat,
    Sweep,
    Light,
    Medium,
    Precision,
    Aa,
    Heavy,
    Art,
    Nick,
    Pierce,
    Dust,
    Impact,
    Hull,
    Clang,
    Explosion,
    Extend,
    Latch,
    Retract,
    Secure,
    Reload,
    Service,
    Drop,
    Zip,
    Pass,
    Incoming,
}
const CUES: [Cue; 32] = [
    Cue::Click,
    Cue::Order,
    Cue::Reject,
    Cue::Arrival,
    Cue::Ready,
    Cue::Alert,
    Cue::Success,
    Cue::Defeat,
    Cue::Sweep,
    Cue::Light,
    Cue::Medium,
    Cue::Precision,
    Cue::Aa,
    Cue::Heavy,
    Cue::Art,
    Cue::Nick,
    Cue::Pierce,
    Cue::Dust,
    Cue::Impact,
    Cue::Hull,
    Cue::Clang,
    Cue::Explosion,
    Cue::Extend,
    Cue::Latch,
    Cue::Retract,
    Cue::Secure,
    Cue::Reload,
    Cue::Service,
    Cue::Drop,
    Cue::Zip,
    Cue::Pass,
    Cue::Incoming,
];

fn sampled(cue: Cue) -> Option<Vec<f32>> {
    use Cue::*;
    let (data, level): (&[u8], f32) = match cue {
        Light => (include_bytes!("../sound/field/light.bin"), 1.01),
        Medium => (include_bytes!("../sound/field/medium.bin"), 0.86),
        Precision => (include_bytes!("../sound/field/precision.bin"), 0.82),
        Aa => (include_bytes!("../sound/field/aa.bin"), 0.89),
        Heavy => (include_bytes!("../sound/field/heavy.bin"), 1.06),
        Art => (include_bytes!("../sound/field/art.bin"), 1.12),
        Nick => (include_bytes!("../sound/field/nick.bin"), 0.67),
        Pierce => (include_bytes!("../sound/field/pierce.bin"), 0.86),
        Dust => (include_bytes!("../sound/field/earth.bin"), 0.67),
        Impact => (include_bytes!("../sound/field/metal.bin"), 0.84),
        Hull => (include_bytes!("../sound/field/hull.bin"), 0.94),
        Clang => (include_bytes!("../sound/field/clang.bin"), 0.72),
        Explosion => (include_bytes!("../sound/field/blast.bin"), 1.04),
        Extend => (include_bytes!("../sound/field/extend.bin"), 0.57),
        Latch => (include_bytes!("../sound/field/latch.bin"), 0.59),
        Retract => (include_bytes!("../sound/field/retract.bin"), 0.54),
        Secure => (include_bytes!("../sound/field/secure.bin"), 0.69),
        Reload => (include_bytes!("../sound/field/reload.bin"), 0.43),
        Service => (include_bytes!("../sound/field/service.bin"), 0.42),
        Drop => (include_bytes!("../sound/field/drop.bin"), 0.48),
        Zip => (include_bytes!("../sound/field/zip.bin"), 0.67),
        Pass => (include_bytes!("../sound/field/pass.bin"), 0.43),
        Incoming => (include_bytes!("../sound/field/incoming.bin"), 0.44),
        _ => return None,
    };
    Some(
        data.chunks_exact(2)
            .map(|p| i16::from_le_bytes([p[0], p[1]]) as f32 * (level / 32768.))
            .collect(),
    )
}

#[derive(Default, Copy, Clone, PartialEq)]
struct Levels {
    fx: u8,
    music: u8,
    battle: bool,
}
#[derive(Clone, Copy)]
struct Trigger {
    sample: usize,
    level: f32,
    pan: f32,
}
enum Message {
    Film(Projection),
    Levels(Levels),
    Cue(Trigger),
    Field(Mood, Ambience),
}

pub struct Audio {
    tx: Option<Sender<Message>>,
    levels: Levels,
    film: Projection,
    stop: Option<Sender<()>>,
    director: Director,
}
impl Audio {
    pub fn new(active: bool) -> Self {
        let mut this = Self {
            tx: None,
            levels: Levels::default(),
            film: None,
            stop: None,
            director: Director::default(),
        };
        if active {
            let (tx, rx) = bounded(64);
            let (end, done) = bounded(1);
            // Sampling and device negotiation must not delay the title screen.
            if thread::Builder::new()
                .name("Sound".to_owned())
                .spawn(move || {
                    let Ok(mut output) = rodio::DeviceSinkBuilder::open_default_sink() else {
                        return;
                    };
                    output.log_on_drop(false);
                    output.mixer().add(Mix::new(rx));
                    let _ = done.recv();
                })
                .is_ok()
            {
                this.tx = Some(tx);
                this.stop = Some(end)
            }
        }
        this
    }
    pub fn configure(&mut self, profile: &Profile, battle: bool) {
        let levels = if profile.muted {
            Levels::default()
        } else {
            Levels {
                fx: profile.volume,
                music: profile.music,
                battle,
            }
        };
        if !battle {
            self.director = Director::default();
        }
        self.set_levels(levels);
    }
    pub fn suspend(&mut self) {
        self.film(None);
        self.director = Director::default();
        self.set_levels(Levels::default());
    }
    fn set_levels(&mut self, levels: Levels) {
        if levels != self.levels
            && let Some(tx) = &self.tx
            && tx.try_send(Message::Levels(levels)).is_ok()
        {
            self.levels = levels
        }
    }
    pub fn film(&mut self, clock: Projection) {
        if self.film != clock
            && let Some(tx) = &self.tx
            && tx.try_send(Message::Film(clock)).is_ok()
        {
            self.film = clock;
        }
    }
    pub fn field(&mut self, now: i64, requested: Mood, drives: Ambience) {
        let wanted = self.director.pick(now, requested);
        if let Some(tx) = &self.tx {
            let _ = tx.try_send(Message::Field(wanted, drives));
        }
    }
    pub fn cue(&self, cue: Cue) {
        self.place(cue, 1., 0.)
    }
    pub fn place(&self, cue: Cue, level: f32, pan: f32) {
        if let Some(tx) = &self.tx
            && self.levels.fx > 0
            && level > 0.01
        {
            let _ = tx.try_send(Message::Cue(Trigger {
                sample: cue as usize,
                level: level.min(1.),
                pan: pan.clamp(-1., 1.),
            }));
        }
    }
}
impl Drop for Audio {
    fn drop(&mut self) {
        if let Some(tx) = self.stop.take() {
            let _ = tx.try_send(());
        }
    }
}

fn tone(out: &mut [f32], start: f32, freq: f32, tail: f32, gain: f32) {
    let from = (start * RATE as f32) as usize;
    for (i, y) in out
        .iter_mut()
        .skip(from)
        .take((tail * RATE as f32) as usize)
        .enumerate()
    {
        let t = i as f32 / RATE as f32;
        let a = t * freq * TAU;
        let env = (t * 440.).min(1.) * (1. - t / tail).powi(3);
        *y += gain * env * (a.sin() + 0.19 * (a * 2.013).sin() + 0.055 * (a * 3.989).sin());
    }
}
fn cue_sound(cue: Cue) -> Vec<f32> {
    if let Some(take) = sampled(cue) {
        return take;
    }
    use Cue::*;
    let n = match cue {
        Click => 0.045,
        Order => 0.14,
        Success | Defeat => 2.22,
        Alert => 0.70,
        _ => 0.49,
    };
    let mut a = vec![0.; (n * RATE as f32) as usize];
    match cue {
        Sweep => {
            for (i, s) in a.iter_mut().enumerate() {
                let t = i as f32 / RATE as f32;
                *s = (TAU * (380. * t + 570. * t * t)).sin() * (t * TAU / (2. * n)).sin().powi(2) * 0.141;
            }
        }
        Click => tone(&mut a, 0., 1340., 0.038, 0.12),
        Order => {
            tone(&mut a, 0., 692., 0.114, 0.17);
            tone(&mut a, 0.032, 1108., 0.096, 0.13)
        }
        Reject => {
            tone(&mut a, 0., 398., 0.21, 0.2);
            tone(&mut a, 0.092, 280., 0.215, 0.16)
        }
        Ready | Arrival => {
            let f = if cue == Ready { 554.36 } else { 369.99 };
            tone(&mut a, 0., f, 0.31, 0.18);
            tone(&mut a, 0.081, f * 1.5, 0.333, 0.17);
            if cue == Ready {
                tone(&mut a, 0.148, f * 2., 0.3, 0.15)
            }
        }
        Alert => {
            for at in [0., 0.15, 0.3] {
                tone(&mut a, at, 690., 0.173, 0.174);
                tone(&mut a, at, 517.5, 0.19, 0.16);
            }
        }
        Success | Defeat => {
            let chord = if cue == Success {
                [220., 329.63, 440., 554.37, 659.26]
            } else {
                [246.94, 220., 164.81, 146.83, 123.47]
            };
            for (i, note) in chord.into_iter().enumerate() {
                tone(&mut a, 0.14 * i as f32, note, 1.58, 0.145)
            }
        }
        _ => unreachable!("recorded effect missing"),
    }
    a
}

struct Voice {
    which: usize,
    pos: usize,
    level: [f32; 2],
}
struct Mix {
    rx: Receiver<Message>,
    cues: [Vec<f32>; CUES.len()],
    bed: Bed,
    film: Foley,
    clock: usize,
    fx: f32,
    music: f32,
    target: [f32; 2],
    voices: Vec<Voice>,
    other: Option<f32>,
}
impl Mix {
    fn new(rx: Receiver<Message>) -> Self {
        Self {
            rx,
            cues: CUES.map(cue_sound),
            bed: Bed::default(),
            film: Foley::default(),
            clock: 0,
            fx: 0.,
            music: 0.,
            target: [0.; 2],
            voices: Vec::with_capacity(POLYPHONY),
            other: None,
        }
    }
    fn receive(&mut self) {
        for msg in self.rx.try_iter().take(64) {
            match msg {
                Message::Film(clock) => self.film.sync(clock),
                Message::Field(mood, drives) => self.bed.sync(mood, drives),
                Message::Levels(v) => {
                    if !v.battle {
                        self.bed.sync(Mood::Explore, Ambience::default());
                    }
                    self.target = [
                        v.fx as f32 * 0.01,
                        v.music as f32 * if v.battle { 0.008 } else { 0.01 },
                    ];
                }
                Message::Cue(t) => {
                    let x = (1. - t.pan * 0.82) * 0.5;
                    // Close groups of identical shots sound like a salvo. Avoid
                    // phase stacking and leave headroom for interface signals.
                    if let Some(active) = self
                        .voices
                        .iter_mut()
                        .find(|v| v.which == t.sample && v.pos < SECOND / 30)
                    {
                        active.level[0] = active.level[0].max(x.sqrt() * t.level);
                        active.level[1] = active.level[1].max((1. - x).sqrt() * t.level);
                        continue;
                    }
                    if self.voices.len() == POLYPHONY {
                        if t.sample >= Cue::Light as usize {
                            continue;
                        }
                        if let Some(i) = self.voices.iter().position(|v| v.which >= Cue::Light as usize) {
                            self.voices.swap_remove(i);
                        } else {
                            continue;
                        }
                    }
                    self.voices.push(Voice {
                        which: t.sample,
                        pos: 0,
                        level: [x.sqrt() * t.level, (1. - x).sqrt() * t.level],
                    })
                }
            }
        }
    }
}
impl Iterator for Mix {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if let Some(y) = self.other.take() {
            return Some(y);
        }
        if self.clock & 127 == 0 {
            self.receive()
        }
        self.fx += (self.target[0] - self.fx) * 0.004;
        self.music += (self.target[1] - self.music) * 0.0007;
        if self.fx < 0.000001 && self.target[0] == 0. {
            self.fx = 0.;
        }
        if self.music < 0.000001 && self.target[1] == 0. {
            self.music = 0.;
        }
        let [left, right] = self.film.sample();
        let music = self.music * (1. - self.film.gain * 0.93);
        let [mut a, mut b] = self.bed.render(music, self.fx);
        a += left * self.fx;
        b += right * self.fx;
        self.clock = self.clock.wrapping_add(1);
        self.voices.retain_mut(|v| {
            let wave = &self.cues[v.which];
            let y = wave[v.pos] * self.fx;
            v.pos += 1;
            a += y * v.level[0];
            b += y * v.level[1];
            v.pos < wave.len()
        });
        let soft = |x: f32| x / (1. + x.abs());
        self.other = Some(soft(b));
        Some(soft(a))
    }
}
impl Source for Mix {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).unwrap()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn studio_pcm_fades_on_exit_and_repeats_without_drift() {
        let mut f = Foley::default();
        assert_eq!(f.sample(), [0., 0.]);
        f.sync(Some((Instant::now(), true)));
        f.cursor = STUDIO_SAMPLES - 1;
        f.sample();
        assert_eq!(f.cursor, 0);
        let peak = (0..SECOND).map(|_| f.sample()[0].abs()).fold(0., f32::max);
        assert!(peak > 0.1 && peak < 1.);
        f.sync(None);
        for _ in 0..SECOND {
            f.sample();
        }
        assert_eq!(f.sample(), [0., 0.]);
        f.sync(Some((Instant::now(), false)));
        assert!(f.level < 0.3);
    }
    #[test]
    fn studio_respects_effects_mute() {
        let (tx, rx) = bounded(8);
        let mut sound = Mix::new(rx);
        tx.send(Message::Film(Some((Instant::now(), true)))).unwrap();
        assert!(sound.by_ref().take(4000).all(|x| x == 0.));
        tx.send(Message::Levels(Levels {
            fx: 100,
            ..Levels::default()
        }))
        .unwrap();
        assert!(sound.by_ref().take(SECOND).any(|x| x.abs() > 0.05));
        tx.send(Message::Levels(Levels::default())).unwrap();
        assert!(sound.skip(SECOND).take(1000).all(|x| x.abs() < 0.0001));
    }
    #[test]
    fn cues_are_bounded_and_stereo_mute_stops_the_music() {
        let (tx, rx) = bounded(64);
        let mut sound = Mix::new(rx);
        assert!(sound.by_ref().take(540).all(|x| x == 0.));
        for v in &sound.cues {
            assert!(v.iter().all(|x| x.is_finite()));
            assert!(v.iter().any(|x| x.abs() > 0.05));
        }
        let levels = Levels {
            fx: 100,
            music: 0,
            battle: false,
        };
        tx.send(Message::Levels(levels)).unwrap();
        for cue in CUES {
            tx.send(Message::Cue(Trigger {
                sample: cue as usize,
                level: 1.,
                pan: 1.,
            }))
            .unwrap();
        }
        let samples = sound.by_ref().take(SECOND * 6).collect::<Vec<_>>();
        let mut energy = [0.; 2];
        for (i, s) in samples.iter().enumerate() {
            assert!(s.abs() < 1.);
            energy[i & 1] += s * s;
        }
        assert!(energy[0] > 0. && energy[1] > energy[0] * 2.);
        tx.send(Message::Levels(Levels { music: 100, ..levels })).unwrap();
        assert!(sound.by_ref().take(SECOND * 2).any(|x| x.abs() > 0.02));
        tx.send(Message::Levels(Default::default())).unwrap();
        assert!(sound.skip(SECOND * 2).take(1000).all(|x| x.abs() < 0.0001));
    }
}
