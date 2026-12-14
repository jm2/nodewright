// SPDX-License-Identifier: GPL-3.0-or-later
//! The clock drones are drawn by (ADR 0011).
//!
//! Drone snapshots arrive unevenly: the client only looks for them once a
//! frame, the server's thread wakes when the OS lets it, and networks add
//! their own jitter. Drawing at "newest snapshot plus time since it came"
//! passes all of that straight to the screen as stutter. Instead the client
//! plays drones back a little behind the newest snapshot, on a clock that
//! runs at a steady rate and only leans (at most 10% faster or slower) toward
//! where the arrivals say it should be.

/// How much each arrival moves the estimates (an exponential average over
/// roughly the last 20 snapshots).
const SMOOTHING: f64 = 0.05;
/// The most the playback rate leans away from real time to catch up.
const MAX_SKEW: f64 = 0.1;
/// An error of this many seconds' worth of ticks gets the full lean.
const CATCH_UP_SECS: f64 = 0.3;

#[derive(Clone, Debug)]
pub struct Playback {
    hz: f64,
    /// Ticks between snapshots.
    interval: f64,
    /// Smoothed `tick - now * hz` over arrivals.
    offset: Option<f64>,
    /// Smoothed absolute deviation of arrivals from `offset`, in ticks.
    jitter: f64,
    /// Arrivals in a row too far from `offset` to average in. A few in a row
    /// mean the timing really changed (a stall on either side), not that one
    /// frame was late.
    surprises: u8,
    newest: Option<u32>,
    /// Where the clock was last drawn: (app seconds, tick).
    drawn: Option<(f64, f64)>,
}

impl Playback {
    pub fn new(tick_hz: u32, snapshot_hz: u32) -> Playback {
        let hz = f64::from(tick_hz.max(1));
        Playback {
            hz,
            interval: (hz / f64::from(snapshot_hz.max(1))).max(1.0),
            offset: None,
            jitter: 0.0,
            surprises: 0,
            newest: None,
            drawn: None,
        }
    }

    /// The newest snapshot so far is for `tick` and turned up at `now`
    /// (app seconds). Call once a frame at most: frames that queued up during
    /// a stall all look late, and only the newest says when things arrive.
    pub fn arrived(&mut self, now: f64, tick: u32) {
        if self.newest.is_some_and(|n| tick <= n) {
            return;
        }
        self.newest = Some(tick);
        let o = f64::from(tick) - now * self.hz;
        match self.offset {
            None => self.offset = Some(o),
            Some(off) => {
                let dev = o - off;
                if dev.abs() > self.far() {
                    self.surprises += 1;
                    if self.surprises >= 3 {
                        self.offset = Some(o);
                        self.surprises = 0;
                    }
                    return;
                }
                self.surprises = 0;
                self.jitter += (dev.abs() - self.jitter) * SMOOTHING;
                self.offset = Some(off + dev * SMOOTHING);
            }
        }
    }

    /// An error in ticks too big to lean out of: jump instead.
    fn far(&self) -> f64 {
        (4.0 * self.interval).max(self.hz / 4.0)
    }

    /// How far behind the average arrival drones are drawn, in ticks: one
    /// snapshot interval so there's a pair to interpolate between, plus room
    /// for arrivals later than average.
    pub fn delay(&self) -> f64 {
        (self.interval + 1.0 + 3.0 * self.jitter).min(self.hz)
    }

    /// The fractional tick to draw drones at, `now` (app seconds). Between
    /// calls it advances at the tick rate, give or take [`MAX_SKEW`]; it only
    /// jumps when it's far off (the start, or after a long stall). When
    /// snapshots stop coming it waits one interval past the newest.
    pub fn tick_at(&mut self, now: f64) -> f64 {
        let (Some(off), Some(newest)) = (self.offset, self.newest) else {
            return 0.0;
        };
        let target = now * self.hz + off - self.delay();
        let tick = match self.drawn {
            Some((then, at)) if now >= then => {
                let run = (now - then) * self.hz;
                let err = target - (at + run);
                if err.abs() > self.far() {
                    target
                } else {
                    let skew = (err / (self.hz * CATCH_UP_SECS)).clamp(-MAX_SKEW, MAX_SKEW);
                    at + run * (1.0 + skew)
                }
            }
            _ => target,
        };
        let tick = tick.min(f64::from(newest) + self.interval);
        self.drawn = Some((now, tick));
        tick
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small deterministic generator, so the jitter is repeatable.
    struct Lcg(u64);
    impl Lcg {
        fn unit(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    struct Net {
        fps: f64,
        /// Ticks between snapshots.
        every: u32,
        /// Each snapshot leaves up to this many seconds late...
        send_jitter: f64,
        /// ...then travels this long, plus up to `net_jitter` more.
        lag: f64,
        net_jitter: f64,
        /// The server pauses at this time (seconds) for this long.
        stall: Option<(f64, f64)>,
    }

    const LOCAL: Net = Net {
        fps: 60.0,
        every: 2,
        send_jitter: 0.002,
        lag: 0.0,
        net_jitter: 0.0,
        stall: None,
    };

    /// Run `secs` of 60 Hz ticks over `net`. The client only notices a
    /// snapshot at its next frame. Returns, per frame after `from` seconds:
    /// (seconds, drawn tick, newest tick available).
    fn run(net: &Net, secs: f64, from: f64) -> Vec<(f64, f64, u32)> {
        let Net {
            fps,
            every,
            send_jitter,
            lag,
            net_jitter,
            stall,
        } = *net;
        let mut rng0 = Lcg(7);
        let rng = &mut rng0;
        let mut arrivals: Vec<(f64, u32)> = (0..)
            .map(|k| k * every)
            .take_while(|&t| f64::from(t) / 60.0 < secs)
            .map(|t| {
                let mut sent = f64::from(t) / 60.0 + send_jitter * rng.unit();
                if let Some((at, len)) = stall
                    && f64::from(t) / 60.0 >= at
                {
                    sent += len;
                }
                (sent + lag + net_jitter * rng.unit(), t)
            })
            .collect();
        arrivals.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut p = Playback::new(60, 60 / every);
        let mut rng = Lcg(11);
        let mut out = Vec::new();
        let mut next = 0;
        let mut newest = None;
        let mut frame = 0.0;
        while frame < secs {
            // Frames themselves wobble a little, as real ones do.
            let now = frame + 0.0005 * rng.unit();
            let mut got = None;
            while next < arrivals.len() && arrivals[next].0 <= now {
                got = got.max(Some(arrivals[next].1));
                next += 1;
            }
            if let Some(t) = got {
                p.arrived(now, t);
                newest = newest.max(Some(t));
            }
            let drawn = p.tick_at(now);
            if now > from
                && let Some(n) = newest
            {
                out.push((now, drawn, n));
            }
            frame += 1.0 / fps;
        }
        out
    }

    /// The draw clock's rate relative to real time over each frame, and how
    /// often it got ahead of the newest snapshot (which shows as a drone
    /// stalling or guessing).
    fn judge(frames: &[(f64, f64, u32)]) -> (f64, f64, f64) {
        let rates: Vec<f64> = frames
            .windows(2)
            .map(|w| (w[1].1 - w[0].1) / ((w[1].0 - w[0].0) * 60.0))
            .collect();
        let lo = rates.iter().copied().fold(f64::MAX, f64::min);
        let hi = rates.iter().copied().fold(f64::MIN, f64::max);
        let ahead = frames.iter().filter(|f| f.1 > f64::from(f.2)).count();
        (lo, hi, ahead as f64 / frames.len() as f64)
    }

    #[test]
    fn local_play_is_steady_at_common_refresh_rates() {
        for fps in [60.0, 75.0, 120.0, 144.0, 165.0, 240.0] {
            let (lo, hi, ahead) = judge(&run(&Net { fps, ..LOCAL }, 30.0, 3.0));
            assert!(lo > 0.89 && hi < 1.11, "{fps} fps: rate {lo:.3}..{hi:.3}");
            assert!(
                ahead == 0.0,
                "{fps} fps: ahead of the data {:.1}% of frames",
                ahead * 100.0
            );
        }
    }

    #[test]
    fn network_jitter_is_absorbed() {
        // 40 ms of lag with up to 25 ms of jitter on top.
        let net = Net {
            fps: 144.0,
            lag: 0.04,
            net_jitter: 0.025,
            ..LOCAL
        };
        let frames = run(&net, 30.0, 3.0);
        let (lo, hi, ahead) = judge(&frames);
        assert!(lo > 0.89 && hi < 1.11, "rate {lo:.3}..{hi:.3}");
        assert!(ahead < 0.01, "ahead {:.1}%", ahead * 100.0);
        // And the delay stays modest: under 150 ms behind the newest data.
        let behind = frames
            .iter()
            .map(|f| f64::from(f.2) - f.1)
            .fold(0.0, f64::max);
        assert!(behind < 9.0, "{behind:.1} ticks behind");
    }

    #[test]
    fn a_server_stall_is_recovered_within_a_second() {
        let net = Net {
            stall: Some((10.0, 1.0)),
            ..LOCAL
        };
        // While it's stalled the clock waits; it never runs backwards.
        let during = run(&net, 12.0, 9.0);
        for w in during.windows(2) {
            assert!(w[1].1 >= w[0].1 - 1e-9, "backwards at {:.3}s", w[1].0);
        }
        // A second after the server is back, playback is steady again.
        let (lo, hi, ahead) = judge(&run(&net, 20.0, 12.0));
        assert!(lo > 0.89 && hi < 1.11, "rate {lo:.3}..{hi:.3}");
        assert!(ahead == 0.0, "ahead {:.1}%", ahead * 100.0);
    }
}
