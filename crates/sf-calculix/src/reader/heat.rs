//! Heat loads, amplitudes and the dynamic and heat procedures.

use super::{Reader, State, Touched};
use crate::deck::{self, Block};
use crate::{order, Error};
use sf_model::*;

/// What a load line is kept under, so that the function it follows stays with
/// it from step to step.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(super) enum Key {
    Cload(Id, u8),
    Pressure(Id, u8),
    Temperature(Id),
    Enforced(Id, u8),
    Cflux(Id),
    Dflux(Id, u8),
    Body(Id),
    Film(Id, u8),
    Radiate(Id, u8),
}

/// The dynamic and heat procedure of one step.
#[derive(Default)]
pub(super) struct Procedure {
    pub kind: Option<AnalysisKind>,
    pub settings: AnalysisSettings,
    /// Modes of a `*FREQUENCY, STORAGE=YES` step.
    pub stored_modes: Option<u32>,
}

impl State {
    /// Records, or forgets, the amplitude a load follows.
    pub(super) fn follow(&mut self, key: Key, amplitude: Option<&str>) {
        match amplitude {
            Some(a) => {
                self.amps.insert(key, a.to_ascii_uppercase());
            }
            None => {
                self.amps.remove(&key);
            }
        }
    }
}

impl Reader {
    /// `*AMPLITUDE` with a name and value pairs; any other form stays as text.
    pub(super) fn amplitude(&mut self, b: &Block) -> Result<(), Error> {
        let plain = b.params.iter().all(|p| p.0 == "NAME");
        let Some(name) = b.param("NAME").filter(|_| plain) else {
            self.keep(b);
            return Ok(());
        };
        let mut points: Vec<[f64; 2]> = Vec::new();
        for ref d in b.lines() {
            let fields = d.fields.iter().filter(|f| !f.is_empty()).count();
            for i in 0..fields / 2 {
                points.push([b.real(d, 2 * i)?, b.real(d, 2 * i + 1)?]);
            }
        }
        if points.is_empty() || points.windows(2).any(|w| w[1][0] < w[0][0]) {
            self.keep(b);
            return Ok(());
        }
        self.amplitudes.insert(
            name.to_ascii_uppercase(),
            (name.to_string(), points, b.text()),
        );
        Ok(())
    }

    /// `*CFLUX`, `*DFLUX`, `*FILM` and `*RADIATE`.
    pub(super) fn heat_block(
        &mut self,
        b: &Block,
        state: &mut State,
        touched: &mut Touched,
    ) -> Result<(), Error> {
        self.check_params(b, &["OP", "AMPLITUDE"]);
        let amplitude = b.param("AMPLITUDE").map(str::to_string);
        let amplitude = amplitude.as_deref();
        match b.keyword.as_str() {
            "CFLUX" => {
                if self.op_new(b, touched, "CFLUX") {
                    state.cflux.clear();
                }
                for ref d in b.lines() {
                    let dof = b.int(d, 1)?;
                    let value = b.real(d, 2)?;
                    if dof != 11 && dof != 0 {
                        let text = format!("*CFLUX\n{}", d.fields.join(", "));
                        self.keep_text("CFLUX", text);
                        continue;
                    }
                    for node in self.nodes_named(b, d, d.fields[0])? {
                        let slot = state.cflux.entry(node).or_default();
                        let first = touched.heat.insert(Key::Cflux(node));
                        *slot = if first { value } else { *slot + value };
                        state.follow(Key::Cflux(node), amplitude);
                    }
                }
            }
            keyword => {
                let (letter, what): (&str, &'static str) = match keyword {
                    "DFLUX" => ("S", "DFLUX"),
                    "FILM" => ("F", "FILM"),
                    _ => ("R", "RADIATE"),
                };
                if self.op_new(b, touched, what) {
                    match what {
                        "DFLUX" => {
                            state.dflux.clear();
                            state.body.clear();
                        }
                        "FILM" => state.film.clear(),
                        _ => state.radiate.clear(),
                    }
                }
                for ref d in b.lines() {
                    self.face_line(b, d, what, letter, amplitude, state, touched)?;
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn face_line(
        &mut self,
        b: &Block,
        d: &deck::DataLine,
        what: &'static str,
        letter: &str,
        amplitude: Option<&str>,
        state: &mut State,
        touched: &mut Touched,
    ) -> Result<(), Error> {
        use ElementKind::*;
        let label = d
            .fields
            .get(1)
            .map(|s| s.to_ascii_uppercase())
            .unwrap_or_default();
        let value = b.real(d, 2)?;
        let second = if what == "DFLUX" { 0.0 } else { b.real(d, 3)? };
        let mut unmapped = false;
        for id in self.elements_named(b, d, d.fields[0])? {
            let Some(kind) = self.model.elements.get(&id).map(|e| e.kind) else {
                unmapped = true;
                continue;
            };
            if what == "DFLUX" && label == "BF" {
                let slot = state.body.entry(id).or_default();
                let first = touched.heat.insert(Key::Body(id));
                *slot = if first { value } else { *slot + value };
                state.follow(Key::Body(id), amplitude);
                continue;
            }
            let shell = matches!(kind, Tria3 | Quad4 | Tria6 | Quad8);
            let number = label.strip_prefix(letter).and_then(|n| match n {
                "NEG" if shell => Some(1),
                "POS" if shell => Some(2),
                n => n.parse::<u8>().ok(),
            });
            let faces = if shell {
                2
            } else {
                order::solid_faces(kind).len()
            };
            let Some(face) = number.filter(|&n| n >= 1 && usize::from(n) <= faces) else {
                unmapped = true;
                continue;
            };
            match what {
                "DFLUX" => {
                    let key = Key::Dflux(id, face);
                    let slot = state.dflux.entry((id, face)).or_default();
                    let first = touched.heat.insert(key);
                    *slot = if first { value } else { *slot + value };
                    state.follow(key, amplitude);
                }
                "FILM" => {
                    // sink temperature, film coefficient
                    state.film.insert((id, face), (second, value));
                    state.follow(Key::Film(id, face), amplitude);
                }
                _ => {
                    // sink temperature, emissivity
                    state.radiate.insert((id, face), (second, value));
                    state.follow(Key::Radiate(id, face), amplitude);
                }
            }
        }
        if unmapped {
            self.keep_text(what, format!("*{what}\n{}", d.fields.join(", ")));
        }
        Ok(())
    }

    /// The face of a heat load as the model holds it: a node pair of a solid,
    /// or the side of a shell.
    pub(super) fn face_place(&self, element: Id, face: u8) -> (Option<(Id, Id)>, bool) {
        use ElementKind::*;
        match self.model.elements.get(&element) {
            Some(e) if matches!(e.kind, Tria3 | Quad4 | Tria6 | Quad8) => (None, face == 1),
            Some(e) => (
                order::face_pair(e.kind, &e.nodes, usize::from(face) - 1),
                false,
            ),
            None => (None, false),
        }
    }

    /// The procedure cards of dynamic and transient heat steps. `false` when
    /// the block is none of them.
    pub(super) fn procedure_block(
        &mut self,
        b: &Block,
        out: &mut Procedure,
    ) -> Result<bool, Error> {
        let first = b.lines().next();
        let field = |i: usize| -> Result<Option<f64>, Error> {
            match first {
                Some(ref d) => b.opt_real(d, i),
                None => Ok(None),
            }
        };
        let increments = |out: &mut Procedure| -> Result<Option<(f64, u32)>, Error> {
            let (Some(step), Some(period)) = (field(0)?, field(1)?) else {
                return Ok(None);
            };
            if !(step > 0.0 && period >= step) {
                return Ok(None);
            }
            out.settings.min_increment = field(2)?;
            out.settings.max_increment = field(3)?;
            let steps = (period / step).round().min(f64::from(u32::MAX));
            Ok(Some((step, steps as u32)))
        };
        match b.keyword.as_str() {
            "FREQUENCY"
                if b.param("STORAGE")
                    .is_some_and(|v| v.eq_ignore_ascii_case("YES")) =>
            {
                self.check_params(b, &["STORAGE", "SOLVER"]);
                out.stored_modes = Some(field(0)?.unwrap_or(1.0) as u32);
            }
            "MODAL DYNAMIC" if b.params.is_empty() => match increments(out)? {
                Some((time_step, steps)) => {
                    out.settings.min_increment = None;
                    out.settings.max_increment = None;
                    out.settings.method = DynamicMethod::Modal;
                    out.kind = Some(AnalysisKind::Transient {
                        time_step,
                        steps,
                        damping: 0.0,
                    });
                }
                None => self.keep(b),
            },
            "DYNAMIC" if !b.has("EXPLICIT") => {
                self.check_params(b, &["DIRECT", "SOLVER"]);
                match increments(out)? {
                    Some((time_step, steps)) => {
                        out.settings.method = DynamicMethod::Direct;
                        out.kind = Some(AnalysisKind::Transient {
                            time_step,
                            steps,
                            damping: 0.0,
                        });
                    }
                    None => self.keep(b),
                }
            }
            "HEAT TRANSFER" if !b.has("STEADY STATE") => {
                self.check_params(b, &["DIRECT", "SOLVER"]);
                match increments(out)? {
                    Some((time_step, steps)) => {
                        out.kind = Some(AnalysisKind::TransientHeat { time_step, steps });
                    }
                    None => self.keep(b),
                }
            }
            "STEADY STATE DYNAMICS" if b.params.is_empty() => match (field(0)?, field(1)?) {
                (Some(f_start), Some(f_end)) => {
                    out.settings.method = DynamicMethod::Modal;
                    out.settings.frequency_bias = field(3)?;
                    out.kind = Some(AnalysisKind::FrequencyResponse {
                        f_start,
                        f_end,
                        steps: field(2)?.unwrap_or(20.0) as u32,
                        damping: 0.0,
                    });
                }
                _ => self.keep(b),
            },
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// `*MODAL DAMPING`: Rayleigh, or ratios by mode range.
    pub(super) fn modal_damping_block(
        &mut self,
        b: &Block,
        out: &mut Procedure,
    ) -> Result<(), Error> {
        if b.has("RAYLEIGH") {
            self.check_params(b, &["RAYLEIGH"]);
            if let Some(ref d) = b.lines().next() {
                out.settings.rayleigh = Some([
                    b.opt_real(d, 2)?.unwrap_or(0.0),
                    b.opt_real(d, 3)?.unwrap_or(0.0),
                ]);
            }
            return Ok(());
        }
        if !b.params.is_empty() {
            self.keep(b);
            return Ok(());
        }
        out.settings.damping_table.clear();
        for ref d in b.lines() {
            out.settings.damping_table.push(ModalDamping {
                first_mode: b.int(d, 0)?,
                last_mode: b.int(d, 1)?,
                ratio: b.real(d, 2)?,
            });
        }
        Ok(())
    }

    /// The Stefan-Boltzmann constant and absolute zero of `*PHYSICAL CONSTANTS`.
    pub(super) fn physical_constants(&mut self, b: &Block) -> Result<(), Error> {
        let number = |name: &str| b.param(name).and_then(deck::parse_real);
        let known = b
            .params
            .iter()
            .all(|p| p.0 == "ABSOLUTE ZERO" || p.0 == "STEFAN BOLTZMANN");
        if !known || !self.heat {
            self.keep(b);
            return Ok(());
        }
        self.absolute_zero = number("ABSOLUTE ZERO");
        self.stefan_boltzmann = number("STEFAN BOLTZMANN");
        Ok(())
    }
}
