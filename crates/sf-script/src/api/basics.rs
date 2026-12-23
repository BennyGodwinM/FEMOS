//! Plain functions, and `log`.

use super::*;
use crate::{Level, API_VERSION};
use rhai::ImmutableString;
use std::time::{Duration, Instant};

/// Sleeps in short slices so that Stop and the time limit still work.
fn pause<H: Host>(ctx: &Ctx<H>, seconds: f64) -> Fallible<()> {
    let end =
        Instant::now().checked_add(Duration::try_from_secs_f64(seconds.max(0.0)).map_err(fail)?);
    while end.is_none_or(|e| Instant::now() < e) {
        if let Some(why) = ctx.halt() {
            return Err(Box::new(EvalAltResult::ErrorTerminated(
                Dynamic::from(why.to_string()),
                Position::NONE,
            )));
        }
        let left = end.map_or(Duration::from_millis(20), |e| {
            e.saturating_duration_since(Instant::now())
        });
        std::thread::sleep(left.min(Duration::from_millis(20)));
    }
    Ok(())
}

pub(crate) fn register<H: Host>(r: &mut Reg, ctx: &Ctx<H>) {
    def!(
        r,
        "api_version() -> string",
        "The scripting API version of this Stressfield.",
        "print(api_version());",
        || { crate::api_version_text() }
    );
    def!(
        r,
        "require_api(version)",
        "Ends the script with a clear message if this Stressfield's API cannot run one written for `version`. The `// stressfield-api:` header does the same before anything runs.",
        "require_api(\"1.0\");",
        |v: ImmutableString| -> Fallible<()> {
            let wanted = crate::parse_version(&v).ok_or_else(|| fail(format!("'{v}' is not an API version")))?;
            crate::supports(wanted).map_err(fail)
        }
    );
    def!(
        r,
        "api_major() -> int",
        "Major API version number.",
        "if api_major() == 1 { print(\"v1\"); }",
        || i64::from(API_VERSION.0)
    );
    def!(
        r,
        "dofs(digits) -> string",
        "Checks a set of degrees of freedom written as digits 1 to 6 and returns it in order.",
        "let d = dofs(\"321\"); // \"123\"",
        |s: ImmutableString| -> Fallible<String> {
            sf_model::Dofs::from_digits(&s)
                .map(|d| d.digits())
                .ok_or_else(|| fail(format!("'{s}' is not digits 1 to 6")))
        }
    );
    {
        let c = ctx.clone();
        def!(
            r,
            "sleep(seconds)",
            "Waits. Stop and the time limit still apply.",
            "sleep(0.5);",
            move |s: rhai::INT| pause(&c, s as f64)
        );
        let c = ctx.clone();
        r.engine
            .register_fn("sleep", move |s: rhai::FLOAT| pause(&c, s));
    }
}

pub(crate) fn register_log<H: Host>(r: &mut Reg, ctx: &Ctx<H>) {
    macro_rules! level {
        ($signature:literal, $about:literal, $example:literal, $level:expr) => {{
            let c = ctx.clone();
            def!(
                r,
                $signature,
                $about,
                $example,
                move |_: LogObj, text: Dynamic| c.host(|h| {
                    h.message($level, &text.to_string());
                    Ok(())
                })
            );
        }};
    }
    level!(
        "info(text)",
        "Writes an information line to the output.",
        "log.info(\"mesh built\");",
        Level::Info
    );
    level!(
        "warn(text)",
        "Writes a warning line.",
        "log.warn(\"no loads\");",
        Level::Warning
    );
    level!(
        "error(text)",
        "Writes an error line. The script goes on; use `throw` to stop it.",
        "log.error(\"bad input\");",
        Level::Error
    );
}
