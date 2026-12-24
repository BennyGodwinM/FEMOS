//! Numbers in fields. Every field that shows a number is made here, so that it
//! shows the shortest text that reads back as exactly the stored value, in the
//! type it is stored in (0.15 held as `f32` reads "0.15", not the
//! 0.1500000059604645 it becomes as `f64`), and so that what was typed stays as
//! typed while it means that same value.

use eframe::egui::emath::Numeric;
use eframe::egui::{self, DragValue, Slider};
use std::ops::RangeInclusive;

/// The shortest text for `value` among those `same` takes for the stored value.
pub fn shortest_where(value: f64, same: impl Fn(f64) -> bool) -> String {
    if value == 0.0 {
        return "0".into();
    }
    (0..17)
        .filter_map(|digits| format!("{value:.digits$e}").parse::<f64>().ok())
        .find(|&short| same(short))
        .map_or_else(|| plain(value), plain)
}

/// The shortest text that reads back as `value`.
pub fn shortest<N: Numeric>(value: N) -> String {
    shortest_where(value.to_f64(), |x| N::from_f64(x) == value)
}

/// Written out, or with an exponent when that is much shorter.
fn plain(value: f64) -> String {
    let (long, short) = (format!("{value}"), format!("{value:e}"));
    if long.len() > short.len() + 4 {
        short
    } else {
        long
    }
}

/// A number as a person types it: spaces and a typographic minus are allowed.
fn read(text: &str) -> Option<f64> {
    let tidy: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == '\u{2212}' { '-' } else { c })
        .collect();
    tidy.parse().ok().filter(|x: &f64| x.is_finite())
}

/// What the next widget of `ui` remembers of the typing in it.
fn memory(ui: &egui::Ui) -> (egui::Context, egui::Id) {
    (ui.ctx().clone(), ui.next_auto_id().with("typed"))
}

/// `typed` if it was read as this very value, else `otherwise`.
fn typed_or(
    ctx: &egui::Context,
    key: egui::Id,
    same: impl Fn(f64) -> bool,
    otherwise: impl FnOnce() -> String,
) -> String {
    ctx.data(|d| d.get_temp::<String>(key))
        .filter(|t| read(t).is_some_and(&same))
        .unwrap_or_else(otherwise)
}

fn keep(ctx: &egui::Context, key: egui::Id, text: &str) -> Option<f64> {
    let value = read(text)?;
    ctx.data_mut(|d| d.insert_temp(key, text.trim().to_string()));
    Some(value)
}

/// Whether `typed` means the stored value. Whole numbers take no fractions.
fn means<N: Numeric>(typed: f64, stored: f64) -> bool {
    N::from_f64(typed) == N::from_f64(stored) && (!N::INTEGRAL || typed == stored)
}

/// A drag field for `value`; use instead of `DragValue::new`, just before it is
/// added to `ui`.
pub fn drag<'a, N: Numeric>(ui: &egui::Ui, value: &'a mut N) -> DragValue<'a> {
    let (ctx, key) = memory(ui);
    let parse = ctx.clone();
    DragValue::new(value)
        .custom_formatter(move |x, _| {
            typed_or(&ctx, key, |t| means::<N>(t, x), || shortest(N::from_f64(x)))
        })
        .custom_parser(move |text| keep(&parse, key, text))
}

/// A slider, its number shown as in [`drag`].
pub fn slider<'a, N: Numeric>(
    ui: &egui::Ui,
    value: &'a mut N,
    range: RangeInclusive<N>,
) -> Slider<'a> {
    let (ctx, key) = memory(ui);
    let parse = ctx.clone();
    Slider::new(value, range)
        .custom_formatter(move |x, _| {
            typed_or(&ctx, key, |t| means::<N>(t, x), || shortest(N::from_f64(x)))
        })
        .custom_parser(move |text| keep(&parse, key, text))
}

/// A fraction held as `f32`, shown and typed in percent. Given to the
/// formatter and parser of a drag field or slider over that fraction.
pub fn percent_text(fraction: f64) -> String {
    let stored = fraction as f32;
    shortest_where(fraction * 100.0, |p| (p / 100.0) as f32 == stored)
}

/// A drag field over a fraction that reads and writes percent.
pub fn percent<'a>(ui: &egui::Ui, fraction: &'a mut f32) -> DragValue<'a> {
    let (ctx, key) = memory(ui);
    let parse = ctx.clone();
    DragValue::new(fraction)
        .custom_formatter(move |x, _| {
            let stored = x as f32;
            typed_or(
                &ctx,
                key,
                |p| (p / 100.0) as f32 == stored,
                || percent_text(x),
            )
        })
        .custom_parser(move |text| {
            keep(&parse, key, text.trim().trim_end_matches('%')).map(|p| p / 100.0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_precision_values_show_without_float_noise() {
        assert_eq!(shortest(0.15_f32), "0.15");
        assert_eq!(shortest(15.0_f32), "15");
        assert_eq!(shortest(0.1_f32 + 0.2_f32), "0.3");
        assert_eq!(percent_text(f64::from(0.15_f32)), "15");
        assert_eq!(percent_text(f64::from((15.0_f64 / 100.0) as f32)), "15");
        assert_eq!(percent_text(f64::from(0.123_456_f32)), "12.3456");
    }

    #[test]
    fn double_precision_values_lose_nothing() {
        for x in [
            0.1,
            1.0 / 3.0,
            15.000_001,
            2.8e-9,
            72000.0,
            -0.000_000_123_456_789,
            1.000_000_01,
            f64::MAX,
            f64::MIN_POSITIVE,
            5e-324,
        ] {
            assert_eq!(shortest(x).parse::<f64>(), Ok(x), "{x:e}");
        }
        assert_eq!(shortest(1.000_000_01_f64), "1.00000001");
        assert_eq!(shortest(2.8e-9_f64), "2.8e-9");
        assert_eq!(shortest(72000.0_f64), "72000");
        assert_eq!(shortest(0.0_f64), "0");
        assert_eq!(shortest(7_u32), "7");
    }

    #[test]
    fn every_single_precision_text_reads_back() {
        let mut bits = 1_u32;
        while bits < f32::MAX.to_bits() {
            let v = f32::from_bits(bits);
            let text = shortest(v);
            assert_eq!(text.parse::<f64>().map(|x| x as f32), Ok(v), "{text}");
            bits = bits.wrapping_add(7_654_321);
        }
    }

    #[test]
    fn typed_text_is_read_as_typed() {
        assert_eq!(read(" 1.50e1 "), Some(15.0));
        assert_eq!(read("\u{2212}2"), Some(-2.0));
        assert_eq!(read("inf"), None);
        assert!(means::<f32>(15.0, f64::from(15.0_f32)));
        assert!(!means::<u32>(3.7, 3.0));
    }
}
