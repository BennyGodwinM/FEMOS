//! Nastran number syntax: parsing and fixed-width formatting.

/// Parses an integer field: optional sign and digits.
pub(crate) fn parse_int(s: &str) -> Option<i64> {
    s.trim().parse::<i64>().ok()
}

/// Parses a real field, including `1.0+3`, `1.-3`, `1.0D3` and plain integers.
pub(crate) fn parse_real(s: &str) -> Option<f64> {
    let b = s.trim().as_bytes();
    let mut i = 0;
    let mut out = String::with_capacity(b.len() + 1);
    if matches!(b.first(), Some(b'+' | b'-')) {
        out.push(b[0] as char);
        i = 1;
    }
    let mut digits = 0;
    let mut point = false;
    while i < b.len() {
        match b[i] {
            c @ b'0'..=b'9' => {
                digits += 1;
                out.push(c as char);
            }
            b'.' if !point => {
                point = true;
                out.push('.');
            }
            _ => break,
        }
        i += 1;
    }
    if digits == 0 {
        return None;
    }
    // NASTRAN-95 decks write `10.4  +6`: blanks before a signed exponent.
    if point {
        let blanks = b[i..].iter().take_while(|&&c| c == b' ').count();
        if blanks > 0 && matches!(b.get(i + blanks), Some(b'+' | b'-')) {
            i += blanks;
        }
    }
    if i < b.len() {
        match b[i] {
            b'E' | b'e' | b'D' | b'd' => i += 1,
            // The short form `1.0+3` needs the decimal point.
            b'+' | b'-' if point => {}
            _ => return None,
        }
        out.push('e');
        if matches!(b.get(i), Some(b'+' | b'-')) {
            out.push(b[i] as char);
            i += 1;
        }
        let exp = &b[i..];
        if exp.is_empty() || !exp.iter().all(u8::is_ascii_digit) {
            return None;
        }
        exp.iter().for_each(|&c| out.push(c as char));
    }
    out.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// True when the field is written as a real (has a point or an exponent).
pub(crate) fn looks_real(s: &str) -> bool {
    parse_int(s).is_none() && parse_real(s).is_some()
}

/// Builds the text forms of `sign digits[0].digits[1..] * 10^exp`, shortest first choice.
fn render(negative: bool, scientific: &str, width: usize) -> Option<String> {
    let (mantissa, exp) = scientific.split_once('e')?;
    let exp: i32 = exp.parse().ok()?;
    let mut digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    while digits.len() > 1 && digits.ends_with('0') {
        digits.pop();
    }
    let sign = if negative { "-" } else { "" };

    // Plain decimal form.
    if exp >= -(width as i32) && exp <= width as i32 {
        let plain = if exp >= 0 {
            let whole = exp as usize + 1;
            if digits.len() <= whole {
                format!("{sign}{digits}{}.", "0".repeat(whole - digits.len()))
            } else {
                format!("{sign}{}.{}", &digits[..whole], &digits[whole..])
            }
        } else {
            format!("{sign}.{}{digits}", "0".repeat((-exp - 1) as usize))
        };
        if plain.len() <= width {
            return Some(plain);
        }
    }
    // Compact exponent form: 1.2345-7
    let exp_sign = if exp < 0 { '-' } else { '+' };
    let compact = format!(
        "{sign}{}.{}{exp_sign}{}",
        &digits[..1],
        &digits[1..],
        exp.unsigned_abs()
    );
    (compact.len() <= width).then_some(compact)
}

/// The most precise Nastran real that fits `width` characters. `None` for
/// non-finite values or when nothing fits.
pub(crate) fn format_real(v: f64, width: usize) -> Option<String> {
    if !v.is_finite() {
        return None;
    }
    if v == 0.0 {
        return Some("0.".to_string());
    }
    let negative = v < 0.0;
    let a = v.abs();
    if let Some(s) = render(negative, &format!("{a:e}"), width) {
        return Some(s);
    }
    (0..17usize)
        .rev()
        .find_map(|p| render(negative, &format!("{a:.p$e}"), width))
}

/// True when `text` reads back as `v` to 1e-6 relative.
pub(crate) fn close_enough(v: f64, text: &str) -> bool {
    parse_real(text).is_some_and(|r| (r - v).abs() <= 1e-6 * v.abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_table() {
        let ok = [
            ("1.0", 1.0),
            (".5", 0.5),
            ("1.", 1.0),
            ("1.0E3", 1000.0),
            ("1.0e3", 1000.0),
            ("1.0+3", 1000.0),
            ("1.-3", 0.001),
            ("1.0D3", 1000.0),
            ("1.0d-3", 0.001),
            ("-1.5-2", -0.015),
            ("+2.5+1", 25.0),
            ("7.85-9", 7.85e-9),
            ("42", 42.0),
            ("-42", -42.0),
            ("1E3", 1000.0),
            ("-.5", -0.5),
            ("1.5E+02", 150.0),
            ("  3.5 ", 3.5),
            ("10.4  +6", 10.4e6),
        ];
        for (text, want) in ok {
            let got = parse_real(text);
            assert!(
                got.is_some_and(|g| (g - want).abs() <= want.abs() * 1e-15),
                "{text}: {got:?}"
            );
        }
        for bad in [
            "", ".", "abc", "1.0.0", "1.0E", "1+3", "1.0+", "--1.", "1.0X3", "inf", "nan", "1 2",
            "E5", "1.e+x",
        ] {
            assert_eq!(parse_real(bad), None, "{bad}");
        }
        assert_eq!(parse_int("17"), Some(17));
        assert_eq!(parse_int("-3"), Some(-3));
        assert_eq!(parse_int("1."), None);
        assert!(looks_real("1.") && !looks_real("1") && !looks_real("UM"));
    }

    #[test]
    fn format_fits_and_is_precise() {
        assert_eq!(format_real(0.0, 8).as_deref(), Some("0."));
        assert_eq!(format_real(1.0, 8).as_deref(), Some("1."));
        assert_eq!(format_real(-0.5, 8).as_deref(), Some("-.5"));
        assert_eq!(format_real(210000.0, 8).as_deref(), Some("210000."));
        assert_eq!(format_real(7.85e-9, 8).as_deref(), Some("7.85-9"));
        assert_eq!(format_real(1.0e8, 8).as_deref(), Some("1.+8"));
        assert_eq!(format_real(f64::NAN, 8), None);
        let samples = [
            1.0 / 3.0,
            -2.0 / 3.0,
            12345678.9,
            -98765.4321,
            1.2345678e-7,
            -6.02214076e23,
            0.000123456789,
            9.9999999999,
            1e-300,
            -1e300,
            123456789012.0,
            0.1,
        ];
        for v in samples {
            for (w, tol) in [(8usize, 0.05), (16, 1e-8)] {
                let s = format_real(v, w).unwrap_or_default();
                assert!(s.len() <= w, "{v} -> {s}");
                let r = parse_real(&s).unwrap_or(f64::NAN);
                assert!((r - v).abs() <= tol * v.abs(), "{v} -> {s} -> {r}");
                assert!(s.contains('.'), "{s} must read as a real");
            }
        }
        let third = format_real(1.0 / 3.0, 16).unwrap_or_default();
        assert!((parse_real(&third).unwrap_or(0.0) - 1.0 / 3.0).abs() < 1e-14);
    }
}
