//! `app`: functions of the running application. They are declared here, so
//! that one reference documents everything; the application carries them out.

use super::*;
use crate::convert::to_dynamic;
use rhai::ImmutableString;
use serde_json::json;

fn call<H: Host>(c: &Ctx<H>, name: &str, args: Vec<Value>) -> Fallible<Dynamic> {
    c.host(|h| h.app(name, &args)).map(|v| to_dynamic(&v))
}

pub(crate) fn register<H: Host>(r: &mut Reg, ctx: &Ctx<H>) {
    macro_rules! f {
        ($signature:literal, $about:literal, $example:literal, |$($a:ident : $t:ty),*| $args:expr) => {{
            let c = ctx.clone();
            let name = r.note($signature, $about, $example);
            r.engine.register_fn(name, move |_: AppObj $(, $a: $t)*| -> Fallible<Dynamic> {
                let args: Vec<Value> = $args;
                call(&c, name, args)
            });
        }};
        // `||` is a single token, which the arm above cannot take apart.
        ($signature:literal, $about:literal, $example:literal, || $args:expr) => {
            f!($signature, $about, $example, | | $args)
        };
    }
    type S = ImmutableString;
    fn text(s: &ImmutableString) -> Value {
        Value::String(s.to_string())
    }
    f!(
        "command(name)",
        "Runs a menu or toolbar command by name; app.commands() lists them.",
        "app.command(\"autoscale\");",
        |name: S| vec![text(&name)]
    );
    f!(
        "commands() -> array",
        "The names app.command accepts.",
        "print(app.commands());",
        || vec![]
    );
    f!(
        "selection() -> array",
        "The selected entities as #{kind, id}.",
        "for e in app.selection() { print(e.id); }",
        || vec![]
    );
    f!(
        "select(kind, id)",
        "Selects one entity.",
        "app.select(\"node\", 5);",
        |kind: S, i: i64| vec![text(&kind), json!(i)]
    );
    f!(
        "select_add(kind, id)",
        "Adds an entity to the selection.",
        "app.select_add(\"node\", 6);",
        |kind: S, i: i64| vec![text(&kind), json!(i)]
    );
    f!(
        "clear_selection()",
        "Empties the selection.",
        "app.clear_selection();",
        || vec![]
    );
    f!(
        "activate(kind, id)",
        "Makes a set, material, property, group or output set the active one.",
        "app.activate(\"loadset\", 1);",
        |kind: S, i: i64| vec![text(&kind), json!(i)]
    );
    f!(
        "set_visible(kind, id, shown)",
        "Shows or hides one entity.",
        "app.set_visible(\"node\", 3, false);",
        |kind: S, i: i64, on: bool| vec![text(&kind), json!(i), json!(on)]
    );
    f!(
        "view(name)",
        "Standard view: iso, top, bottom, front, back, left, right, dimetric, trimetric.",
        "app.view(\"top\");",
        |name: S| vec![text(&name)]
    );
    f!(
        "style(name)",
        "Render style: shaded-edges, shaded, wire, hidden.",
        "app.style(\"wire\");",
        |name: S| vec![text(&name)]
    );
    f!("show(item, on)", "Turns part of the display on or off: nodes, elements, node-labels, element-labels, loads, constraints, coord-systems, view-axes, legend, perspective.", "app.show(\"node-labels\", true);", |item: S, on: bool| vec![text(&item), json!(on)]);
    f!(
        "fit()",
        "Fits the model to the graphics window.",
        "app.fit();",
        || vec![]
    );
    f!(
        "output_set(set)",
        "Makes an output set the one shown.",
        "app.output_set(1);",
        |n: i64| vec![json!(n)]
    );
    f!(
        "contour(set, vector)",
        "Contours a vector of an output set.",
        "app.contour(1, \"T3 Translation\");",
        |n: i64, v: S| vec![json!(n), text(&v)]
    );
    f!(
        "contour_off()",
        "Turns the contour off.",
        "app.contour_off();",
        || vec![]
    );
    f!(
        "deform_off()",
        "Draws the undeformed shape.",
        "app.deform_off();",
        || vec![]
    );
    f!(
        "run_checks() -> array",
        "Runs every strength check of the document and returns #{id, name, margin, entity, error}.",
        "for c in app.run_checks() { print(c.name); }",
        || vec![]
    );
    {
        let c = ctx.clone();
        let name = r.note(
            "run_analysis(analysis) -> status",
            "Runs an analysis and waits for it; the same as solve.run.",
            "app.run_analysis(1);",
        );
        r.engine.register_fn(
            name,
            move |ncc: rhai::NativeCallContext, _: AppObj, n: i64| {
                super::object::run_analysis(&c, &ncc, n, 0.0, None)
            },
        );
    }
    {
        let c = ctx.clone();
        let name = r.note(
            "deform(scale)",
            "Draws the deformed shape; scale 0 picks one automatically.",
            "app.deform(50.0);",
        );
        r.engine.register_fn(
            name,
            move |_: AppObj, scale: Dynamic| -> Fallible<Dynamic> {
                let scale = number(&scale, "scale")?;
                call(&c, "deform", vec![json!(scale)])
            },
        );
    }
    // Paths are checked here, before the application sees them.
    for (signature, about, example, write) in [
        (
            "capture(path)",
            "Saves a picture (PNG) of the graphics window. Needs the window.",
            "app.capture(\"view.png\");",
            true,
        ),
        (
            "capture_window(path)",
            "Saves a picture (PNG) of the whole window. Needs the window.",
            "app.capture_window(\"window.png\");",
            true,
        ),
        (
            "load_checks(path)",
            "Reads strength check definitions (.checks), replacing the document's.",
            "app.load_checks(\"wing.checks\");",
            false,
        ),
    ] {
        let c = ctx.clone();
        let name = r.note(signature, about, example);
        r.engine.register_fn(
            name,
            move |_: AppObj, p: ImmutableString| -> Fallible<Dynamic> {
                let path = c.path(&p, write)?;
                call(&c, name, vec![json!(path.to_string_lossy())])
            },
        );
    }
}
