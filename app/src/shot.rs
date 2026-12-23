//! `--show` sets the window up in a given state and `--shot` saves a picture of
//! it, so the interface can be checked without driving it by hand.

use crate::commands::{self, Command};
use crate::dialogs::preferences::{Preferences, Tab};
use crate::entity::{EntityRef, Kind};
use crate::settings::Pane;
use crate::state::AppState;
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
}

/// Parses a comma-separated `--show` list.
pub fn parse_show(list: &str) -> Result<Vec<Show>, String> {
    list.split(',').filter(|s| !s.trim().is_empty()).map(|s| parse_one(s.trim())).collect()
}

fn parse_one(spec: &str) -> Result<Show, String> {
    let bad = || format!("unknown --show item '{spec}'");
    let parts: Vec<&str> = spec.split(':').collect();
    match parts.as_slice() {
        ["prefs"] => Ok(Show::Prefs(Tab::Appearance)),
        ["prefs", tab] => Tab::from_key(tab).map(Show::Prefs).ok_or_else(bad),
        ["menu", name] => {
            let found = crate::menus::MENUS.iter().find(|m| m.eq_ignore_ascii_case(name));
            found.map(|m| Show::Menu((*m).to_string())).ok_or_else(bad)
        }
        ["select", kind, id] => match (Kind::from_key(kind), id.parse()) {
            (Some(k), Ok(id)) => Ok(Show::Select(k, id)),
            _ => Err(bad()),
        },
        ["pane", name] => Pane::from_key(name).map(Show::Pane).ok_or_else(bad),
        ["about"] => Ok(Show::About),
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
            Show::About => s.about_open = true,
        }
    }
    menu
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
        Shot { path, frames: 0, started: None, requested: false, image: Arc::default(), failed }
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

fn write_png(path: &Path, image: &egui::ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let [w, h] = image.resolution();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let data: Vec<u8> = image.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&data).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())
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
