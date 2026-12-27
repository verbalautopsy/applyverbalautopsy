//! A Beta distribution restricted to an interval inside (0, 1): the distribution of a grade's
//! probability, given those of its neighbours.
//!
//! Exact, independent draws by adaptive rejection sampling with tangents (Gilks and Wild 1992),
//! on the scale x = log p, where the density is proportional to exp(a x + (b − 1) log(1 − eˣ)) and
//! its logarithm concave when b ≥ 1. When b < 1 the same is done for 1 − p.

use crate::dist::pick;
use crate::rng::Stream;

/// Beta(a, b) restricted to (lo, hi), with 0 < lo < hi < 1, a and b above 0, and a or b at least 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RestrictedBeta {
    pub a: f64,
    pub b: f64,
    pub lo: f64,
    pub hi: f64,
}

/// A drawn probability p, as log p and log(1 − p).
pub type Logs = (f64, f64);

/// Far more than a draw ever needs: most need one or two.
const TRIES: usize = 1000;
/// Tangents kept. More would cost more than they save.
const TANGENTS: usize = 64;

impl RestrictedBeta {
    /// A draw; `None` if the interval holds no number, or no try was accepted.
    pub fn draw(&self, s: &mut Stream) -> Option<Logs> {
        let Self { a, b, lo, hi } = *self;
        debug_assert!(0.0 < lo && hi < 1.0 && a > 0.0 && b > 0.0 && (a >= 1.0 || b >= 1.0));
        if lo.next_up() >= hi {
            return None;
        }
        if b >= 1.0 {
            let x = Target { a, b }.draw(libm::log(lo), libm::log(hi), s)?;
            Some((x, log_1m_exp(x)))
        } else {
            let x = Target { a: b, b: a }.draw(libm::log1p(-hi), libm::log1p(-lo), s)?;
            Some((log_1m_exp(x), x))
        }
    }

    /// Whether less than this share of the Beta, were it not restricted, lies in the interval.
    pub fn holds_less_than(&self, share: f64) -> bool {
        let Self { a, b, lo, hi } = *self;
        if lo >= hi {
            return true;
        }
        let whole = libm::lgamma(a) + libm::lgamma(b) - libm::lgamma(a + b);
        let least = whole + libm::log(share);
        if b >= 1.0 {
            Target { a, b }.adds_up_to_less(least, libm::log(lo), libm::log(hi))
        } else {
            Target { a: b, b: a }.adds_up_to_less(least, libm::log1p(-hi), libm::log1p(-lo))
        }
    }
}

/// log(1 − eˣ) for x < 0, accurate at both ends (Mächler 2012).
fn log_1m_exp(x: f64) -> f64 {
    if x > -std::f64::consts::LN_2 {
        libm::log(-libm::expm1(x))
    } else {
        libm::log1p(-libm::exp(x))
    }
}

/// h(x) = a x + (b − 1) log(1 − eˣ), with b ≥ 1, for x < 0.
struct Target {
    a: f64,
    b: f64,
}

/// The line that touches h at x.
#[derive(Clone, Copy)]
struct Tangent {
    x: f64,
    h: f64,
    slope: f64,
}

impl Tangent {
    fn at(&self, x: f64) -> f64 {
        self.h + self.slope * (x - self.x)
    }
}

impl Target {
    fn h(&self, x: f64) -> f64 {
        self.a * x + (self.b - 1.0) * log_1m_exp(x)
    }

    fn slope(&self, x: f64) -> f64 {
        self.a - (self.b - 1.0) * libm::exp(x) / -libm::expm1(x)
    }

    fn touch(&self, x: f64) -> Tangent {
        Tangent {
            x,
            h: self.h(x),
            slope: self.slope(x),
        }
    }

    /// Where the first three tangents touch: about the peak if it is inside, and else at the end
    /// nearest to it and one and two steps inside that end.
    fn start(&self, lo: f64, hi: f64) -> [f64; 3] {
        let (a, more) = (self.a, self.b - 1.0);
        let peak = -libm::log1p(more / a);
        if peak > lo && peak < hi {
            let d = (more / (a * (a + more))).sqrt();
            let left = if peak - d > lo {
                peak - d
            } else {
                0.5 * (peak + lo)
            };
            let right = if peak + d < hi {
                peak + d
            } else {
                0.5 * (peak + hi)
            };
            return [left, peak, right];
        }
        let (end, inward) = if peak >= hi { (hi, -1.0) } else { (lo, 1.0) };
        let below = -libm::expm1(end);
        let bend = more * libm::exp(end) / (below * below);
        let step = (1.0 / self.slope(end).abs()).min(1.0 / bend.sqrt());
        let inside = |k: f64| {
            let x = end + inward * k * step;
            match x > lo && x < hi {
                true => x,
                false => end + inward * k / 3.0 * (hi - lo),
            }
        };
        let mut all = [end, inside(1.0), inside(2.0)];
        all.sort_by(f64::total_cmp);
        all
    }

    /// Whether the integral of exp(h) from `lo` to `hi` is less than exp(`least`).
    fn adds_up_to_less(&self, least: f64, lo: f64, hi: f64) -> bool {
        let top = (-libm::log1p((self.b - 1.0) / self.a)).clamp(lo, hi);
        let high = self.h(top);
        // No more than the highest point over the whole width, and no less than the rectangle
        // below any other point. Nearly always one of the two decides.
        if high + libm::log(hi - lo) < least {
            return true;
        }
        if self.start(lo, hi).iter().any(|&x| {
            let wide = (x - top).abs();
            wide > 0.0 && self.h(x) + libm::log(wide) >= least
        }) {
            return false;
        }
        // Else add it up on each side of the top, as far as it matters (Simpson's rule).
        let side = |end: f64| {
            let (mut near, mut far) = (top, end);
            if high - self.h(end) > 40.0 {
                for _ in 0..60 {
                    let x = 0.5 * (near + far);
                    *(if high - self.h(x) > 40.0 {
                        &mut far
                    } else {
                        &mut near
                    }) = x;
                }
            }
            const STEPS: usize = 400;
            let step = (far - top) / STEPS as f64;
            let sum: f64 = (0..=STEPS)
                .map(|k| {
                    let weight = match k {
                        0 | STEPS => 1.0,
                        k if k % 2 == 1 => 4.0,
                        _ => 2.0,
                    };
                    weight * libm::exp(self.h(top + k as f64 * step) - high)
                })
                .sum();
            sum * step.abs() / 3.0
        };
        high + libm::log(side(lo) + side(hi)) < least
    }

    fn draw(&self, lo: f64, hi: f64, s: &mut Stream) -> Option<f64> {
        let mut tangents: Vec<Tangent> = self.start(lo, hi).map(|x| self.touch(x)).into();
        tangents.dedup_by(|a, b| a.x == b.x);
        let mut hull = Hull::over(&tangents, lo, hi);
        for _ in 0..TRIES {
            let (x, piece) = hull.draw(&tangents, s);
            let height = self.h(x);
            if libm::log(s.uniform()) <= height - tangents[piece].at(x) {
                return Some(x);
            }
            if tangents.len() < TANGENTS && tangents.iter().all(|t| t.x != x) {
                let at = tangents.partition_point(|t| t.x < x);
                tangents.insert(at, self.touch(x));
                hull = Hull::over(&tangents, lo, hi);
            }
        }
        None
    }
}

/// The density the draws are proposed from: the exponential of the lowest tangent.
struct Hull {
    /// Where each tangent is the lowest: from its edge to the next.
    edges: Vec<f64>,
    /// How much of the density lies under each, but for a common factor.
    mass: Vec<f64>,
}

impl Hull {
    fn over(tangents: &[Tangent], lo: f64, hi: f64) -> Self {
        let mut edges = vec![lo];
        for pair in tangents.windows(2) {
            let [l, r] = [pair[0], pair[1]];
            let steeper = l.slope - r.slope;
            let meet = l.x + (r.h - l.h - r.slope * (r.x - l.x)) / steeper;
            let meet = match steeper > 0.0 && meet.is_finite() {
                true => meet,
                false => 0.5 * (l.x + r.x),
            };
            edges.push(meet.clamp(l.x, r.x));
        }
        edges.push(hi);
        let logs: Vec<f64> = tangents
            .iter()
            .zip(edges.windows(2))
            .map(|(t, e)| {
                let (width, steep) = (e[1] - e[0], t.slope.abs());
                let high = t.at(if t.slope >= 0.0 { e[1] } else { e[0] });
                high + if steep * width < 1e-12 {
                    libm::log(width)
                } else {
                    libm::log(-libm::expm1(-steep * width) / steep)
                }
            })
            .collect();
        let top = logs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mass = logs.iter().map(|m| libm::exp(m - top)).collect();
        Self { edges, mass }
    }

    /// A number from the hull, and the tangent it lies under.
    fn draw(&self, tangents: &[Tangent], s: &mut Stream) -> (f64, usize) {
        let k = pick(&self.mass, s);
        let (l, r, slope) = (self.edges[k], self.edges[k + 1], tangents[k].slope);
        let (u, steep) = (s.uniform(), slope.abs());
        let x = if steep * (r - l) < 1e-12 {
            l + u * (r - l)
        } else {
            // The distance from the higher end.
            let far = -libm::log1p(u * libm::expm1(-steep * (r - l))) / steep;
            if slope >= 0.0 { r - far } else { l + far }
        };
        (x.clamp(l, r), k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::{Purpose, Seed};

    /// The distribution function at the sorted draws, by adding up the density over fine steps in
    /// log p, against the draws (Kolmogorov and Smirnov, 1 in 1000).
    fn agrees(t: RestrictedBeta) {
        let n = 40_000;
        let seed = Seed::new(21);
        let mut x: Vec<f64> = (0..n)
            .map(|i| {
                let logs = t.draw(&mut seed.at(i, Purpose::Level, 3)).unwrap();
                assert!((libm::exp(logs.0) + libm::exp(logs.1) - 1.0).abs() < 1e-14);
                libm::exp(logs.0)
            })
            .collect();
        x.sort_by(f64::total_cmp);
        assert!(x[0] >= t.lo * (1.0 - 1e-14) && x[x.len() - 1] <= t.hi * (1.0 + 1e-14));

        let steps = 200_000;
        // Finer near the ends, where the density may be steep.
        let at = |k: usize| {
            let u = k as f64 / steps as f64;
            t.lo + (t.hi - t.lo) * u * u * (3.0 - 2.0 * u)
        };
        let log_f = |p: f64| (t.a - 1.0) * p.ln() + (t.b - 1.0) * (-p).ln_1p();
        let mid = |k: usize| 0.5 * (at(k) + at(k + 1));
        let top = (0..steps).map(|k| log_f(mid(k))).fold(f64::MIN, f64::max);
        let mut below = vec![0.0; steps + 1];
        for k in 0..steps {
            below[k + 1] = below[k] + (log_f(mid(k)) - top).exp() * (at(k + 1) - at(k));
        }
        let total = below[steps];
        let mut worst = 0.0_f64;
        let mut k = 0;
        for (i, x) in x.iter().enumerate() {
            while k < steps && at(k + 1) < *x {
                k += 1;
            }
            let part = (x - at(k)) / (at(k + 1) - at(k));
            let f = (below[k] + part * (below[k + 1] - below[k])) / total;
            worst = worst.max((f - (i as f64 + 0.5) / n as f64).abs());
        }
        assert!(worst < 1.95 / (n as f64).sqrt(), "{t:?}: {worst}");
    }

    #[test]
    fn the_draws_have_the_right_distribution() {
        for (a, b, lo, hi) in [
            (12.0, 30.0, 0.1, 0.6),          // the peak inside
            (12.0, 30.0, 0.5, 0.9),          // far above it
            (120.0, 30.0, 0.1, 0.3),         // far below it
            (0.07, 68_808.0, 1e-4, 2e-4),    // "never", 188 deaths
            (0.07, 68_808.0, 1e-4, 1.01e-4), // the same, with its neighbour close
            (68_120.0, 688.0, 0.8, 0.9999),  // "always"
            (900.0, 1.0, 0.5, 0.9999),
            (2.0, 0.02, 0.9, 0.9999), // for 1 − p
            (1.98, 0.02, 1e-4, 0.9999),
            (4.0e6, 9.0e8, 0.004, 0.0045), // counts in the millions
        ] {
            agrees(RestrictedBeta { a, b, lo, hi });
        }
    }

    /// Against scipy's distribution functions (1.13.1), on both sides of 10⁻⁸.
    #[test]
    fn it_knows_when_almost_nothing_lies_in_the_interval() {
        for (a, b, lo, hi, share) in [
            (12.0, 30.0, 0.1, 0.6, 9.9949e-1),
            (12.0, 30.0, 0.75, 0.9, 1.3100e-10),
            (12.0, 30.0, 0.72, 0.9, 2.5600e-9),
            (12.0, 30.0, 0.7, 0.72, 1.2555e-8),
            (120.0, 30.0, 0.1, 0.57, 1.1136e-9),
            (120.0, 30.0, 0.5, 0.6, 6.8375e-8),
            (0.07, 68_808.0, 1e-4, 2e-4, 1.1059e-5),
            (0.07, 68_808.0, 2.1e-4, 3e-4, 3.0200e-9),
            (0.07, 68_808.0, 1.7e-4, 3e-4, 5.7026e-8),
            (68_120.0, 688.0, 0.8, 0.985, 6.8304e-31),
            (68_120.0, 688.0, 0.8, 0.988, 3.2490e-7),
            (4.0e6, 9.0e8, 0.004, 0.0044, 1.2168e-29),
            (4.0e6, 9.0e8, 0.004, 0.004412, 3.4321e-9),
            (4.0e6, 9.0e8, 0.0044, 0.0045, 1.0),
            (2.0, 0.02, 0.9, 0.9999, 1.2379e-1),
            (1.98, 0.02, 1e-4, 2e-4, 3.6475e-10),
            (1.98, 0.02, 1e-4, 1e-3, 1.1710e-8),
            (5.0e8, 5.0e8, 0.2, 0.8, 1.0),
        ] {
            let t = RestrictedBeta { a, b, lo, hi };
            assert_eq!(t.holds_less_than(1e-8), share < 1e-8, "{t:?}");
            assert!(!t.holds_less_than(share * 0.998), "{t:?}");
            assert!(t.holds_less_than(share * 1.002), "{t:?}");
        }
    }

    #[test]
    fn an_empty_interval_gives_nothing() {
        let t = RestrictedBeta {
            a: 2.0,
            b: 2.0,
            lo: 0.5,
            hi: 0.5_f64.next_up(),
        };
        assert_eq!(t.draw(&mut Seed::new(1).at(0, Purpose::Level, 0)), None);
    }
}
