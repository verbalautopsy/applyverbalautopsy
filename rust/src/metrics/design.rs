//! The design of an evaluation: what version 1 of the metric set fixes, and how hard to simulate.

use std::fmt;

use serde::{Serialize, Serializer};

use super::error::{MetricsError, Result};

/// The metric set's ID, recorded with every result.
pub const METRIC_SET: &str = "ava-metrics/1";

/// A scale of use: a population of some number of deaths, or the whole population.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Size {
    /// A population of this many deaths (at least one).
    Deaths(u64),
    /// The whole population: the limit of many deaths.
    Whole,
}

impl Size {
    /// The scale's part of a stream's address: its number of deaths, or 0 for the whole
    /// population.
    pub fn key(self) -> u64 {
        match self {
            Size::Deaths(m) => m,
            Size::Whole => 0,
        }
    }

    /// The size as a number: `f64::INFINITY` for the whole population.
    pub fn as_f64(self) -> f64 {
        match self {
            Size::Deaths(m) => m as f64,
            Size::Whole => f64::INFINITY,
        }
    }

    /// Reads a size from a number: infinity is the whole population, otherwise a whole number of
    /// deaths, at least one.
    pub fn from_f64(m: f64) -> Result<Size> {
        if m == f64::INFINITY {
            Ok(Size::Whole)
        } else if m >= 1.0 && m.fract() == 0.0 && m < 2f64.powi(53) {
            Ok(Size::Deaths(m as u64))
        } else {
            Err(MetricsError::Design(format!(
                "a scale is a whole number of deaths, at least 1, or infinity (got {m})"
            )))
        }
    }
}

impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Size::Deaths(m) => write!(f, "{m}"),
            Size::Whole => f.write_str("inf"),
        }
    }
}

/// Written as a number of deaths, or the string `"inf"`.
impl Serialize for Size {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        match self {
            Size::Deaths(m) => s.serialize_u64(*m),
            Size::Whole => s.serialize_str("inf"),
        }
    }
}

/// The preset scales of use: one death, orders of magnitude, and the whole population.
pub const SCALES: [Size; 5] = [
    Size::Deaths(1),
    Size::Deaths(10),
    Size::Deaths(100),
    Size::Deaths(1000),
    Size::Whole,
];

/// Version 1's design, with the simulation settings beside it.
///
/// The standard is uniform over the causes with test deaths, and the populations are
/// Dirichlet(1) over them. Those two are not settings, because they define version 1.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Design {
    /// The scales at which joint gain is computed. The mean and minimum run over these.
    pub scales: Vec<Size>,
    /// The floor of the information gain.
    pub epsilon: f64,
    /// The level of CSMF intervals.
    pub level: f64,
    /// Draws are added until the Monte Carlo standard error of every joint gain is below this,
    /// or `max_draws` is reached. A scale that stops at the cap above it is marked
    /// ([`Scale::short_of_target`](super::Scale::short_of_target)) and flagged.
    pub se_target: f64,
    /// Draws per batch, for methods that give each death its own output.
    pub batch: usize,
    /// The most draws at one scale for those methods (the cap). Raising it lets a scale reach
    /// `se_target` and changes no score's meaning, so the design stays standard.
    pub max_draws: usize,
    /// Draws per batch for methods that estimate the CSMF jointly (each draw is a run).
    pub joint_batch: usize,
    /// The most draws at one scale for those methods (their cap). It is 1,000 by default, since
    /// each draw is a run of the method. Raising it lets a scale reach `se_target` and changes no
    /// score's meaning, so the design stays standard.
    pub joint_max_draws: usize,
    /// Dirichlet(1) populations for the legacy CSMF accuracy.
    pub legacy_draws: usize,
}

impl Default for Design {
    fn default() -> Self {
        Design {
            scales: SCALES.to_vec(),
            epsilon: 0.01,
            level: 0.95,
            se_target: 0.002,
            batch: 2000,
            max_draws: 400_000,
            joint_batch: 50,
            joint_max_draws: 1000,
            legacy_draws: 1000,
        }
    }
}

impl Design {
    /// Checks every setting.
    pub fn validate(&self) -> Result<()> {
        if self.scales.is_empty() || self.scales.contains(&Size::Deaths(0)) {
            return Err(MetricsError::Design(
                "scales must be population sizes of at least 1".into(),
            ));
        }
        if !(self.epsilon > 0.0 && self.epsilon < 1.0) {
            return Err(MetricsError::Design(format!(
                "epsilon must lie in (0, 1) (got {})",
                self.epsilon
            )));
        }
        if !(self.level > 0.0 && self.level < 1.0) {
            return Err(MetricsError::Design(format!(
                "level must lie in (0, 1) (got {})",
                self.level
            )));
        }
        if self.se_target.is_nan()
            || self.se_target <= 0.0
            || self.batch < 2
            || self.joint_batch < 2
        {
            return Err(MetricsError::Design(
                "se_target must be positive, and batches hold at least 2 draws".into(),
            ));
        }
        if self.legacy_draws == 0 {
            return Err(MetricsError::Design(
                "legacy_draws must be at least 1".into(),
            ));
        }
        Ok(())
    }

    /// True when the scores mean what version 1 says: its scales, floor, level and precision.
    pub fn is_standard(&self) -> bool {
        let v1 = Design::default();
        self.scales == v1.scales
            && self.epsilon == v1.epsilon
            && self.level == v1.level
            && self.se_target <= v1.se_target
    }

    /// The design as recorded with each result: the settings, the metric set, its standard and
    /// populations, and whether the design is version 1's.
    pub fn record(&self) -> DesignRecord<'_> {
        DesignRecord {
            design: self,
            metric_set: METRIC_SET,
            standard: "uniform over the causes with test deaths",
            populations: "Dirichlet(1) over the causes with test deaths",
            is_standard: self.is_standard(),
        }
    }
}

/// A design as written in results.
#[derive(Debug, Clone, Serialize)]
pub struct DesignRecord<'a> {
    #[serde(flatten)]
    design: &'a Design,
    metric_set: &'static str,
    standard: &'static str,
    populations: &'static str,
    is_standard: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_standard() {
        let d = Design::default();
        d.validate().unwrap();
        assert!(d.is_standard());
        let finer = Design {
            se_target: 0.001,
            ..Design::default()
        };
        assert!(finer.is_standard());
        let other = Design {
            epsilon: 0.001,
            ..Design::default()
        };
        assert!(!other.is_standard());
        // The caps are how hard to try, not what is measured: raising them keeps the design
        // standard, and the default joint cap stays 1,000.
        assert_eq!(Design::default().joint_max_draws, 1000);
        let raised = Design {
            max_draws: 4_000_000,
            joint_max_draws: 100_000,
            ..Design::default()
        };
        raised.validate().unwrap();
        assert!(raised.is_standard());
    }

    #[test]
    fn bad_settings() {
        for d in [
            Design {
                scales: vec![],
                ..Design::default()
            },
            Design {
                scales: vec![Size::Deaths(0)],
                ..Design::default()
            },
            Design {
                epsilon: 1.0,
                ..Design::default()
            },
            Design {
                batch: 1,
                ..Design::default()
            },
        ] {
            assert!(d.validate().is_err());
        }
    }

    #[test]
    fn sizes() {
        assert_eq!(Size::from_f64(f64::INFINITY).unwrap(), Size::Whole);
        assert_eq!(Size::from_f64(10.0).unwrap(), Size::Deaths(10));
        assert!(Size::from_f64(2.5).is_err());
        assert!(Size::from_f64(0.0).is_err());
        assert_eq!(Size::Whole.to_string(), "inf");
        let json = serde_json::to_string(&Design::default().record()).unwrap();
        assert!(json.contains(r#""scales":[1,10,100,1000,"inf"]"#), "{json}");
        assert!(json.contains(r#""metric_set":"ava-metrics/1""#));
    }
}
