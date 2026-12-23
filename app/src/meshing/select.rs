//! Typed id lists: `1,5,10:20:2`.

/// The most ids one list may expand to.
const LIMIT: u64 = 10_000_000;

/// Ids in the order written. Items are separated by commas, spaces or
/// semicolons; `a:b` (or `a-b`) is a range and `a:b:s` steps by `s`. A range
/// may run downwards.
pub fn parse(text: &str) -> Result<Vec<u32>, String> {
    let mut out: Vec<u32> = Vec::new();
    let joined = text
        .replace(" :", ":")
        .replace(": ", ":")
        .replace(" -", "-")
        .replace("- ", "-");
    for item in joined
        .split([',', ';', ' ', '\t', '\n', '\r'])
        .filter(|t| !t.is_empty())
    {
        let bad = || format!("'{item}' is not an id or a range such as 10:20:2");
        let parts: Vec<&str> = item.split([':', '-']).map(str::trim).collect();
        let number = |t: &str| t.parse::<u32>().ok().filter(|v| *v > 0).ok_or_else(bad);
        match parts[..] {
            [a] => out.push(number(a)?),
            [a, b] | [a, b, _] => {
                let (a, b) = (number(a)?, number(b)?);
                let step = match parts.get(2) {
                    Some(s) => number(s)?,
                    None => 1,
                };
                let count = u64::from(a.abs_diff(b) / step) + 1;
                if count + out.len() as u64 > LIMIT {
                    return Err(format!("'{item}' makes more than {LIMIT} ids"));
                }
                let mut v = a;
                for i in 0..count {
                    out.push(v);
                    if i + 1 < count {
                        v = if a <= b { v + step } else { v - step };
                    }
                }
            }
            _ => return Err(bad()),
        }
        if out.len() as u64 > LIMIT {
            return Err(format!("the list makes more than {LIMIT} ids"));
        }
    }
    Ok(out)
}

/// The list written compactly, runs of consecutive ids as `a:b`. The order is kept.
pub fn format(ids: &[u32]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while let Some(&first) = ids.get(i) {
        let mut j = i;
        while ids
            .get(j + 1)
            .is_some_and(|&n| Some(n) == ids.get(j).and_then(|p| p.checked_add(1)))
        {
            j += 1;
        }
        if !out.is_empty() {
            out.push(',');
        }
        match ids.get(j) {
            Some(last) if j >= i + 2 => out.push_str(&format!("{first}:{last}")),
            _ => {
                out.push_str(&first.to_string());
                j = i;
            }
        }
        i = j + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_lists_parse() {
        assert_eq!(parse("1,5,10:20:2"), Ok(vec![1, 5, 10, 12, 14, 16, 18, 20]));
        assert_eq!(parse(" 4 - 6 ; 9"), Ok(vec![4, 5, 6, 9]));
        assert_eq!(parse("3:1, 7:8"), Ok(vec![3, 2, 1, 7, 8]));
        assert_eq!(parse("1:10:4"), Ok(vec![1, 5, 9]));
        assert_eq!(parse(""), Ok(Vec::new()));
        assert_eq!(parse("4294967295"), Ok(vec![u32::MAX]));
        assert_eq!(
            parse("4294967294:4294967295"),
            Ok(vec![u32::MAX - 1, u32::MAX])
        );
        for bad in [
            "0",
            "a",
            "1:",
            ":3",
            "1:5:0",
            "1:2:3:4",
            "-4",
            "4294967296",
            "1:4000000000",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn id_lists_format_and_read_back() {
        for (ids, text) in [
            (vec![1, 2, 3, 4, 7], "1:4,7"),
            (vec![4, 3, 2], "4,3,2"),
            (vec![5, 6], "5,6"),
            (vec![], ""),
        ] {
            assert_eq!(format(&ids), text);
            assert_eq!(parse(text), Ok(ids));
        }
    }
}
