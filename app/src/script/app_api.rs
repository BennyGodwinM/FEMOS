//! The application functions that need the window's state, and the names by
//! which commands are known to scripts.

use crate::commands::{self, Command};
use crate::entity::Kind;
use crate::gfx::config::{DisplayMode, SelectMode, View, ViewItem};
use crate::model_ops::PropKind;
use crate::post::Action as Post;
use crate::settings::Pane;
use crate::state::AppState;
use crate::viewport::{DeformScale, Viewport};
use serde_json::{json, Value};

fn prop_key(p: PropKind) -> &'static str {
    match p {
        PropKind::Rod => "rod",
        PropKind::Bar => "bar",
        PropKind::Beam => "beam",
        PropKind::Shell => "shell",
        PropKind::Laminate => "laminate",
        PropKind::Solid => "solid",
        PropKind::Shear => "shear",
        PropKind::Spring => "spring",
        PropKind::Bush => "bush",
    }
}

/// Every command a script may run by name. Commands that open a dialog, write
/// where the script chooses, start programs or change what a script may do are
/// left out on purpose; `io`, `results` and `file` cover files.
pub fn table() -> Vec<(String, Command)> {
    use Command as C;
    let mut out: Vec<(String, Command)> = Vec::new();
    let mut add = |name: &str, c: Command| out.push((name.to_string(), c));
    add("new", C::New);
    add("open_example", C::OpenExample);
    for k in [
        Kind::CoordSys,
        Kind::Node,
        Kind::Material,
        Kind::LoadSet,
        Kind::LoadCombination,
        Kind::ConstraintSet,
        Kind::Group,
    ] {
        add(&format!("new_{}", k.key()), C::Create(k));
    }
    for p in PropKind::ALL {
        add(&format!("new_property_{}", prop_key(p)), C::NewProperty(p));
    }
    add("copy_selected", C::CopySelected);
    add("delete_selected", C::DeleteSelected);
    for k in Kind::ALL {
        if k != Kind::OutputVector {
            add(&format!("delete_{}", k.key()), C::DeleteKind(k));
            add(&format!("select_all_{}", k.key()), C::SelectKind(k));
            add(&format!("list_{}", k.key()), C::List(k));
        }
    }
    add("toggle_visibility", C::ToggleVisibility);
    add("show_all", C::ShowAll);
    add("activate_selected", C::ActivateSelected);
    add("clear_selection", C::ClearSelection);
    add("new_view", C::NewView);
    add("close_view", C::CloseView);
    add("redraw", C::Redraw);
    add("autoscale", C::Autoscale);
    for v in View::ALL {
        add(&format!("orient_{}", v.key()), C::Orient(*v));
    }
    for m in DisplayMode::ALL {
        add(&format!("style_{}", m.key()), C::RenderStyle(*m));
    }
    for i in ViewItem::ALL {
        add(&format!("toggle_{}", i.key()), C::ToggleView(*i));
    }
    for k in SelectMode::ALL {
        add(&format!("pick_{}", k.key()), C::PickKind(*k));
    }
    for (name, a) in [
        ("toggle_deform", Post::ToggleDeform),
        ("toggle_contour", Post::ToggleContour),
        ("toggle_markers", Post::ToggleMarkers),
        ("toggle_animate", Post::ToggleAnimate),
        ("toggle_criteria", Post::ToggleCriteria),
        ("toggle_vectors", Post::ToggleVectors),
        ("toggle_freebody", Post::ToggleFreebody),
        ("next_frame", Post::StepFrame(1)),
        ("previous_frame", Post::StepFrame(-1)),
        ("next_set", Post::NextSet),
        ("previous_set", Post::PreviousSet),
        ("summary", Post::Summary),
    ] {
        add(&format!("post_{name}"), C::Post(a));
    }
    for p in Pane::ALL {
        add(&format!("pane_{}", p.key()), C::TogglePane(p));
    }
    add("reset_layout", C::ResetLayout);
    add("switch_theme", C::SwitchTheme);
    add("clear_messages", C::ClearMessages);
    out
}

pub fn command_names() -> Vec<String> {
    table().into_iter().map(|t| t.0).collect()
}

pub fn name_of(cmd: &Command) -> Option<String> {
    table().into_iter().find(|t| t.1 == *cmd).map(|t| t.0)
}

fn view(s: &mut AppState) -> Result<&mut Viewport, String> {
    s.viewport_mut()
        .ok_or_else(|| "there is no graphics window".into())
}

fn text(args: &[Value], i: usize) -> &str {
    args.get(i).and_then(Value::as_str).unwrap_or_default()
}

fn set_number(s: &AppState, args: &[Value]) -> Result<u32, String> {
    let n = args.first().and_then(Value::as_u64).unwrap_or(0);
    u32::try_from(n)
        .ok()
        .filter(|n| *n >= 1 && (*n as usize) <= s.doc.results.sets.len())
        .ok_or_else(|| {
            format!(
                "there is no output set {n}; there are {}",
                s.doc.results.sets.len()
            )
        })
}

/// Runs a function on the application. `s.doc` is the script's document.
/// `replaced` is set when a command throws the model away.
pub fn call(
    s: &mut AppState,
    name: &str,
    args: &[Value],
    replaced: &mut bool,
) -> Result<Value, String> {
    match name {
        "command" => {
            let wanted = text(args, 0);
            let cmd = table()
                .into_iter()
                .find(|t| t.0 == wanted)
                .map(|t| t.1)
                .ok_or_else(|| {
                    format!("there is no command '{wanted}' (app.commands() lists them)")
                })?;
            if !cmd.enabled(s) {
                return Err(format!(
                    "'{wanted}' cannot run now: {}",
                    cmd.disabled_note()
                ));
            }
            let discards = matches!(cmd, Command::New | Command::OpenExample);
            let before = s.log.entries.len();
            // Without the unsaved-changes question: the script's changes can be undone.
            commands::run(s, cmd);
            *replaced |= discards;
            let mut errors = Vec::new();
            for e in s.log.entries.iter().skip(before) {
                if e.level == crate::log::Level::Error {
                    errors.push(e.text.trim().to_string());
                }
            }
            if errors.is_empty() {
                Ok(Value::Null)
            } else {
                Err(errors.join(" "))
            }
        }
        "view" => {
            let v = View::from_key(text(args, 0))
                .ok_or_else(|| format!("there is no view '{}'", text(args, 0)))?;
            view(s)?.set_view(v);
            Ok(Value::Null)
        }
        "style" => {
            let m = DisplayMode::from_key(text(args, 0))
                .ok_or_else(|| format!("there is no style '{}'", text(args, 0)))?;
            s.settings.graphics.view.display_mode = m;
            Ok(Value::Null)
        }
        "show" => {
            let item = ViewItem::from_key(text(args, 0))
                .ok_or_else(|| format!("there is no item '{}'", text(args, 0)))?;
            *item.flag(&mut s.settings.graphics.view) =
                args.get(1).and_then(Value::as_bool).unwrap_or(true);
            Ok(Value::Null)
        }
        "fit" => {
            view(s)?.fit();
            Ok(Value::Null)
        }
        "output_set" => {
            let n = set_number(s, args)?;
            s.doc.active.output_set = Some(n);
            view(s)?.display.output_set = Some(n);
            Ok(json!(n))
        }
        "contour" => {
            let n = set_number(s, args)?;
            let vector = text(args, 1).to_string();
            if s.doc
                .results
                .sets
                .get(n as usize - 1)
                .and_then(|r| r.vector(&vector))
                .is_none()
            {
                return Err(format!("output set {n} has no vector '{vector}'"));
            }
            let v = view(s)?;
            v.display.output_set = Some(n);
            v.display.vector = Some(vector);
            v.display.contour = true;
            Ok(Value::Null)
        }
        "contour_off" => {
            view(s)?.display.contour = false;
            Ok(Value::Null)
        }
        "deform" => {
            let scale = args.first().and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let v = view(s)?;
            v.display.deform = true;
            v.display.deform_scale = if scale == 0.0 {
                DeformScale::Auto
            } else {
                DeformScale::Factor(scale)
            };
            Ok(Value::Null)
        }
        "deform_off" => {
            view(s)?.display.deform = false;
            Ok(Value::Null)
        }
        _ => super::object::call(s, name, args, replaced),
    }
}
