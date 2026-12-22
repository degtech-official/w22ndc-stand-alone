//! The mixer only receives cues derived from the local observation.
//! Its sample clock never drives input, simulation or replay.
use crate::profile::Profile;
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
        [pos, pos + 2]
            .map(|i| i16::from_le_bytes([STUDIO[i], STUDIO[i + 1]]) as f32 * (self.gain / 32768.))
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
    Gun,
    Impact,
    Explosion,
    Success,
    Defeat,
    Extend,
    Retract,
    Latch,
    Secure,
}
const CUES: [Cue; 15] = [
    Cue::Click,
    Cue::Order,
    Cue::Reject,
    Cue::Arrival,
    Cue::Ready,
    Cue::Alert,
    Cue::Gun,
    Cue::Impact,
    Cue::Explosion,
    Cue::Success,
    Cue::Defeat,
    Cue::Extend,
    Cue::Retract,
    Cue::Latch,
    Cue::Secure,
];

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
}

pub struct Audio {
    tx: Option<Sender<Message>>,
    levels: Levels,
    film: Projection,
    stop: Option<Sender<()>>,
}
impl Audio {
    pub fn new(active: bool) -> Self {
        let mut this = Self {
            tx: None,
            levels: Levels::default(),
            film: None,
            stop: None,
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
        self.set_levels(levels);
    }
    pub fn suspend(&mut self) {
        self.film(None);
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
// Short hydraulic strokes and mechanical contacts. Render once on
// the audio worker. The game loop only sends a cue, level and position.
fn mechanism(out: &mut [f32], cue: Cue) {
    let (begin, end, pitch, gain) = match cue {
        Cue::Latch => (0.033, 0.598, 132., 0.105),
        Cue::Extend => (0., 0.378, 207., 0.089),
        Cue::Retract => (0., 0.39, 178., 0.089),
        _ => (0.176, 0.557, 252., 0.048),
    };
    let (mut random, mut low, mut mid, mut phase) = (0x7754a210u32, 0f32, 0f32, 0f32);
    for (i, sample) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE as f32;
        let x = ((t - begin) / (end - begin)).clamp(0., 1.);
        let speed = (x * std::f32::consts::PI).sin().max(0.);
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        let hiss = random as i32 as f32 / 2147483648.;
        mid += 0.368 * (hiss - mid);
        low += 0.056 * (mid - low);
        phase += TAU * pitch * (0.62 + speed * 0.68) / RATE as f32;
        let servo = 0.32 * phase.sin() + 0.079 * (phase * 3.23).sin();
        let slide = (mid - low) * (0.94 + 0.274 * (phase * 0.131).sin()) + low;
        *sample = gain * speed * (servo + slide);
    }
    let contacts: &[(f32, f32, f32)] = match cue {
        Cue::Latch => &[
            (0.115, 93., 0.103),
            (0.354, 137., 0.092),
            (0.415, 85., 0.218),
            (0.63, 167., 0.138),
            (0.681, 118., 0.235),
        ],
        Cue::Extend => &[
            (0.007, 147., 0.116),
            (0.236, 114., 0.14),
            (0.381, 166., 0.134),
            (0.399, 290., 0.069),
        ],
        Cue::Retract => &[
            (0.014, 272., 0.087),
            (0.082, 176., 0.108),
            (0.369, 121., 0.163),
        ],
        _ => &[(0.646, 279., 0.084), (0.689, 160., 0.121)],
    };
    for &(at, f, g) in contacts {
        tone(out, at, f, 0.112, g);
        tone(out, at + 0.002, f * 3.671, 0.045, g * 0.67);
        tone(out, at + 0.009, f * 6.834, 0.083, g * 0.243);
        tone(out, at + 0.007, 56., 0.165, g * 0.59);
    }
}

fn cue_sound(cue: Cue) -> Vec<f32> {
    use Cue::*;
    let n = match cue {
        Click => 0.045,
        Order => 0.14,
        Gun => 0.43,
        Impact => 0.31,
        Explosion => 1.15,
        Latch | Secure => 0.862,
        Extend | Retract => 0.584,
        Success | Defeat => 2.22,
        Alert => 0.70,
        _ => 0.49,
    };
    let mut a = vec![0.; (n * RATE as f32) as usize];
    match cue {
        Latch | Extend | Retract | Secure => mechanism(&mut a, cue),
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
        Gun | Impact | Explosion => {
            let (f, noise, attack) = match cue {
                Gun => (69., 0.53, 0.082),
                Impact => (153., 0.49, 0.108),
                _ => (41., 0.80, 0.37),
            };
            let (mut brown, mut low, mut prev, mut x) = (0., 0., 0., 0x716622u32);
            for (i, y) in a.iter_mut().enumerate() {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                let white = x as i32 as f32 / 2147483648.;
                brown += (white - brown) * 0.313;
                low += (brown - low) * 0.128;
                let t = i as f32 / RATE as f32;
                let blast = (1. - t / n).powi(3);
                let high = (1. - t / attack).max(0.).powi(2);
                let phase = TAU * f * (t + 0.030 * (1. - (-43. * t).exp()));
                *y = ((white - prev) * 0.245 * high
                    + (brown * 1.5 * high + low * 1.98 * blast) * noise
                    + 0.273 * phase.sin() * blast)
                    * (t * 1900.).min(1.);
                prev = white
            }
        }
    }
    a
}

// A quiet original eight-bar phrase. Short pulses sit above slowly changing
// held notes. Notes cross the wrap boundary so there is no seam or fade-out.
fn score() -> Vec<f32> {
    let bar = SECOND * 3;
    let mut out = vec![0.; bar * 8];
    let chords = [
        [38, 45, 57, 60, 64, 69],
        [38, 50, 53, 60, 64, 67],
        [34, 41, 53, 57, 60, 65],
        [34, 46, 53, 57, 62, 69],
        [41, 48, 53, 60, 64, 69],
        [41, 48, 55, 60, 65, 72],
        [36, 43, 55, 60, 62, 67],
        [36, 43, 52, 55, 62, 69],
    ];
    let hz = |n: i32| 440. * 2f32.powf((n - 69) as f32 / 12.);
    for (measure, notes) in chords.into_iter().enumerate() {
        let first = measure * bar;
        for (voice, note) in notes[..4].iter().enumerate() {
            let freq = hz(*note);
            let duration = bar * 3 / 2;
            let gain = [0.060, 0.041, 0.032, 0.028][voice];
            for i in 0..duration {
                let t = i as f32 / duration as f32;
                let a = TAU * freq * i as f32 / RATE as f32;
                let env = (std::f32::consts::PI * t).sin();
                let index = (first + i) % out.len();
                out[index] += gain * env * env * (a.sin() + 0.26 * (a * 2.0021).sin());
            }
        }
        for (j, &voice) in [2, 3, 5, 4, 3].iter().enumerate() {
            let at = [0, 3, 6, 9, 14][j] * bar / 16;
            let mut line = vec![0.; SECOND * 2];
            let f = hz(notes[voice]) * if j == 1 && measure % 2 == 1 { 2. } else { 1. };
            tone(&mut line, 0., f, 0.937, 0.049);
            tone(&mut line, 0.5625, f, 1.4, 0.023);
            for (i, v) in line.into_iter().enumerate() {
                let n = (first + at + i) % out.len();
                out[n] += v;
            }
        }
    }
    out
}

struct Voice {
    which: usize,
    pos: usize,
    level: [f32; 2],
}
struct Mix {
    rx: Receiver<Message>,
    cues: [Vec<f32>; CUES.len()],
    pad: Vec<f32>,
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
            pad: score(),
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
                Message::Levels(v) => {
                    self.target = [
                        v.fx as f32 * 0.01,
                        v.music as f32 * if v.battle { 0.0055 } else { 0.01 },
                    ];
                }
                Message::Cue(t) => {
                    let x = (1. - t.pan * 0.82) * 0.5;
                    if self.voices.len() == POLYPHONY {
                        self.voices.swap_remove(0);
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
        let [left, right] = self.film.sample();
        let music = self.music * (1. - self.film.gain * 0.93);
        let mut a = music * self.pad[self.clock] + left * self.fx;
        let mut b = music * self.pad[(self.clock + 327) % self.pad.len()] + right * self.fx;
        self.clock = (self.clock + 1) % self.pad.len();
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
        tx.send(Message::Film(Some((Instant::now(), true))))
            .unwrap();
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
        tx.send(Message::Levels(Levels {
            music: 100,
            ..levels
        }))
        .unwrap();
        assert!(sound.by_ref().take(SECOND * 2).any(|x| x.abs() > 0.02));
        tx.send(Message::Levels(Default::default())).unwrap();
        assert!(sound.skip(SECOND * 2).take(1000).all(|x| x.abs() < 0.0001));
    }
}
