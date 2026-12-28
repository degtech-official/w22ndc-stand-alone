//! Adaptive playback of the original stereo score and close-up drive loops.
//! All clocks here count 24 kHz samples. Only observations can raise the score.
use super::SECOND;

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Mood {
    #[default]
    Explore,
    Contact,
    Fight,
    Assault,
}

#[derive(Default)]
pub(super) struct Director {
    mood: Mood,
    last: i64,
    hold: i64,
}

impl Director {
    pub fn pick(&mut self, now: i64, requested: Mood) -> Mood {
        if now < self.last || now >= self.hold || requested >= self.mood {
            self.mood = requested;
            self.hold = now
                + match requested {
                    Mood::Explore => 0,
                    Mood::Contact => 8 * 60,
                    Mood::Fight => 14 * 60,
                    Mood::Assault => 21 * 60,
                };
        }
        self.last = now;
        self.mood
    }
}

const MUSIC: [&[u8]; 4] = [
    include_bytes!("../../sound/score/foundry.bin"),
    include_bytes!("../../sound/score/relay.bin"),
    include_bytes!("../../sound/score/siege.bin"),
    include_bytes!("../../sound/score/last-line.bin"),
];
const WIND: &[u8] = include_bytes!("../../sound/field/range.bin");
const DRIVES: [&[u8]; 4] = [
    include_bytes!("../../sound/field/track.bin"),
    include_bytes!("../../sound/field/turbine.bin"),
    include_bytes!("../../sound/field/feet.bin"),
    include_bytes!("../../sound/field/generator.bin"),
];

#[derive(Default, Clone, Copy)]
pub struct Ambience {
    stereo: [[f32; 2]; 4],
    wind: f32,
}
#[derive(Clone, Copy)]
pub enum Machine {
    Track,
    Turbine,
    Spider,
    Factory,
}
impl Ambience {
    pub fn field(&mut self, gain: f32) {
        self.wind = gain.clamp(0., 1.);
    }
    /// Keep a single stereo bed per drive type. A group never multiplies loudness.
    pub fn add(&mut self, slot: Machine, level: f32, pan: f32) {
        let p = pan.clamp(-1., 1.) * 0.81;
        for (v, w) in self.stereo[slot as usize].iter_mut().zip([1. - p, 1. + p]) {
            *v = v.max((w * 0.5).sqrt() * level.clamp(0., 1.));
        }
    }
}

pub(super) struct Bed {
    pub mood: Mood,
    cursors: [usize; 4],
    power: [f32; 4],
    machines: Ambience,
    gains: Ambience,
    stale: usize,
    wind: usize,
    drives: [usize; 4],
}
impl Default for Bed {
    fn default() -> Self {
        Self {
            mood: Mood::Explore,
            cursors: [0; 4],
            power: [1., 0., 0., 0.],
            machines: Ambience::default(),
            gains: Ambience::default(),
            stale: 0,
            wind: 0,
            drives: [0; 4],
        }
    }
}

fn pcm(data: &[u8], i: usize) -> f32 {
    i16::from_le_bytes([data[i], data[i + 1]]) as f32 * (1. / 32768.)
}

impl Bed {
    pub fn sync(&mut self, mood: Mood, drives: Ambience) {
        self.mood = mood;
        self.machines = drives;
        self.stale = SECOND * 2 / 5;
    }
    pub fn render(&mut self, music: f32, fx: f32) -> [f32; 2] {
        let mut frame = [0.; 2];
        for (i, song) in MUSIC.iter().enumerate() {
            let aimed = usize::from(i == self.mood as usize) as f32;
            let power = &mut self.power[i];
            if aimed == 0. && *power == 0. {
                continue;
            }
            // Crossfade in power, rather than restarting a track on every salvo.
            let step = 1. / (SECOND as f32 * 3.2);
            *power += (aimed - *power).clamp(-step, step);
            let scale = power.sqrt() * music;
            let head = &mut self.cursors[i];
            frame[0] += pcm(song, *head) * scale;
            frame[1] += pcm(song, *head + 2) * scale;
            *head += 4;
            if *head == song.len() {
                *head = 0;
            }
        }
        if self.stale > 0 {
            self.stale -= 1;
            if self.stale == 0 {
                self.machines = Ambience::default();
            }
        }
        let breeze = &mut self.gains.wind;
        if self.machines.wind > 0. || *breeze > 0. {
            *breeze += (self.machines.wind - *breeze) * 0.00027;
            if self.machines.wind == 0. && *breeze < 0.00001 {
                *breeze = 0.;
            }
            frame[0] += pcm(WIND, self.wind) * fx * *breeze;
            frame[1] += pcm(WIND, self.wind + 2) * fx * *breeze;
            self.wind += 4;
            if self.wind == WIND.len() {
                self.wind = 0;
            }
        }
        for (i, wave) in DRIVES.iter().enumerate() {
            let gains = &mut self.gains.stereo[i];
            let to = self.machines.stereo[i];
            if *gains == [0.; 2] && to == [0.; 2] {
                continue;
            }
            let cursor = &mut self.drives[i];
            let sample = pcm(wave, *cursor) * fx * 0.59;
            *cursor += 2;
            if *cursor == wave.len() {
                *cursor = 0;
            }
            for c in 0..2 {
                gains[c] += (to[c] - gains[c]) * 0.00052;
                if gains[c] < 0.00001 && to[c] == 0. {
                    gains[c] = 0.;
                }
                frame[c] += gains[c] * sample;
            }
        }
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alerts_linger_but_do_not_follow_a_rewind() {
        let mut d = Director::default();
        assert_eq!(d.pick(4400, Mood::Assault), Mood::Assault);
        assert_eq!(d.pick(4600, Mood::Fight), Mood::Assault);
        assert_eq!(d.pick(5800, Mood::Contact), Mood::Contact);
        assert_eq!(d.pick(0, Mood::Explore), Mood::Explore);
    }
    #[test]
    fn seams_follow_the_track_and_a_paused_vehicle_fades_out() {
        let mut bed = Bed::default();
        for (i, m) in MUSIC.iter().enumerate() {
            assert_eq!(m.len() % 4, 0);
            assert!(m.len() / 4 > SECOND * 70);
            for c in [0, 2] {
                assert!((pcm(m, c) - pcm(m, m.len() - 4 + c)).abs() < 0.17);
            }
            bed.cursors[i] = m.len() - 4;
        }
        let mut motor = Ambience::default();
        motor.add(Machine::Track, 0.93, -1.);
        bed.sync(Mood::Fight, motor);
        let mut energy = [0.; 2];
        for _ in 0..(2 * SECOND) {
            let next = bed.render(0., 1.);
            energy[0] += next[0] * next[0];
            energy[1] += next[1] * next[1];
        }
        assert!(energy[0] > energy[1] * 3. && energy[1] > 0.);
        assert_eq!(bed.render(0., 1.), [0.; 2]);
    }
}
