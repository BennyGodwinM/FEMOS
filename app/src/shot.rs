//! `--show` sets the window up in a given state and `--shot` saves a picture of
//! it, so the interface can be checked without driving it by hand.

use crate::commands::{self, Command};
use crate::dialogs::preferences::{Preferences, Tab};
use crate::entity::{EntityRef, Kind};
use crate::gfx::config::{ConversionChoice, DisplayMode, MapChoice, SelectMode, View, ViewItem};
use crate::interop::Format;
use crate::panes::analysis_manager::Tab as Tab2;
use crate::panes::entity_editor::draft::DraftKind;
use crate::post::anim::Mode;
use crate::post::Action;
use crate::settings::Pane;
use crate::state::AppState;
use crate::viewport::Range;
use crate::viewport::{DeformScale, Scripted};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq, Debug)]
pub enum Show {
    Prefs(Tab),
    Menu(String),
    Select(Kind, u32),
    Pane(Pane),
    About,
    Export(Format),
    Orient(View),
    Mode(DisplayMode),
    Set(ViewItem, bool),
    Pick(SelectMode),
    Contour(u32, String),
    Post(PostShow),
    Draft(DraftKind),
    Strength(crate::panes::strength::Script),
    Deform(DeformScale),
    Add(Kind, u32),
    Hide(Kind, u32),
    Mouse(Scripted),
    /// The Analysis Manager, on an analysis, a tab of it, or the job log.
    Analyses(crate::panes::analysis_manager::Tab, Option<u32>),
    ViewSelect,
    /// A geometry scenario.
    Geom(String),
    /// A Gmsh scenario.
    Gmsh(String),
    /// A dialog of `tools`.
    Tool(String),
    /// A solved case of an analysis type.
    Study(String),
    /// A meshing tool scenario.
    Mesh(String),
    Script(crate::script::Show),
    /// The recovery dialog, listing what the recovery folder holds.
    Recovery,
    /// A window-arrangement state.
    Dock(crate::dock::shot::Show),
}

/// Post-processing states.
#[derive(Clone, PartialEq, Debug)]
pub enum PostShow {
    Bands(u32),
    Map(MapChoice),
    /// How elemental values become nodal ones; `None` shows element values.
    Convert(Option<ConversionChoice>),
    Markers(bool),
    /// The criteria plot, failing above the limit when one is given.
    Criteria(Option<f64>),
    Vectors(crate::post::vectorplot::VectorKind),
    /// Freebody of the elements from the first id to the last.
    Freebody(u32, u32),
    Corners,
    Range(f64, f64),
    /// Paused at this frame (from 1) of a single-set or multi-set animation.
    Frame(Mode, usize),
    /// The Data Table's results mode, listing all nodes or all elements.
    Table {
        elements: bool,
    },
    Summary,
    /// Height of the bottom panes in points.
    Bottom(f32),
    Csv(PathBuf),
}

fn parse_post(parts: &[&str]) -> Option<PostShow> {
    use PostShow as P;
    let number = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite());
    let frame = |s: &str| s.parse::<usize>().ok().filter(|k| *k > 0);
    Some(match parts {
        ["bands", n] => P::Bands(n.parse().ok().filter(|n| *n <= 64)?),
        ["map", key] => P::Map(MapChoice::from_key(key)?),
        ["convert", "none"] => P::Convert(None),
        ["convert", key] => P::Convert(Some(ConversionChoice::from_key(key)?)),
        ["corners"] => P::Corners,
        ["markers", "on"] => P::Markers(true),
        ["markers", "off"] => P::Markers(false),
        ["criteria"] => P::Criteria(None),
        ["criteria", limit] => P::Criteria(Some(number(limit)?)),
        ["vectors", key] => P::Vectors(crate::post::vectorplot::VectorKind::from_key(key)?),
        ["freebody", range] => {
            let (a, b) = range.split_once('-')?;
            P::Freebody(a.parse().ok()?, b.parse().ok()?)
        }
        ["range", lo, hi] => P::Range(number(lo)?, number(hi)?),
        ["anim", k] => P::Frame(Mode::Single, frame(k)?),
        ["anim-sets", k] => P::Frame(Mode::Sets, frame(k)?),
        ["table", "results"] => P::Table { elements: false },
        ["table", "results", "elements"] => P::Table { elements: true },
        ["summary"] => P::Summary,
        ["bottom", h] => P::Bottom(number(h).filter(|h| (60.0..=2000.0).contains(h))? as f32),
        ["csv", path] => P::Csv(PathBuf::from(path)),
        _ => return None,
    })
}

fn apply_post(s: &mut AppState, what: &PostShow) {
    match what {
        PostShow::Bands(n) => s.settings.graphics.view.contour_levels = *n,
        PostShow::Map(m) => s.settings.graphics.view.contour_map = *m,
        PostShow::Convert(c) => {
            s.settings.graphics.view.contour_average = c.is_some();
            if let Some(c) = c {
                s.settings.graphics.view.contour_conversion = *c;
            }
        }
        PostShow::Corners => s.settings.graphics.view.contour_corners = true,
        PostShow::Markers(on) => s.settings.post.show_markers = *on,
        PostShow::Criteria(limit) => {
            if let Some(limit) = limit {
                s.settings.post.criteria_upper = *limit;
            }
            commands::dispatch(s, Command::Post(Action::ToggleCriteria));
        }
        PostShow::Vectors(kind) => {
            s.settings.post.vector_quantity = *kind;
            commands::dispatch(s, Command::Post(Action::ToggleVectors));
        }
        PostShow::Freebody(first, last) => {
            s.doc.selection.items = (*first..=*last)
                .filter(|id| s.doc.model.elements.contains_key(id))
                .map(|id| EntityRef::new(Kind::Element, id))
                .collect();
            commands::dispatch(s, Command::Post(Action::ToggleFreebody));
            s.doc.selection.items.clear();
        }
        PostShow::Range(lo, hi) => {
            if let Some(v) = s.viewport_mut() {
                v.display.range = Range::Manual(*lo, *hi);
            }
        }
        PostShow::Frame(mode, k) => {
            if let Some(v) = s.viewport_mut() {
                v.animate(*mode);
                v.player.playing = false;
                v.player.frame = k - 1;
            }
        }
        PostShow::Table { elements } => {
            s.table.results.on = true;
            s.table.results.all = true;
            s.table.results.elements = *elements;
            s.settings.layout.activate(Pane::DataTable);
        }
        PostShow::Summary => commands::dispatch(s, Command::Post(Action::Summary)),
        PostShow::Bottom(h) => s.settings.layout.arrangement.set_extent(
            Pane::Messages,
            crate::dock::model::Axis::Column,
            *h,
            false,
        ),
        PostShow::Csv(path) => {
            commands::dispatch(s, Command::Post(Action::SaveResultsCsvPath(path.clone())))
        }
    }
}

/// Parses a comma-separated `--show` list.
pub fn parse_show(list: &str) -> Result<Vec<Show>, String> {
    list.split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|s| parse_one(s.trim()))
        .collect()
}

fn strength_script(parts: &[&str]) -> Option<crate::panes::strength::Script> {
    use crate::panes::strength::Script;
    Some(match parts {
        ["run"] => Script::Run,
        ["edit", id] => Script::Edit(id.parse().ok()?),
        ["select", id] => Script::Select(id.parse().ok()?),
        ["calc", key] => Script::Calculator((*key).to_string()),
        ["report", path] => Script::Report((*path).to_string()),
        _ => return None,
    })
}

fn parse_one(spec: &str) -> Result<Show, String> {
    let bad = || format!("unknown --show item '{spec}'");
    let parts: Vec<&str> = spec.split(':').collect();
    match parts.as_slice() {
        ["prefs"] => Ok(Show::Prefs(Tab::Appearance)),
        ["prefs", tab] => Tab::from_key(tab).map(Show::Prefs).ok_or_else(bad),
        ["menu", name] => {
            let found = crate::menus::MENUS
                .iter()
                .find(|m| m.eq_ignore_ascii_case(name));
            found.map(|m| Show::Menu((*m).to_string())).ok_or_else(bad)
        }
        ["select", kind, id] => match (Kind::from_key(kind), id.parse()) {
            (Some(k), Ok(id)) => Ok(Show::Select(k, id)),
            _ => Err(bad()),
        },
        ["pane", name] => Pane::from_key(name).map(Show::Pane).ok_or_else(bad),
        ["checks", path] => Ok(Show::Strength(crate::panes::strength::Script::Load(
            (*path).to_string(),
        ))),
        ["strength", rest @ ..] => strength_script(rest).map(Show::Strength).ok_or_else(bad),
        ["draft", key] => DraftKind::ALL
            .into_iter()
            .find(|k| k.key() == *key)
            .map(Show::Draft)
            .ok_or_else(bad),
        ["bands" | "map" | "convert" | "corners" | "markers" | "range" | "anim" | "anim-sets"
        | "table" | "summary" | "bottom" | "csv" | "criteria" | "vectors" | "freebody", ..] => {
            parse_post(&parts).map(Show::Post).ok_or_else(bad)
        }
        ["script", rest @ ..] => crate::script::Show::parse(rest)
            .map(Show::Script)
            .ok_or_else(bad),
        ["gmsh", name] if crate::gmsh::shot::known(name) => Ok(Show::Gmsh((*name).to_string())),
        ["about"] => Ok(Show::About),
        ["tool", name] if crate::tools::shot::SCENARIOS.contains(name) => {
            Ok(Show::Tool((*name).to_string()))
        }
        ["view", key] => View::from_key(key).map(Show::Orient).ok_or_else(bad),
        ["mode", key] => DisplayMode::from_key(key).map(Show::Mode).ok_or_else(bad),
        ["contour", set, vector] => match set.parse() {
            Ok(set) if !vector.is_empty() => Ok(Show::Contour(set, (*vector).to_string())),
            _ => Err(bad()),
        },
        ["deform", "auto"] => Ok(Show::Deform(DeformScale::Auto)),
        ["deform", scale] => match scale.parse::<f32>() {
            Ok(f) if f.is_finite() => Ok(Show::Deform(DeformScale::Factor(f))),
            _ => Err(bad()),
        },
        ["labels", "nodes"] => Ok(Show::Set(ViewItem::NodeLabels, true)),
        ["labels", "elements"] => Ok(Show::Set(ViewItem::ElementLabels, true)),
        ["on", key] => ViewItem::from_key(key)
            .map(|i| Show::Set(i, true))
            .ok_or_else(bad),
        ["off", key] => ViewItem::from_key(key)
            .map(|i| Show::Set(i, false))
            .ok_or_else(bad),
        ["pick", key] => SelectMode::from_key(key).map(Show::Pick).ok_or_else(bad),
        ["add", kind, id] => match (Kind::from_key(kind), id.parse()) {
            (Some(k), Ok(id)) => Ok(Show::Add(k, id)),
            _ => Err(bad()),
        },
        ["hide", kind, id] => match (Kind::from_key(kind), id.parse()) {
            (Some(k), Ok(id)) => Ok(Show::Hide(k, id)),
            _ => Err(bad()),
        },
        ["click", x, y] => fractions([x, y])
            .map(|p| Show::Mouse(Scripted::Click(p)))
            .ok_or_else(bad),
        ["box", x0, y0, x1, y1] => fractions([x0, y0, x1, y1])
            .map(|p| Show::Mouse(Scripted::Box(p)))
            .ok_or_else(bad),
        ["viewselect"] => Ok(Show::ViewSelect),
        ["analysis-manager"] => Ok(Show::Analyses(Tab2::Setup, None)),
        ["analysis-manager", id] => id
            .parse()
            .map(|id| Show::Analyses(Tab2::Setup, Some(id)))
            .map_err(|_| bad()),
        ["deck-text", id] => id
            .parse()
            .map(|id| Show::Analyses(Tab2::Text, Some(id)))
            .map_err(|_| bad()),
        ["preview", id] => id
            .parse()
            .map(|id| Show::Analyses(Tab2::Preview, Some(id)))
            .map_err(|_| bad()),
        ["jobs"] => Ok(Show::Analyses(Tab2::Jobs, None)),
        ["mesh", name] if crate::meshing::shot::SCENARIOS.contains(name) => {
            Ok(Show::Mesh((*name).to_string()))
        }
        ["geom", "form", key] => Ok(Show::Geom(format!("form:{key}"))),
        ["geom", name] if crate::geometry::shot::known(name) => Ok(Show::Geom((*name).to_string())),
        ["study", name] if crate::charting::shot::SCENARIOS.contains(name) => {
            Ok(Show::Study((*name).to_string()))
        }
        ["recovery"] => Ok(Show::Recovery),
        ["dock", rest @ ..] => crate::dock::shot::Show::parse(rest)
            .map(Show::Dock)
            .ok_or_else(bad),
        // Held open like a menu: the toolbar show/hide list, and the icon sheet.
        ["toolbars"] => Ok(Show::Menu("toolbars".into())),
        ["icons"] => Ok(Show::Menu("icons".into())),
        // Every styled component in every state, to check the look.
        ["components"] => Ok(Show::Menu("components".into())),
        ["export-nastran"] => Ok(Show::Export(Format::Nastran)),
        ["export-calculix"] => Ok(Show::Export(Format::CalculiX)),
        _ => Err(bad()),
    }
}

/// Applies the requested state. Returns the menu to hold open, if any.
pub fn apply(s: &mut AppState, shows: &[Show]) -> Option<String> {
    let mut menu = None;
    for show in shows {
        match show {
            Show::Prefs(tab) => {
                let mut p = Preferences::new(&s.settings);
                p.tab = *tab;
                s.prefs = Some(p);
            }
            Show::Menu(name) => menu = Some(name.clone()),
            Show::Select(kind, id) => {
                let r = EntityRef::new(*kind, *id);
                if crate::entity::exists(&s.doc, r) {
                    commands::dispatch(s, Command::Edit(r));
                } else {
                    s.log.error(format!("--show: {} does not exist.", r.name()));
                }
            }
            Show::Pane(p) => s.settings.layout.activate(*p),
            Show::Strength(what) => crate::panes::strength::script(s, what),
            Show::Script(what) => what.apply(s),
            Show::About => s.about_open = true,
            Show::Export(f) => commands::dispatch(s, Command::Export(*f)),
            Show::Orient(v) => commands::dispatch(s, Command::Orient(*v)),
            Show::Mode(m) => s.settings.graphics.view.display_mode = *m,
            Show::Set(item, on) => *item.flag(&mut s.settings.graphics.view) = *on,
            Show::Pick(k) => s.settings.graphics.view.select_mode = *k,
            Show::Contour(set, vector) => {
                let found = (*set as usize)
                    .checked_sub(1)
                    .and_then(|i| s.doc.results.sets.get(i));
                if found.and_then(|r| r.vector(vector)).is_none() {
                    s.log.error(format!(
                        "--show: output set {set} has no vector '{vector}'."
                    ));
                } else if let Some(v) = s.viewport_mut() {
                    v.display.output_set = Some(*set);
                    v.display.vector = Some(vector.clone());
                    v.display.contour = true;
                }
            }
            Show::Post(what) => apply_post(s, what),
            Show::Draft(kind) => commands::dispatch(s, Command::NewDraft(*kind)),
            Show::Deform(scale) => {
                if let Some(v) = s.viewport_mut() {
                    v.display.deform = true;
                    v.display.deform_scale = *scale;
                }
            }
            Show::Add(kind, id) | Show::Hide(kind, id) => {
                let r = EntityRef::new(*kind, *id);
                if !crate::entity::exists(&s.doc, r) {
                    s.log.error(format!("--show: {} does not exist.", r.name()));
                } else if matches!(show, Show::Hide(..)) {
                    s.doc.hidden.insert(r);
                } else {
                    s.doc.selection.items.insert(r);
                    s.doc.selection.primary.get_or_insert(r);
                }
            }
            Show::Mouse(m) => {
                if let Some(v) = s.viewport_mut() {
                    v.script(*m);
                }
            }
            Show::ViewSelect => commands::dispatch(s, Command::ViewSelect),
            Show::Analyses(tab, id) => {
                s.solve.pane.open = true;
                s.solve.pane.tab = *tab;
                match id {
                    Some(id) if !s.doc.model.analyses.contains_key(id) => {
                        s.log
                            .error(format!("--show: analysis {id} does not exist."));
                    }
                    Some(id) => s.solve.pane.selected = Some(*id),
                    None => {}
                }
            }
            Show::Mesh(name) => crate::meshing::shot::scenario(s, name),
            Show::Geom(name) => crate::geometry::shot::scenario(s, name),
            Show::Gmsh(name) => crate::gmsh::shot::scenario(s, name),
            Show::Tool(name) => crate::tools::shot::scenario(s, name),
            Show::Study(name) => crate::charting::shot::scenario(s, name),
            Show::Dock(what) => what.apply(s),
            Show::Recovery => match &mut s.recovery {
                Some(r) => r.dialog = true,
                None => s.log.error("--show: no recovery folder to list."),
            },
        }
    }
    menu
}

/// Window positions as fractions, 0 to 1 from the top left corner.
fn fractions<const N: usize>(text: [&&str; N]) -> Option<[f32; N]> {
    let mut out = [0.0; N];
    for (v, t) in out.iter_mut().zip(text) {
        *v = t.parse().ok().filter(|v| (0.0..=1.0).contains(v))?;
    }
    Some(out)
}

/// Frames drawn before the picture is asked for, and the least time waited.
const SETTLE_FRAMES: u32 = 12;
const SETTLE_TIME: Duration = Duration::from_millis(700);
const GIVE_UP: Duration = Duration::from_secs(30);

pub struct Shot {
    path: PathBuf,
    frames: u32,
    started: Option<Instant>,
    requested: bool,
    image: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    /// Set when the picture could not be taken; the process then exits non-zero.
    pub failed: Arc<Mutex<Option<String>>>,
}

impl Shot {
    pub fn new(path: PathBuf, failed: Arc<Mutex<Option<String>>>) -> Self {
        Shot {
            path,
            frames: 0,
            started: None,
            requested: false,
            image: Arc::default(),
            failed,
        }
    }

    /// Call once per frame. Returns true when finished and the window should close.
    pub fn step(&mut self, ctx: &egui::Context) -> bool {
        ctx.request_repaint();
        self.frames += 1;
        let started = *self.started.get_or_insert_with(Instant::now);
        let image = self.image.lock().ok().and_then(|mut i| i.take());
        if let Some(image) = image {
            if let Err(e) = write_png(&self.path, &image) {
                self.fail(format!("cannot write {}: {e}", self.path.display()));
            }
            return true;
        }
        if !self.requested && self.frames >= SETTLE_FRAMES && started.elapsed() >= SETTLE_TIME {
            self.requested = true;
            let slot = self.image.clone();
            let wake = ctx.clone();
            ctx.request_screenshot(move |image| {
                if let Ok(mut s) = slot.lock() {
                    *s = Some(image);
                }
                wake.request_repaint();
            });
        }
        if started.elapsed() > GIVE_UP {
            self.fail("the window did not deliver a picture in time".into());
            return true;
        }
        false
    }

    fn fail(&self, why: String) {
        if let Ok(mut f) = self.failed.lock() {
            *f = Some(why);
        }
    }
}

pub(crate) fn write_png(path: &Path, image: &egui::ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let [w, h] = image.resolution();
    let mut bytes = Vec::new();
    let mut enc = png::Encoder::new(&mut bytes, w as u32, h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let data: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|p| [p.r(), p.g(), p.b()])
        .collect();
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&data).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    crate::safeio::write_atomic(path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_specs_parse() {
        let v = parse_show("prefs:solvers,menu:file,select:material:2,pane:data-table,about");
        assert_eq!(
            v,
            Ok(vec![
                Show::Prefs(Tab::Solvers),
                Show::Menu("File".into()),
                Show::Select(Kind::Material, 2),
                Show::Pane(Pane::DataTable),
                Show::About
            ])
        );
        assert!(parse_show("menu:nothing").is_err() && parse_show("select:material:x").is_err());
    }
}

#[cfg(test)]
mod viewport_specs {
    use super::*;

    #[test]
    fn post_and_draft_specs_parse_and_apply() {
        let list = "bands:8,map:viridis,convert:max,markers:off,range:-1:2,anim:3,table:results,draft:nodal-load,bottom:300";
        let shows = parse_show(list).unwrap_or_default();
        assert_eq!(shows.len(), 9);
        let mut s = AppState::new(Default::default(), None);
        apply(&mut s, &shows);
        assert_eq!(s.settings.graphics.view.contour_levels, 8);
        assert!(s.table.results.on && !s.settings.post.show_markers);
        for bad in [
            "bands:x",
            "map:none",
            "anim:0",
            "range:1",
            "draft:x",
            "table:nope",
        ] {
            assert!(parse_show(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn graphics_specs_parse() {
        let v = parse_show("view:top,mode:wire,contour:1:T3 Translation,deform:25,labels:nodes,add:node:5,click:0.5:0.5");
        assert_eq!(
            v,
            Ok(vec![
                Show::Orient(View::Top),
                Show::Mode(DisplayMode::Wireframe),
                Show::Contour(1, "T3 Translation".into()),
                Show::Deform(DeformScale::Factor(25.0)),
                Show::Set(ViewItem::NodeLabels, true),
                Show::Add(Kind::Node, 5),
                Show::Mouse(Scripted::Click([0.5, 0.5])),
            ])
        );
        for bad in [
            "view:up",
            "mode:solid",
            "contour:x:y",
            "deform:lots",
            "click:2:0",
            "box:0:0:1",
            "off:nothing",
        ] {
            assert!(parse_show(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn graphics_specs_apply() {
        let mut s = AppState::new(crate::settings::Settings::default(), None);
        commands::dispatch(&mut s, Command::OpenExample);
        let shows = parse_show("contour:1:T3 Translation,deform:auto,off:loads,select:element:1,add:node:5,hide:node:2");
        apply(&mut s, &shows.unwrap_or_default());
        assert!(!s.settings.graphics.view.show_loads);
        assert_eq!(s.doc.selection.items.len(), 2);
        assert_eq!(s.doc.hidden.len(), 1);
        assert!(s
            .viewport_mut()
            .is_some_and(|v| v.display.contour && v.display.deform));
    }
}
