//! Battery time estimate. The controller only reports its level in 10% steps, so MuteSense
//! times how long each step takes on this controller (while you play, and while it charges)
//! and keeps a running average. Until it has learned, it starts from typical DualSense
//! numbers: about 5 hours from full to empty, about 3 hours to charge.

use std::time::{Duration, Instant};

/// Typical minutes per 10% step, used until this controller's own timing is known.
pub const DEFAULT_DRAIN_MIN: f32 = 30.0;
pub const DEFAULT_CHARGE_MIN: f32 = 18.0;

/// A step outside these limits is noise (a flicker, or a gap while nothing was read).
const DRAIN_RANGE: (f32, f32) = (5.0, 120.0);
const CHARGE_RANGE: (f32, f32) = (3.0, 60.0);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Power {
    Draining,
    Charging,
    Full,
}

/// What a tap of the mute button shows.
#[derive(Clone, Copy, Debug)]
pub struct Estimate {
    pub pct: u8,
    pub power: Power,
    /// minutes left (draining) or until full (charging); 0 when full
    pub minutes: u32,
}

/// Learned minutes per 10% step, and how many steps each average is based on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rates {
    pub drain: f32,
    pub drain_n: u32,
    pub charge: f32,
    pub charge_n: u32,
}

impl Default for Rates {
    fn default() -> Self {
        Rates { drain: DEFAULT_DRAIN_MIN, drain_n: 0, charge: DEFAULT_CHARGE_MIN, charge_n: 0 }
    }
}

impl Rates {
    /// Adds one timed step. Returns false if it was thrown away as noise.
    pub fn learn(&mut self, power: Power, step: Duration) -> bool {
        let m = step.as_secs_f32() / 60.0;
        let (rate, n, range) = match power {
            Power::Draining => (&mut self.drain, &mut self.drain_n, DRAIN_RANGE),
            Power::Charging => (&mut self.charge, &mut self.charge_n, CHARGE_RANGE),
            Power::Full => return false,
        };
        if m < range.0 || m > range.1 {
            return false;
        }
        // the first real step counts a lot against the typical guess, later ones less
        let weight = match *n {
            0 => 0.6,
            1..=3 => 0.4,
            _ => 0.25,
        };
        *rate = *rate * (1.0 - weight) + m * weight;
        *n = n.saturating_add(1);
        true
    }
}

/// Follows one connection's battery readings.
#[derive(Default)]
pub struct Tracker {
    power: Option<Power>,
    /// lowest level seen while draining, highest while charging (ignores flicker back)
    edge: u8,
    /// when `edge` was reached, if MuteSense saw it happen
    since: Option<Instant>,
}

impl Tracker {
    /// A reading: `level` 0–10 as the controller reports it. Returns a finished step
    /// (which way, and how long it took) when one completes.
    pub fn observe(&mut self, level: u8, power: Power, now: Instant) -> Option<(Power, Duration)> {
        if self.power != Some(power) {
            // plugged in, unplugged, or the first reading: start over
            self.power = Some(power);
            self.edge = level;
            self.since = None;
            return None;
        }
        let moved = match power {
            Power::Draining => level < self.edge,
            Power::Charging => level > self.edge,
            Power::Full => false,
        };
        if !moved {
            return None;
        }
        // only a single step whose start was seen is a full, timed step
        let single = level.abs_diff(self.edge) == 1;
        let step = self.since.filter(|_| single).map(|t| (power, now.duration_since(t)));
        self.edge = level;
        self.since = Some(now);
        step
    }

    pub fn estimate(&self, pct: u8, rates: &Rates, now: Instant) -> Option<Estimate> {
        let power = self.power?;
        let rate = match power {
            Power::Draining => rates.drain,
            Power::Charging => rates.charge,
            Power::Full => return Some(Estimate { pct: 100, power, minutes: 0 }),
        };
        // what's left of the current step: known if its start was seen, else assume half
        let in_step = self.since.map(|t| now.duration_since(t).as_secs_f32() / 60.0);
        let partial = match in_step {
            Some(t) => (rate - t).max(rate * 0.2),
            None => rate * 0.5,
        };
        let whole_steps = match power {
            Power::Draining => self.edge as f32,
            _ => 9u8.saturating_sub(self.edge) as f32,
        };
        let minutes = (whole_steps * rate + partial).round() as u32;
        Some(Estimate { pct, power, minutes })
    }
}

/// "40 min", "1½ h", "3 h". Rounded, because the reading itself is only in 10% steps.
pub fn duration_text(minutes: u32) -> String {
    if minutes < 60 {
        let m = ((minutes + 2) / 5 * 5).max(5);
        return format!("{m} min");
    }
    let halves = (minutes as f32 / 30.0).round() as u32;
    let (h, half) = (halves / 2, halves % 2 == 1);
    if half {
        format!("{h}\u{BD} h")
    } else {
        format!("{h} h")
    }
}

/// Popup title and second line.
pub fn describe(e: &Estimate) -> (String, String) {
    match e.power {
        Power::Draining => (format!("Battery {}%", e.pct), format!("About {} left", duration_text(e.minutes))),
        Power::Charging => (format!("Charging \u{B7} {}%", e.pct), format!("Full in about {}", duration_text(e.minutes))),
        Power::Full => ("Battery 100%".to_string(), "Fully charged".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    #[test]
    fn learns_from_timed_steps_only() {
        let t0 = Instant::now();
        let mut tr = Tracker::default();
        assert_eq!(tr.observe(6, Power::Draining, t0), None); // first reading
        assert_eq!(tr.observe(5, Power::Draining, t0 + 10 * MIN), None); // start of 5 not seen
        assert_eq!(tr.observe(6, Power::Draining, t0 + 11 * MIN), None); // flicker back up
        assert_eq!(tr.observe(5, Power::Draining, t0 + 12 * MIN), None); // and down again: not a new step
        assert_eq!(tr.observe(4, Power::Draining, t0 + 40 * MIN), Some((Power::Draining, 30 * MIN)));
        // unplug/plug resets
        assert_eq!(tr.observe(4, Power::Charging, t0 + 41 * MIN), None);
        assert_eq!(tr.observe(5, Power::Charging, t0 + 50 * MIN), None);
        assert_eq!(tr.observe(6, Power::Charging, t0 + 70 * MIN), Some((Power::Charging, 20 * MIN)));
    }

    #[test]
    fn averages_and_ignores_noise() {
        let mut r = Rates::default();
        assert!(!r.learn(Power::Draining, MIN)); // 1 minute per 10%: noise
        assert!(r.learn(Power::Draining, 40 * MIN));
        assert!((r.drain - (30.0 * 0.4 + 40.0 * 0.6)).abs() < 0.01);
        assert_eq!(r.drain_n, 1);
        assert_eq!(r.charge, DEFAULT_CHARGE_MIN);
    }

    #[test]
    fn estimates() {
        let t0 = Instant::now();
        let r = Rates::default();
        let mut tr = Tracker::default();
        assert!(tr.estimate(55, &r, t0).is_none());
        tr.observe(5, Power::Draining, t0);
        // 5 whole steps below + half of this one, at 30 min each
        assert_eq!(tr.estimate(55, &r, t0).unwrap().minutes, 165);
        tr.observe(4, Power::Draining, t0 + 5 * MIN);
        assert_eq!(tr.estimate(45, &r, t0 + 15 * MIN).unwrap().minutes, 4 * 30 + 20);

        let mut ch = Tracker::default();
        ch.observe(9, Power::Charging, t0);
        assert_eq!(ch.estimate(95, &r, t0).unwrap().minutes, 9);
        ch.observe(10, Power::Full, t0);
        assert_eq!(ch.estimate(100, &r, t0).unwrap().power, Power::Full);
    }

    #[test]
    fn texts() {
        assert_eq!(duration_text(3), "5 min");
        assert_eq!(duration_text(42), "40 min");
        assert_eq!(duration_text(165), "3 h");
        assert_eq!(duration_text(140), "2\u{BD} h");
        let e = Estimate { pct: 40, power: Power::Charging, minutes: 95 };
        assert_eq!(describe(&e), ("Charging \u{B7} 40%".to_string(), "Full in about 1\u{BD} h".to_string()));
    }
}
