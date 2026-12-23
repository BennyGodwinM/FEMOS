//! How result numbers are written: a visible setting, not a fixed choice.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Style {
    /// Plain digits, exponent form when very large or small.
    #[default]
    Auto,
    Fixed,
    Scientific,
}

impl Style {
    pub const ALL: [Style; 3] = [Style::Auto, Style::Fixed, Style::Scientific];
    pub fn label(self) -> &'static str {
        match self {
            Style::Auto => "Automatic",
            Style::Fixed => "Fixed decimals",
            Style::Scientific => "Exponential",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct NumberFormat {
    pub style: Style,
    /// Significant figures (automatic), decimals (fixed) or mantissa decimals
    /// (exponential).
    pub digits: u8,
}

impl Default for NumberFormat {
    fn default() -> Self {
        NumberFormat {
            style: Style::Auto,
            digits: 5,
        }
    }
}

pub const MOST_DIGITS: u8 = 12;

impl NumberFormat {
    pub const fn auto(digits: u8) -> NumberFormat {
        NumberFormat {
            style: Style::Auto,
            digits,
        }
    }

    /// `v` on its own.
    pub fn value(&self, v: f64) -> String {
        self.within(v, v.abs())
    }

    /// `v` as one of a set of values covering `span`, so that neighbours can
    /// be told apart and share their number of decimals.
    pub fn within(&self, v: f64, span: f64) -> String {
        if !v.is_finite() {
            return "-".into();
        }
        let digits = usize::from(self.digits.min(MOST_DIGITS));
        let s = match self.style {
            Style::Fixed => format!("{v:.digits$}"),
            Style::Scientific => format!("{v:.digits$e}"),
            Style::Auto => {
                let figures = digits.max(1);
                let size = if span.abs() > 0.0 && span.is_finite() {
                    span.abs()
                } else {
                    v.abs()
                };
                let big = v.abs().max(size);
                if size == 0.0 || v == 0.0 && big == 0.0 {
                    "0".to_string()
                } else if !(1e-4..1e7).contains(&big) {
                    if v == 0.0 {
                        "0".to_string()
                    } else {
                        format!("{v:.*e}", figures - 1)
                    }
                } else {
                    let decimals =
                        (figures as i32 - 1 - size.log10().floor() as i32).clamp(0, 12) as usize;
                    format!("{v:.decimals$}")
                }
            }
        };
        // No "-0.00".
        match s.strip_prefix('-') {
            Some(rest) if rest.chars().all(|c| c == '0' || c == '.') => rest.to_string(),
            _ => s,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_write_what_they_say() {
        let f = NumberFormat::auto(3);
        assert_eq!(f.within(0.04, 0.16), "0.040");
        assert_eq!(f.value(-4.66984), "-4.67");
        assert_eq!(f.value(12345.6), "12346");
        assert_eq!(f.value(2.5e-7), "2.50e-7");
        assert_eq!(f.value(0.0), "0");
        assert_eq!(f.value(f64::NAN), "-");
        assert_eq!(
            NumberFormat {
                style: Style::Fixed,
                digits: 2
            }
            .value(-0.0001),
            "0.00"
        );
        assert_eq!(
            NumberFormat {
                style: Style::Scientific,
                digits: 2
            }
            .value(1234.0),
            "1.23e3"
        );
        assert_eq!(
            NumberFormat {
                style: Style::Fixed,
                digits: 200
            }
            .value(1.0)
            .len(),
            14
        );
    }
}
