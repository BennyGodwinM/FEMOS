//! The five strength libraries, one function for each calculation. Every
//! function takes a map of named inputs and gives the result as data.

use super::*;
use crate::convert::to_dynamic;
use rhai::Map;
use serde::de::DeserializeOwned;
use serde::Serialize;
use sf_fatigue as fg;
use sf_joints as jt;
use sf_laminate as lm;
use sf_metallic as mt;
use sf_panels as pn;

fn take<T: DeserializeOwned>(inputs: &Value, name: &str) -> Result<T, String> {
    let v = inputs.get(name).cloned().unwrap_or(Value::Null);
    // Whole numbers typed where a decimal is expected are accepted by serde.
    serde_json::from_value(v).map_err(|e| format!("input '{name}': {e}"))
}

fn known(inputs: &Value, names: &[&str]) -> Result<(), String> {
    match inputs
        .as_object()
        .and_then(|o| o.keys().find(|k| !names.contains(&k.as_str())))
    {
        Some(k) => Err(format!(
            "there is no input '{k}'; the inputs are {}",
            names.join(", ")
        )),
        None => Ok(()),
    }
}

fn give<T: Serialize, E: std::fmt::Display>(r: Result<T, E>) -> Result<Value, String> {
    let v = r.map_err(|e| e.to_string())?;
    serde_json::to_value(v).map_err(|e| e.to_string())
}

fn lam(plies: &[lm::PlyDef], z0: Option<f64>) -> Result<lm::Laminate, String> {
    lm::Laminate::new(plies, z0).map_err(|e| e.to_string())
}

type Ok1<T> = Result<T, String>;

pub(crate) fn register(engine: &mut Engine, docs: &mut Vec<FnDoc>) {
    macro_rules! f {
        ($t:ty, $object:literal, $name:ident($($k:ident: $kt:ty),*) => $body:expr) => {{
            let mut r = Reg { engine: &mut *engine, docs: &mut *docs, object: $object };
            let name = r.note(
                concat!(stringify!($name), "(inputs) -> value"),
                concat!("Library calculation. Inputs:", $(" ", stringify!($k),)* "."),
                concat!($object, ".", stringify!($name), "(#{});"),
            );
            r.engine.register_fn(name, move |_: $t, inputs: Map| -> Fallible<Dynamic> {
                let inputs = json(&Dynamic::from(inputs))?;
                let run = || -> Result<Value, String> {
                    known(&inputs, &[$(stringify!($k)),*])?;
                    $(let $k: $kt = take(&inputs, stringify!($k))?;)*
                    $body
                };
                run()
                    .map(|v| to_dynamic(&v))
                    .map_err(|e| fail(format!("{}.{}: {e}", $object, name)))
            });
        }};
    }
    macro_rules! lam {
        ($($t:tt)*) => { f!(LaminateObj, "laminate", $($t)*) };
    }
    lam!(expand_layup(plies: Vec<Value>, layup: String) => give(lm::expand_layup(&plies, &layup)));
    lam!(stiffness(plies: Vec<lm::PlyDef>, z0: Option<f64>) => give(Ok1::Ok(lam(&plies, z0)?)));
    lam!(reduced_stiffness(lamina: lm::Lamina) => give(lm::reduced_stiffness(&lamina)));
    lam!(transformed_stiffness(q: [[f64; 3]; 3], angle: f64) => give(Ok1::Ok(lm::transformed_stiffness(&q, angle))));
    lam!(lamina_strain(lamina: lm::Lamina, stress: [f64; 3]) => give(Ok1::Ok(lm::lamina_strain(&lamina, stress))));
    lam!(evaluate(lamina: lm::Lamina, strengths: lm::Strengths, settings: lm::FailureSettings, load: [f64; 3], residual: Option<[f64; 3]>) =>
        give(lm::evaluate(&lamina, &strengths, &settings, load, residual.unwrap_or_default())));
    lam!(interlaminar_shear(plies: Vec<lm::PlyDef>, z0: Option<f64>, qx: f64, qy: f64, allowable: Option<f64>, factor_of_safety: f64) =>
        give(lm::interlaminar_shear(&lam(&plies, z0)?, qx, qy, allowable, factor_of_safety)));
    lam!(thin_section_ilt(ri: f64, ro: f64, moment: f64) => give(lm::thin_section_ilt(ri, ro, moment)));
    lam!(curved_beam(input: lm::CurvedBeam) => give(lm::curved_beam(&input)));
    lam!(interlaminar_interaction(sigma_r: f64, tau: f64, allow: lm::InterlaminarAllowables) =>
        give(lm::interlaminar_interaction(sigma_r, tau, &allow)));
    lam!(check_corner(input: lm::CurvedBeam, allow: lm::InterlaminarAllowables) => give(lm::check_corner(&input, &allow)));
    lam!(shell_strain(corners: Vec<lm::NodeMotion>) => give(lm::shell_strain(&corners)));
    lam!(recover_from_resultants(plies: Vec<lm::PlyDef>, z0: Option<f64>, n: [f64; 3], m: [f64; 3], delta_t: f64) =>
        give(lm::recover_from_resultants(&lam(&plies, z0)?, n, m, delta_t)));
    lam!(recover_from_strains(plies: Vec<lm::PlyDef>, z0: Option<f64>, eps0: [f64; 3], kappa: [f64; 3], delta_t: f64) =>
        give(lm::recover_from_strains(&lam(&plies, z0)?, eps0, kappa, delta_t)));
    lam!(check_ply_stresses(plies: Vec<lm::PlyDef>, z0: Option<f64>, stresses: Vec<[f64; 3]>, settings: lm::FailureSettings) =>
        give(lm::check_ply_stresses(&lam(&plies, z0)?, &stresses, &settings)));
    lam!(check_laminate(plies: Vec<lm::PlyDef>, z0: Option<f64>, case: lm::LoadCase, settings: lm::FailureSettings) =>
        give(lm::check_laminate(&lam(&plies, z0)?, &case, &settings)));
    lam!(envelope(plies: Vec<lm::PlyDef>, z0: Option<f64>, cases: Vec<lm::LoadCase>, settings: lm::FailureSettings) =>
        give(lm::envelope(&lam(&plies, z0)?, &cases, &settings)));

    macro_rules! jnt {
        ($($t:tt)*) => { f!(JointsObj, "joints", $($t)*) };
    }
    jnt!(solve_bolt_group(fasteners: Vec<jt::boltgroup::GroupFastener>, load: jt::boltgroup::GroupLoad) =>
        give(jt::boltgroup::solve_bolt_group(&fasteners, &load)));
    jnt!(volkersen(input: jt::bonded::VolkersenInput) => give(jt::bonded::volkersen(&input)));
    jnt!(goland_reissner(input: jt::bonded::GolandReissnerInput) => give(jt::bonded::goland_reissner(&input)));
    jnt!(hart_smith(input: jt::bonded::HartSmithInput) => give(jt::bonded::hart_smith(&input)));
    jnt!(check_bond(peak_shear: f64, peak_peel: f64, allow: jt::bonded::BondAllowables, factors: jt::Factors) =>
        give(jt::bonded::check_bond(peak_shear, peak_peel, &allow, factors)));
    jnt!(check_adherend(net_stress: f64, bending_stress: f64, allowable: f64, factors: jt::Factors) =>
        give(jt::bonded::check_adherend(net_stress, bending_stress, allowable, factors)));
    jnt!(check_fastener(loads: jt::fastener::FastenerLoads, allow: jt::fastener::FastenerAllowables, factors: jt::Factors) =>
        give(jt::fastener::check_fastener(&loads, &allow, factors)));
    jnt!(shear_flexibility(joint: jt::flexibility::JointGeometry, method: jt::flexibility::FlexibilityMethod) =>
        give(jt::flexibility::shear_flexibility(&joint, method)));
    jnt!(axial_stiffness(modulus: f64, diameter: f64, length: f64) =>
        give(jt::flexibility::axial_stiffness(modulus, diameter, length)));
    jnt!(bush_stiffness(joint: jt::flexibility::JointGeometry, method: jt::flexibility::FlexibilityMethod, axial: jt::flexibility::AxialModel, rotation: jt::flexibility::RotationModel, axis: jt::flexibility::Axis) =>
        give(jt::flexibility::bush_stiffness(&joint, method, axial, rotation, axis)));
    jnt!(bearing(load: f64, diameter: f64, thickness: f64, allowable: f64, factors: jt::Factors) =>
        give(jt::hole::bearing(load, diameter, thickness, allowable, factors)));
    jnt!(net_section(load: f64, width: f64, diameter: f64, holes: u32, thickness: f64, concentration: f64, allowable: f64, factors: jt::Factors) =>
        give(jt::hole::net_section(load, width, diameter, holes, thickness, concentration, allowable, factors)));
    jnt!(shear_out(load: f64, edge_distance: f64, diameter: f64, thickness: f64, length: jt::hole::ShearOutLength, allowable: f64, factors: jt::Factors) =>
        give(jt::hole::shear_out(load, edge_distance, diameter, thickness, length, allowable, factors)));
    jnt!(bypass_running_load(total_running_load: f64, fastener_load: f64, width: f64) =>
        give(jt::hole::bypass_running_load(total_running_load, fastener_load, width)));
    jnt!(bearing_bypass(fastener_load: f64, diameter: f64, thickness: f64, bypass_running_load: f64, measure: jt::hole::BypassMeasure, envelope: Vec<[f64; 2]>, factors: jt::Factors) =>
        give(jt::hole::bearing_bypass(fastener_load, diameter, thickness, bypass_running_load, measure, &envelope, factors)));
    jnt!(strength_ratio(r1: f64, r2: f64, m: f64, n: f64) => give(jt::strength_ratio(r1, r2, m, n)));

    macro_rules! met {
        ($($t:tt)*) => { f!(MetallicObj, "metallic", $($t)*) };
    }
    met!(cozzone(curve: mt::material::RambergOsgood, k: f64, extreme_strain: f64) =>
        give(mt::bending::cozzone(&curve, k, extreme_strain)));
    met!(bending_strength(curve: mt::material::RambergOsgood, section: mt::bending::Section, extreme_strain: f64) =>
        give(mt::bending::bending_strength(&curve, &section, extreme_strain)));
    met!(johnson_euler(column: mt::column::Column, e: f64, cutoff: f64) => give(mt::column::johnson_euler(&column, e, cutoff)));
    met!(engesser(column: mt::column::Column, curve: mt::material::RambergOsgood) => give(mt::column::engesser(&column, &curve)));
    met!(flexural_torsional(section: mt::column::OpenSection, e: f64, g: f64) => give(mt::column::flexural_torsional(&section, e, g)));
    met!(beam_column(data: mt::column::BeamColumnData, p: f64, load: mt::column::LateralLoad) =>
        give(mt::column::beam_column(&data, p, load)));
    met!(gerard(section: mt::crippling::GerardSection, coefficients: mt::crippling::GerardCoefficients, e: f64, fcy: f64, cutoff_ratio: f64) =>
        give(mt::crippling::gerard(&section, coefficients, e, fcy, cutoff_ratio)));
    met!(needham(elements: Vec<mt::crippling::AngleElement>, coefficients: mt::crippling::NeedhamCoefficients, e: f64, fcy: f64, cutoff_ratio: f64) =>
        give(mt::crippling::needham(&elements, coefficients, e, fcy, cutoff_ratio)));
    met!(inter_rivet(pitch: f64, thickness: f64, e: f64, nu: f64, fixity: f64, plasticity: Option<mt::material::Plasticity>, cutoff: Option<f64>) =>
        give(mt::crippling::inter_rivet(pitch, thickness, e, nu, fixity, plasticity.as_ref(), cutoff)));
    met!(effective_width(method: mt::crippling::EffectiveWidth, b: f64, t: f64, e: f64, sigma: f64, scr: f64) =>
        give(mt::crippling::effective_width(method, b, t, e, sigma, scr)));
    met!(compression_coefficient(a: f64, b: f64, unloaded: [mt::plate::Edge; 2], nu: f64) =>
        give(mt::plate::compression_coefficient(a, b, unloaded, nu)));
    met!(buckling_stress(k: f64, b: f64, t: f64, material: mt::plate::PlateMaterial, plasticity: Option<mt::material::Plasticity>, cutoff: Option<f64>) =>
        give(mt::plate::buckling_stress(k, b, t, material, plasticity.as_ref(), cutoff)));
    met!(shear_buckling_stress(k: f64, b: f64, t: f64, material: mt::plate::PlateMaterial, plasticity: Option<mt::material::Plasticity>, cutoff: Option<f64>) =>
        give(mt::plate::shear_buckling_stress(k, b, t, material, plasticity.as_ref(), cutoff)));
    met!(combined(rc: f64, rb: f64, rs: f64, exponents: mt::plate::PlateInteraction) => give(mt::plate::combined(rc, rb, rs, exponents)));
    met!(cylinder_axial(e: f64, nu: f64, radius: f64, thickness: f64, knockdown: mt::shell::Knockdown, plasticity: Option<mt::material::Plasticity>) =>
        give(mt::shell::cylinder_axial(e, nu, radius, thickness, knockdown, plasticity.as_ref())));
    met!(curved_compression(panel: mt::shell::CurvedPanel, method: mt::shell::CurvedCompression) =>
        give(mt::shell::curved_compression(&panel, method)));
    met!(curved_shear(panel: mt::shell::CurvedPanel, knockdown: mt::shell::Knockdown, terms: usize) =>
        give(mt::shell::curved_shear(&panel, knockdown, terms.min(64))));
    met!(invariants(state: mt::strength::StressState) => give(mt::strength::invariants(&state)));
    met!(check_static(state: mt::strength::StressState, allow: mt::strength::Allowables, factors: mt::strength::StrengthFactors, criterion: mt::strength::Criterion) =>
        give(mt::strength::check_static(&state, &allow, &factors, criterion)));
    met!(interaction(terms: Vec<mt::strength::Term>) => give(mt::strength::interaction(&terms)));
    met!(axial_bending(ra: f64, rb: f64) => give(mt::strength::axial_bending(ra, rb)));
    met!(bending_shear(rb: f64, rs: f64) => give(mt::strength::bending_shear(rb, rs)));
    met!(tension_shear(rt: f64, rs: f64) => give(mt::strength::tension_shear(rt, rs)));
    // The stress-strain curve, as the Ramberg-Osgood calculator uses it.
    met!(ramberg_from_yield_and_ultimate(e: f64, yield_stress: f64, offset: f64, ultimate_stress: f64, ultimate_strain: f64) =>
        give(mt::material::RambergOsgood::from_yield_and_ultimate(e, yield_stress, offset, ultimate_stress, ultimate_strain)));
    met!(ramberg_point(curve: mt::material::RambergOsgood, stress: f64) => give(curve.point(stress)));

    macro_rules! fat {
        ($($t:tt)*) => { f!(FatigueObj, "fatigue", $($t)*) };
    }
    fat!(newman_coefficients(alpha: f64, smax_over_flow: f64) => give(fg::growth::newman_coefficients(alpha, smax_over_flow)));
    fat!(grow(law: fg::growth::GrowthLaw, geometry: fg::sif::Geometry, spectrum: Vec<fg::spectrum::LoadCycle>, initial_length: f64, final_length: f64, options: fg::growth::GrowthOptions) =>
        give(fg::growth::grow(law, &geometry, &spectrum, initial_length, final_length, options)));
    fat!(life_constant_amplitude(law: fg::growth::GrowthLaw, geometry: fg::sif::Geometry, max_stress: f64, min_stress: f64, initial_length: f64, final_length: f64, tolerance: f64) =>
        give(fg::growth::life_constant_amplitude(law, &geometry, max_stress, min_stress, initial_length, final_length, tolerance)));
    fat!(inspection_interval(result: fg::growth::GrowthResult, detectable: f64, critical: f64, factor: f64) =>
        give(fg::growth::inspection_interval(&result, detectable, critical, factor)));
    fat!(fatigue_notch_factor(kt: f64, radius: f64, sensitivity: fg::notch::NotchSensitivity) =>
        give(fg::notch::fatigue_notch_factor(kt, radius, sensitivity)));
    fat!(circular_hole(s1: f64, s2: f64) => give(fg::notch::circular_hole(s1, s2)));
    fat!(elliptical_hole(a: f64, b: f64) => give(fg::notch::elliptical_hole(a, b)));
    fat!(finite_width_hole(diameter: f64, width: f64, fit: fg::notch::FiniteWidthFit) => give(fg::notch::finite_width_hole(diameter, width, fit)));
    fat!(residual_strength(geometry: fg::sif::Geometry, a: f64, toughness: f64, net: Option<(fg::residual::NetSection, f64)>) =>
        give(fg::residual::residual_strength(&geometry, a, toughness, net.as_ref().map(|n| (&n.0, n.1)))));
    fat!(critical_length(geometry: fg::sif::Geometry, stress: f64, toughness: f64, net: Option<(fg::residual::NetSection, f64)>, low: f64, high: f64) =>
        give(fg::residual::critical_length(&geometry, stress, toughness, net.as_ref().map(|n| (&n.0, n.1)), low, high)));
    fat!(r_curve_instability(geometry: fg::sif::Geometry, a0: f64, r_curve: Vec<[f64; 2]>) =>
        give(fg::residual::r_curve_instability(&geometry, a0, &r_curve)));
    fat!(centre_factor(a: f64, width: f64, formula: fg::sif::CentreWidth) => give(fg::sif::centre_factor(a, width, formula)));
    fat!(single_edge_factor(a: f64, width: f64, formula: fg::sif::SingleEdge) => give(fg::sif::single_edge_factor(a, width, formula)));
    fat!(double_edge_factor(a: f64, width: f64, formula: fg::sif::DoubleEdge) => give(fg::sif::double_edge_factor(a, width, formula)));
    fat!(hole_factor(length: f64, radius: f64, cracks: fg::sif::HoleCracks) => give(fg::sif::hole_factor(length, radius, cracks)));
    fat!(table_factor(table: Vec<[f64; 2]>, a: f64) => give(fg::sif::table_factor(&table, a)));
    fat!(stress_intensity(geometry: fg::sif::Geometry, a: f64, stress: f64) => give(fg::sif::stress_intensity(&geometry, a, stress)));
    fat!(turning_points(history: Vec<f64>) => give(fg::spectrum::turning_points(&history)));
    fat!(gate_filter(history: Vec<f64>, gate: f64) => give(fg::spectrum::gate_filter(&history, gate)));
    fat!(rainflow(history: Vec<f64>, method: fg::spectrum::RainflowMethod) => give(fg::spectrum::rainflow(&history, method)));
    fat!(rearrange_repeating(history: Vec<f64>) => give(fg::spectrum::rearrange_repeating(&history)));
    fat!(range_pair(history: Vec<f64>) => give(fg::spectrum::range_pair(&history)));
    fat!(level_crossings(history: Vec<f64>, levels: Vec<f64>, reference: f64, rule: fg::spectrum::CrossingRule) =>
        give(fg::spectrum::level_crossings(&history, &levels, reference, rule)));
    fat!(scale(spectrum: Vec<fg::spectrum::LoadCycle>, factor: f64, offset: f64) => give(fg::spectrum::scale(&spectrum, factor, offset)));
    fat!(truncate(spectrum: Vec<fg::spectrum::LoadCycle>, min_range: f64) => give(fg::spectrum::truncate(&spectrum, min_range)));
    fat!(clip(spectrum: Vec<fg::spectrum::LoadCycle>, low: f64, high: f64) => give(fg::spectrum::clip(&spectrum, low, high)));
    fat!(repeat(spectrum: Vec<fg::spectrum::LoadCycle>, times: f64) => give(fg::spectrum::repeat(&spectrum, times)));
    fat!(exceedance(spectrum: Vec<fg::spectrum::LoadCycle>, of: fg::spectrum::ExceedanceOf) => give(fg::spectrum::exceedance(&spectrum, of)));
    fat!(track(curve: fg::strain_life::CyclicCurve, rule: fg::strain_life::NotchRule, kt: f64, history: Vec<f64>) =>
        give(fg::strain_life::track(curve, rule, kt, &history)));
    fat!(block_life(curve: fg::strain_life::CyclicCurve, constants: fg::strain_life::StrainLife, rule: fg::strain_life::NotchRule, kt: f64, block: Vec<f64>, form: fg::strain_life::StrainMeanStress, critical_damage: f64, scatter_factor: f64) =>
        give(fg::strain_life::block_life(curve, constants, rule, kt, &block, form, critical_damage, scatter_factor)));
    fat!(equivalent_amplitude(state: fg::stress_life::StressState, model: fg::stress_life::MeanStress, compressive: fg::stress_life::CompressiveMean) =>
        give(fg::stress_life::equivalent_amplitude(state, model, compressive)));
    fat!(miner(pairs: Vec<(f64, Option<f64>)>, critical_damage: f64, scatter_factor: f64) =>
        give(fg::stress_life::miner(&pairs, critical_damage, scatter_factor)));
    fat!(spectrum_life(spectrum: Vec<fg::spectrum::LoadCycle>, curve: fg::stress_life::SnCurve, mean_stress: fg::stress_life::MeanStress, compressive: fg::stress_life::CompressiveMean, critical_damage: f64, scatter_factor: f64) =>
        give(fg::stress_life::spectrum_life(&spectrum, &curve, mean_stress, compressive, critical_damage, scatter_factor)));
    fat!(sn_life(curve: fg::stress_life::SnCurve, amplitude: f64) => give(curve.life(amplitude)));
    fat!(surface_crack(crack: fg::surface_crack::PartCrack, phi: f64) => give(fg::surface_crack::surface_crack(crack, phi)));
    fat!(corner_crack(crack: fg::surface_crack::PartCrack, phi: f64) => give(fg::surface_crack::corner_crack(crack, phi)));

    macro_rules! pan {
        ($($t:tt)*) => { f!(PanelsObj, "panels", $($t)*) };
    }
    pan!(kt_infinite(material: pn::notched::Orthotropy) => give(pn::notched::kt_infinite(&material)));
    pan!(net_section_stress(kt: f64, radius: f64, y: f64) => give(pn::notched::net_section_stress(kt, radius, y)));
    pan!(heywood_width_factor(diameter: f64, width: f64) => give(pn::notched::heywood_width_factor(diameter, width)));
    pan!(point_stress(kt: f64, radius: f64, d0: f64, unnotched: f64, width: pn::notched::HoleWidth) =>
        give(pn::notched::point_stress(kt, radius, d0, unnotched, width)));
    pan!(average_stress(kt: f64, radius: f64, a0: f64, unnotched: f64, width: pn::notched::HoleWidth) =>
        give(pn::notched::average_stress(kt, radius, a0, unnotched, width)));
    pan!(crack_point_stress(half_length: f64, d0: f64, unnotched: f64, width: pn::notched::CrackWidth) =>
        give(pn::notched::crack_point_stress(half_length, d0, unnotched, width)));
    pan!(crack_average_stress(half_length: f64, a0: f64, unnotched: f64, width: pn::notched::CrackWidth) =>
        give(pn::notched::crack_average_stress(half_length, a0, unnotched, width)));
    pan!(uniaxial_compression(plate: pn::plate::Plate) => give(pn::plate::uniaxial_compression(&plate)));
    pan!(biaxial_compression(plate: pn::plate::Plate, nx: f64, ny: f64, max_half_waves: usize) =>
        give(pn::plate::biaxial_compression(&plate, nx, ny, max_half_waves.min(200))));
    pan!(long_plate_compression(stiffness: pn::plate::Stiffness, b: f64) => give(pn::plate::long_plate_compression(&stiffness, b)));
    pan!(transverse_shear_correction(n_bending: f64, n_shear: f64) => give(pn::plate::transverse_shear_correction(n_bending, n_shear)));
    pan!(anisotropy(stiffness: pn::plate::Stiffness, threshold: f64) => give(pn::plate::anisotropy(&stiffness, threshold)));
    pan!(buckling(plate: pn::plate::Plate, edges: pn::ritz::Edges, loads: pn::ritz::PanelLoads, options: pn::ritz::RitzOptions) =>
        give(pn::ritz::buckling(&plate, &edges, &loads, &options)));
    pan!(sandwich_stiffness(panel: pn::sandwich::SandwichPanel, behaviour: pn::sandwich::Behaviour) =>
        give(pn::sandwich::stiffness(&panel, behaviour)));
    pan!(shear_flexible_buckling(plate: pn::plate::Plate, sx: f64, sy: f64, nx: f64, ny: f64, max_half_waves: usize) =>
        give(pn::sandwich::shear_flexible_buckling(&plate, sx, sy, nx, ny, max_half_waves.min(200))));
    pan!(wrinkling_solid(k: pn::sandwich::SolidWrinkling, face_modulus: f64, flatwise_modulus: f64, shear_modulus: f64) =>
        give(pn::sandwich::wrinkling_solid(k, face_modulus, flatwise_modulus, shear_modulus)));
    pan!(wrinkling_honeycomb(k: pn::sandwich::HoneycombWrinkling, face_modulus: f64, flatwise_modulus: f64, face_thickness: f64, core_thickness: f64) =>
        give(pn::sandwich::wrinkling_honeycomb(k, face_modulus, flatwise_modulus, face_thickness, core_thickness)));
    pan!(dimpling(coefficient: f64, face_modulus: f64, nu: f64, face_thickness: f64, cell_size: f64) =>
        give(pn::sandwich::dimpling(coefficient, face_modulus, nu, face_thickness, cell_size)));
    pan!(sandwich_check(panel: pn::sandwich::SandwichPanel, loads: pn::sandwich::SandwichLoads, options: pn::sandwich::SandwichOptions) =>
        give(pn::sandwich::check(&panel, &loads, &options)));
}
