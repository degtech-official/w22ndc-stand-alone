//! Adaptive rendering is deliberately outside the deterministic engine.
//! Only the time spent drawing player-visible frames enters this controller.
use crate::profile::Quality;
use std::time::Duration;

// The swap chain is synchronised to the monitor. Do not classify a 60 Hz
// screen as an overloaded GPU just because the user set a higher ceiling.
pub fn display_limit(cap: u16, rate_millihertz: Option<u32>) -> u16 {
    rate_millihertz
        .filter(|hz| (23_000..=1_000_000).contains(hz))
        .map_or(cap, |hz| cap.min(((hz + 500) / 1000) as u16))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Path {
    Balanced,
    Processor,
    Graphics,
    Economy,
}
impl Path {
    pub fn short(self) -> &'static str {
        match self {
            Self::Processor => "Больше работы на ЦП",
            Self::Graphics => "Больше работы на видеокарте",
            Self::Balanced => "Равномерная нагрузка",
            Self::Economy => "Экономия ресурсов",
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub quality: Quality,
    pub path: Path,
}

fn at(step: u8) -> Quality {
    let mut q = Quality::level(match step {
        0..=3 => 0,
        4..=5 => 1,
        _ => 2,
    });
    // Step 3 enables more surface samples and lighting. Keep the 80% target
    // until those costs are measured before increasing pixel count as well.
    q.scale = [50, 65, 80, 80, 90, 100, 95, 100, 100][step as usize];
    if step == 3 {
        q.materials = 1;
        q.lights = 1;
    }
    if step == 4 {
        q.shadows = 0;
        q.effects = 0
    }
    if step == 6 {
        q.shadows = 1;
        q.effects = 1;
        q.lights = 1
    }
    if step == 7 {
        q.shadows = 1
    }
    q
}

#[derive(Default)]
struct Times {
    count: usize,
    frames: [f32; 32],
}
impl Times {
    fn push(&mut self, ms: f32) {
        if ms.is_finite() && ms > 0. {
            self.frames[self.count % self.frames.len()] = ms;
            self.count += 1
        }
    }
    fn p75(&mut self) -> Option<f32> {
        if self.count == 0 {
            return None;
        }
        let n = self.count.min(self.frames.len());
        let index = (n - 1) * 3 / 4;
        let (_, v, _) = self.frames[..n].select_nth_unstable_by(index, f32::total_cmp);
        Some(*v)
    }
}
#[derive(Default)]
struct Samples {
    cpu: Times,
    gpu: Times,
    interval: Times,
    span: f32,
}
pub struct Adaptive {
    path: Path,
    step: u8,
    auto: bool,
    target: u16,
    samples: Samples,
    ignore: u8,
    spare: u8,
    busy: u8,
    cooldown: u8,
    recent_up: u8,
    last_change: u8,
    pub cpu_ms: f32,
    pub gpu_ms: Option<f32>,
}
impl Adaptive {
    pub fn new(start: Quality, auto: bool, target: u16) -> Self {
        Self {
            path: Path::Balanced,
            step: match start.models {
                0 => 2,
                1 => 5,
                _ => 8,
            },
            auto,
            target,
            samples: Samples::default(),
            ignore: 12,
            spare: 0,
            busy: 0,
            cooldown: 0,
            recent_up: 0,
            last_change: 0,
            cpu_ms: 0.,
            gpu_ms: None,
        }
    }
    pub fn plan(&self, manual: Quality) -> Plan {
        let mut q = if self.auto { at(self.step) } else { manual };
        if self.auto && self.path == Path::Graphics {
            // A CPU limited scene can keep sharp materials and a high output
            // resolution even if it needs fewer independently animated parts.
            if self.step >= 3 {
                q.models = q.models.max(1)
            }
            q.materials = q.materials.max(1);
            q.lights = q.lights.max(1);
            q.scale = q.scale.max(90);
        }
        q.distance = manual.distance;
        Plan {
            quality: q,
            path: self.path,
        }
    }
    pub fn reset_if_changed(&mut self, start: Quality, auto: bool, target: u16) {
        if self.auto != auto || self.target != target {
            *self = Self::new(start, auto, target)
        }
    }
    pub fn pause_sampling(&mut self) {
        self.samples = Default::default();
        self.ignore = 8;
    }
    pub fn observe(&mut self, cpu: Duration, gpu_ms: Option<f32>, interval: Duration, loading: bool) {
        let dt = interval.as_secs_f32();
        // Don't learn from shader compilation, resize, level loading, sleeping
        // windows or the clock discontinuity when returning from the menu.
        if dt <= 0. || dt > 1.8 || loading {
            self.pause_sampling();
            return;
        }
        if self.ignore > 0 {
            // A starved adapter may be returning only 2–3 frames a second.
            // Avoid adding multi-second delays before the first reduction.
            self.ignore = self.ignore.saturating_sub(if dt > 0.1 { 4 } else { 1 });
            return;
        }
        let w = &mut self.samples;
        w.span += dt;
        w.cpu.push(cpu.as_secs_f32() * 1000.);
        w.interval.push(dt * 1000.);
        if let Some(ms) = gpu_ms.filter(|ms| *ms < 500.) {
            w.gpu.push(ms)
        }
        if w.span < 0.92 || w.cpu.count < 5 {
            return;
        }
        let cpu = w.cpu.p75().unwrap_or_default();
        let gpu = w.gpu.p75();
        let actual = w.interval.p75().unwrap_or_default();
        self.samples = Default::default();
        self.rebalance(cpu, gpu, actual)
    }

    fn rebalance(&mut self, cpu: f32, gpu: Option<f32>, actual: f32) {
        self.cpu_ms = cpu;
        self.gpu_ms = gpu;
        let budget = 1000. / self.target.max(1) as f32;
        // Presentation throttling by the monitor is not GPU time. Only use
        // presentation misses as a conservative fallback on older adapters.
        let c = cpu / budget;
        let g = gpu.map_or_else(
            || {
                let period = actual / budget;
                if period > 1.17 && c < 0.78 {
                    period.min(1.33)
                } else {
                    0.51
                }
            },
            |ms| ms / budget,
        );
        // CPU and GPU usually overlap. On adapters with serial submission,
        // two moderate loads can still miss the frame deadline persistently.
        // Count that as pressure only with independent evidence from both clocks.
        let peak = c.max(g);
        let serial = gpu.is_some() && actual > 1.18 * budget && c + g > 1.12 && peak > 0.63;
        let load = if serial { peak.max(0.94) } else { peak };
        self.cooldown = self.cooldown.saturating_sub(1);
        self.recent_up = self.recent_up.saturating_sub(1);
        self.last_change = self.last_change.saturating_sub(1);
        let path = if c > 0.80 && g > 0.80 {
            Path::Economy
        } else if c > 0.58 && c > 1.30 * g {
            Path::Graphics
        } else if g > 0.58 && g > 1.30 * c {
            Path::Processor
        } else if load < 0.43 || c.min(g) > load * 0.91 {
            Path::Balanced
        } else {
            self.path
        };
        if path != self.path && self.last_change == 0 {
            self.path = path;
            self.last_change = 4;
        }
        if !self.auto {
            return;
        }
        if actual > budget * 6. && gpu.is_some() && peak < 0.6 {
            self.spare = 0;
            self.busy = 0;
            return;
        }
        if load > 0.92 {
            self.spare = 0;
            self.busy = self.busy.saturating_add(1);
            if self.busy >= 2 || load > 1.37 {
                let drop = if load > 1.68 { 2 } else { 1 };
                self.step = self.step.saturating_sub(drop);
                self.cooldown = if self.recent_up > 0 { 24 } else { 6 };
                self.busy = 0;
            }
        } else if load < 0.68 && self.cooldown == 0 && self.step < 8 {
            self.busy = 0;
            self.spare += 1;
            if self.spare >= 4 {
                self.step += 1;
                self.spare = 0;
                self.recent_up = 7;
            }
        } else {
            self.busy = 0;
            self.spare = 0
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slow_display_without_timestamps_preserves_detail() {
        assert_eq!(display_limit(60, Some(144000)), 60);
        assert_eq!(display_limit(90, Some(59940)), 60);
        assert_eq!(display_limit(144, Some(29970)), 30);
        assert_eq!(display_limit(120, None), 120);
        assert_eq!(display_limit(60, Some(0)), 60);
        let mut a = Adaptive::new(Quality::level(1), true, display_limit(120, Some(59940)));
        for _ in 0..18 {
            a.rebalance(4., None, 16.7)
        }
        assert_eq!(a.step, 8);
        for _ in 0..15 {
            a.rebalance(6., None, 28.)
        }
        assert!(a.step < 3);
    }
    fn profile(cpu: f32, gpu: f32) -> Adaptive {
        let mut a = Adaptive::new(Quality::level(1), true, 60);
        for _ in 0..24 {
            a.rebalance(cpu, Some(gpu), 16.7)
        }
        a
    }
    #[test]
    fn four_loads_choose_different_paths() {
        let weak_gpu = profile(3., 21.);
        let weak_cpu = profile(21., 3.);
        let both = profile(25., 24.);
        let fast = profile(3., 3.);
        assert_eq!(weak_gpu.path, Path::Processor);
        assert!(weak_gpu.step < 3);
        assert_eq!(weak_cpu.path, Path::Graphics);
        assert!(weak_cpu.plan(Quality::default()).quality.materials >= 1);
        assert_eq!(both.path, Path::Economy);
        assert_eq!(both.step, 0);
        assert_eq!(fast.path, Path::Balanced);
        assert_eq!(fast.step, 8);
        assert_eq!(fast.plan(Quality::level(2)).quality, Quality::level(2));
    }
    #[test]
    fn one_slow_frame_and_menu_time_do_not_lower_quality() {
        let mut a = Adaptive::new(Quality::level(2), true, 60);
        for i in 0..500 {
            a.observe(
                Duration::from_millis(if i % 20 == 0 { 59 } else { 5 }),
                Some(7.),
                Duration::from_millis(17),
                false,
            );
        }
        a.observe(
            Duration::from_millis(400),
            Some(59.),
            Duration::from_secs(2),
            false,
        );
        for _ in 0..100 {
            a.observe(
                Duration::from_millis(33),
                Some(55.),
                Duration::from_millis(55),
                true,
            )
        }
        assert_eq!(a.step, 8);
        for _ in 0..5 {
            a.rebalance(4., Some(6.), 33.34)
        }
        assert_eq!(a.step, 8);
    }
    #[test]
    fn resize_discards_incomplete_samples_and_restore_stalls() {
        let q = Quality::level(2);
        let mut a = Adaptive::new(q, true, 60);
        let before = a.plan(q);
        for _ in 0..15 {
            for _ in 0..20 {
                a.observe(
                    Duration::from_millis(32),
                    Some(43.),
                    Duration::from_millis(44),
                    false,
                );
            }
            a.pause_sampling();
            assert_eq!(a.samples.cpu.count, 0);
            assert_eq!(a.samples.gpu.count, 0);
            a.observe(Duration::from_secs(1), Some(276.), Duration::from_secs(1), false);
            assert_eq!(a.samples.cpu.count, 0);
        }
        let after = a.plan(q);
        assert_eq!(after.path, before.path);
        assert_eq!(after.quality, before.quality);
    }

    #[test]
    fn account_for_overlapping_and_serial_frames_without_treating_the_monitor_as_a_load() {
        let mut serial = Adaptive::new(Quality::level(1), true, 60);
        let mut parallel = Adaptive::new(Quality::level(1), true, 60);
        let mut hidden = Adaptive::new(Quality::level(1), true, 60);
        for _ in 0..5 {
            serial.rebalance(11., Some(10.), 22.);
            parallel.rebalance(11., Some(10.), 16.7);
            hidden.rebalance(2., Some(4.), 500.);
        }
        assert!(serial.step < 5);
        assert!(parallel.step >= 5);
        assert_eq!(hidden.step, 5);
    }
    #[test]
    fn auto_measures_the_cost_of_new_materials_before_adding_pixels() {
        let start = Quality::level(0);
        let mut a = Adaptive::new(start, true, 60);
        for _ in 0..4 {
            a.rebalance(3., Some(5.6), 16.7)
        }
        let better = a.plan(start).quality;
        assert!(better.materials > start.materials && better.lights > start.lights);
        assert_eq!(better.scale, start.scale);
        // This card can afford better lighting at 80%, but not at 95%.
        for _ in 0..60 {
            a.rebalance(3., Some(13.5), 16.7);
            assert_eq!(a.plan(start).quality, better);
        }
        for _ in 0..4 {
            a.rebalance(3., Some(6.), 16.7)
        }
        assert!(a.plan(start).quality.scale > start.scale);
    }
    #[test]
    fn manual_graphics_stay_exact_and_failed_promotion_has_a_cooldown() {
        let mut a = Adaptive::new(Quality::level(2), false, 60);
        for _ in 0..15 {
            a.rebalance(32., Some(39.), 57.)
        }
        assert_eq!(a.plan(Quality::level(2)).quality, Quality::level(2));
        a.reset_if_changed(Quality::level(0), true, 60);
        for _ in 0..4 {
            a.rebalance(2., Some(3.), 16.7)
        }
        assert_eq!(a.step, 3);
        for _ in 0..2 {
            a.rebalance(9., Some(17.), 18.)
        }
        assert_eq!(a.step, 2);
        for _ in 0..20 {
            a.rebalance(2., Some(3.), 16.7)
        }
        assert_eq!(a.step, 2);
    }
}
