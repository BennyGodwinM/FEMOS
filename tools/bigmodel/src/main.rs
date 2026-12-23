//! Scale-test tooling: generate large decks and time the Stressfield crates on them.

mod bench;
mod deck;
mod gen;
mod mem;

use std::process::ExitCode;

const USAGE: &str = "usage:
  bigmodel gen --model barrel|block --nodes 10k|100k|1M|5M --format bdf|inp --out FILE
               [--field small|large|free]   (bdf only, default small)
               [--solid hex8|tet10]         (block only, default hex8)
  bigmodel bench FILE [--json FILE] [--picks N]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("bigmodel: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let (command, rest) = args.split_first().ok_or(USAGE)?;
    let option = |name: &str| rest.iter().position(|a| a == name).and_then(|i| rest.get(i + 1)).map(String::as_str);
    let check = |known: &[&str]| match rest.iter().find(|a| a.starts_with("--") && !known.contains(&a.as_str())) {
        Some(a) => Err(format!("unknown option {a}\n{USAGE}")),
        None => Ok(()),
    };
    match command.as_str() {
        "gen" => {
            check(&["--model", "--nodes", "--format", "--out", "--field", "--solid"])?;
            gen::generate(&gen::Spec {
                model: option("--model").unwrap_or("barrel"),
                nodes: count(option("--nodes").unwrap_or("10k"))?,
                format: option("--format").unwrap_or("bdf"),
                field: option("--field").unwrap_or("small"),
                solid: option("--solid").unwrap_or("hex8"),
                out: option("--out").ok_or("--out is required")?.as_ref(),
            })
        }
        "bench" => {
            check(&["--json", "--picks"])?;
            let file = rest.first().filter(|a| !a.starts_with("--")).ok_or(USAGE)?;
            let picks = count(option("--picks").unwrap_or("1000"))?;
            bench::run(file.as_ref(), option("--json").map(std::path::Path::new), picks)
        }
        _ => Err(USAGE.to_string()),
    }
}

/// "10k", "1M", "5000".
fn count(text: &str) -> Result<usize, String> {
    let (digits, scale) = match text.chars().last() {
        Some('k' | 'K') => (&text[..text.len() - 1], 1_000),
        Some('m' | 'M') => (&text[..text.len() - 1], 1_000_000),
        _ => (text, 1),
    };
    digits
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_mul(scale))
        .filter(|&n| n > 0 && n <= 20_000_000)
        .ok_or_else(|| format!("bad count \"{text}\""))
}
