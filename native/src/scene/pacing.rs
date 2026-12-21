//! Playback timing only. A complete observation is timestamped by the pipe
//! reader, before the UI can spend a variable part of a frame elsewhere.
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) struct Segment {
    received: Instant,
    nominal: Instant,
    deviation: Duration,
    period: Duration,
    begin: f32,
    end: Instant,
}

impl Segment {
    pub(super) fn next(last: Option<Self>, received: Instant, period: Duration, fps: u16) -> Self {
        let fresh = || Self {
            received,
            nominal: received,
            deviation: Duration::ZERO,
            period,
            begin: 0.,
            end: received + period,
        };
        let Some(old) = last.filter(|p| p.period == period && p.received <= received) else {
            return fresh();
        };
        let expected = old.nominal + period;
        let error = if received > expected {
            received - expected
        } else {
            expected - received
        };
        // A stall, a batch of catch-up messages or a speed change should
        // resynchronise immediately instead of replaying the interruption.
        if error > period / 2 {
            return fresh();
        }
        let nominal = if received > expected {
            expected + error / 12
        } else {
            expected - error / 12
        };
        let deviation = (old.deviation * 7 + error) / 8;
        // Hold only the measured jitter, at most 35% of a display frame
        // or 1/14 of a simulation batch. Perfect spacing needs no reserve.
        let budget = Duration::from_micros(350_000 / u64::from(fps.max(1)));
        let reserve = (deviation * 2).min(period / 14).min(budget);
        Self {
            received,
            nominal,
            deviation,
            period,
            begin: (old.fraction(received) - 1.).max(-1.),
            end: nominal + period + reserve,
        }
    }

    // Relative to the two most recent observations. A negative fraction
    // finishes the preceding segment as a new observation arrives early.
    pub(super) fn fraction(&self, now: Instant) -> f32 {
        if now >= self.end {
            return 1.;
        }
        let phase = now.saturating_duration_since(self.received).as_secs_f32()
            / (self.end - self.received).as_secs_f32();
        self.begin + (1. - self.begin) * phase
    }

    pub(super) fn needs_previous(&self) -> bool {
        self.begin < 0.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PERIOD: Duration = Duration::from_millis(100);

    #[test]
    fn exact_timing_needs_no_buffer_and_a_long_gap_never_extrapolates() {
        let start = Instant::now();
        let a = Segment::next(None, start, PERIOD, 60);
        let b = Segment::next(Some(a), start + PERIOD, PERIOD, 60);
        assert_eq!(b.fraction(start + PERIOD), 0.);
        assert_eq!(b.fraction(start + PERIOD + PERIOD / 2), 0.5);
        assert_eq!(b.fraction(start + PERIOD * 20), 1.);
        let at = start + PERIOD * 40;
        let c = Segment::next(Some(b), at, PERIOD, 60);
        assert_eq!(c.fraction(at), 0.);
        assert_eq!(c.fraction(at + PERIOD), 1.);
        // At 8x, a batch must still take 12.5 ms.
        let rate = PERIOD / 8;
        let d = Segment::next(Some(c), at + rate, rate, 60);
        assert_eq!(d.fraction(at + rate), 0.);
        assert_eq!(d.fraction(at + rate * 2), 1.);
    }

    #[test]
    fn early_and_late_arrivals_join_without_rewinding() {
        let mut at = Instant::now();
        let mut track = Segment::next(None, at, PERIOD, 60);
        for ms in [81, 117, 84, 105, 94, 120, 110, 97] {
            at += Duration::from_millis(ms);
            let fresh = Segment::next(Some(track), at, PERIOD, 60);
            assert!((fresh.fraction(at) + 1. - track.fraction(at)).abs() < 0.0001);
            assert!(fresh.fraction(at + PERIOD / 3) > fresh.fraction(at));
            assert_eq!(fresh.fraction(at + PERIOD * 2), 1.);
            track = fresh;
        }
    }

    // Display a point moving at constant speed. Reuse actual pipe timestamps
    // and vary the phase of a fixed display refresh. No GPU or game is run.
    fn trial(arrivals: &[Duration], hz: u16) -> (f64, f64, f64) {
        let start = Instant::now();
        let mut old_error = 0.;
        let mut new_error = 0.;
        let mut lead_ms = 0.;
        let mut samples = 0;
        for phase in 0..8 {
            let mut segment = None;
            let mut i = 0;
            let mut read = start;
            let mut prev = (0., 0.);
            for frame in 0.. {
                let elapsed =
                    Duration::from_secs_f64((frame as f64 + (phase as f64 + 0.5) / 8.) / f64::from(hz));
                if elapsed >= *arrivals.last().unwrap() {
                    break;
                }
                let at = start + elapsed;
                while arrivals[i + 1] <= elapsed {
                    i += 1;
                    read = at;
                    segment = Some(Segment::next(segment, start + arrivals[i], PERIOD, hz));
                }
                let Some(step) = segment else {
                    continue;
                };
                let base = (i - 1) as f64;
                let old = base + (at - read).div_duration_f64(PERIOD).min(1.);
                let new = base + f64::from(step.fraction(at));
                assert!(new + 1e-6 >= prev.1 && new <= base + 1.);
                if i > 10 {
                    let scale = PERIOD.as_secs_f64() * f64::from(hz);
                    old_error += ((old - prev.0) * scale - 1.).powi(2);
                    new_error += ((new - prev.1) * scale - 1.).powi(2);
                    lead_ms += (new - old) * 100.;
                    samples += 1;
                }
                prev = (old, new);
            }
        }
        let rms = |e: f64| (e / samples as f64).sqrt() * 100.;
        (rms(old_error), rms(new_error), lead_ms / samples as f64)
    }

    #[test]
    fn recorded_arrivals_at_several_refresh_rates() {
        let trace = include_str!("../../../docs/play/intervals.csv");
        let arrivals: Vec<_> = trace
            .lines()
            .skip(1)
            .enumerate()
            .map(|(i, row)| {
                let mut columns = row.split(',');
                assert_eq!(columns.next().unwrap().parse::<usize>().unwrap(), i * 6);
                Duration::from_nanos(columns.next().unwrap().parse().unwrap())
            })
            .collect();
        assert_eq!(arrivals.len(), 401);
        assert!(arrivals.windows(2).all(|a| a[1] > a[0]));
        for hz in [24, 30, 60, 90, 120, 144, 240] {
            let (before, after, lead) = trial(&arrivals, hz);
            println!("display {hz} Hz, step RMS {before:.2}% -> {after:.2}%, mean lead {lead:.2}ms");
            assert!(after < before / 2. && lead > -0.5);
        }
    }
}
