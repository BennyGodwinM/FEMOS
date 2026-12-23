//! Decks written by hand (not by the writer), one per field format.

use sf_model::*;
use sf_nastran::read_bdf;

/// Small fields, implicit and explicit continuations, FEMAP titles.
const SMALL: &str = "\
$ Femap Property 10 : wing skin
$ Femap Load Set 5 : tip load
SOL SESTATIC
CEND
  TITLE = hand deck small
  SPC = 3
  DISP(PRINT) = ALL
  STRESS = ALL
SUBCASE 1
  LABEL = bend
  LOAD = 5
BEGIN BULK
PARAM   AUTOSPC YES
CORD2R  7               0.0     0.0     0.0     0.0     0.0     1.0     +CS1
+CS1    1.0     0.0     0.0
GRDSET                                          7       345
GRID    1               0.0     0.0     0.0
GRID    2               100.    0.0     0.0
GRID    3               100.    50.     0.0
GRID    4               0.      50.     0.      0       123456
CQUAD4  100     10      1       2       3       4       15.0    -.5
PSHELL  10      20      1.5     20              20
MAT1    20      7.+4            .33     2.7-9   2.3-5
FORCE   5       2       0       250.    0.0     0.0     -1.0
SPC1    3       123456  1       THRU    4
ENDDATA
";

#[test]
fn small_field_deck() {
    let out = read_bdf(SMALL).unwrap();
    let m = &out.model;
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert_eq!(m.title, "hand deck small");
    assert_eq!(m.nodes.len(), 4);
    assert_eq!(m.nodes[&2].xyz, [100.0, 0.0, 0.0]);
    assert_eq!(
        (m.nodes[&2].out_cs, m.nodes[&2].permanent_spc.digits()),
        (7, "345".into())
    );
    assert_eq!(
        (m.nodes[&4].out_cs, m.nodes[&4].permanent_spc),
        (0, Dofs::ALL)
    );
    assert_eq!(m.coord_systems[&7].xz_point, [1.0, 0.0, 0.0]);
    let quad = &m.elements[&100];
    assert_eq!(
        (quad.kind, quad.pid, quad.nodes.clone()),
        (ElementKind::Quad4, 10, vec![1, 2, 3, 4])
    );
    let shell = ElementExtra::Shell {
        material_angle: MaterialAngle::Theta(15.0),
        z_offset: -0.5,
        corner_thickness: None,
    };
    assert_eq!(quad.extra, shell);
    assert_eq!(m.properties[&10].title, "wing skin");
    assert!(matches!(
        m.properties[&10].data,
        PropertyData::Shell { mid: 20, thickness, mid_bend: Some(20), mid_shear: Some(20), bend_ratio, shear_ratio, .. }
            if thickness == 1.5 && bend_ratio == 1.0 && shear_ratio == 0.833333
    ));
    assert!(matches!(
        m.materials[&20].data,
        MaterialData::Isotropic { e: Some(e), g: None, nu: Some(nu), rho, alpha, .. }
            if e == 70000.0 && nu == 0.33 && rho == 2.7e-9 && alpha == 2.3e-5
    ));
    assert_eq!(m.load_sets[&5].title, "tip load");
    assert_eq!(
        m.load_sets[&5].loads,
        vec![Load::Force {
            node: 2,
            cs: 0,
            vector: [0.0, 0.0, -250.0]
        }]
    );
    assert_eq!(m.constraint_sets[&3].spcs.len(), 4);
    let a = &m.analyses[&1];
    assert_eq!(a.kind, AnalysisKind::Static);
    assert_eq!(a.solver, "mystran");
    assert_eq!(a.params["AUTOSPC"], "YES");
    assert!(a.outputs.displacement && a.outputs.stress && !a.outputs.element_forces);
    assert_eq!(
        a.subcases,
        vec![Subcase {
            id: 1,
            title: "bend".into(),
            load_set: Some(5),
            constraint_set: Some(3),
            ..Default::default()
        }]
    );
}

/// Large fields with continuation names, mixed with small continuations.
const LARGE: &str = "\
SOL 103
CEND
METHOD = 100
SPC = 1
BEGIN BULK
EIGRL   100     0.1     500.    8
GRID*                  1                             0.0             0.0*G1
*G1     0.0000000000E+00
GRID*                  2                1234.56789012345         2.5D+01*G2
*G2                  0.0
GRID*                  3               0             0.0             1.0
*                    0.0
BAROR           5                       0.0     0.0     1.0
CBAR    11              1       2
CBAR*                 12               6               2               3*E12
*E12                  1.              0.              0.
*                    456
PBAR    5       9       10.     1.      2.      3.
PBARL   6       9               ROD
        4.0     .5
MAT1    9       2.1E5   8.E4
CONM2*               13                3                             2.5
*
SPC     1       1       123456  0.0
ENDDATA
";

#[test]
fn large_field_deck() {
    let out = read_bdf(LARGE).unwrap();
    let m = &out.model;
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert_eq!(m.nodes[&2].xyz, [1234.56789012345, 25.0, 0.0]);
    assert_eq!(m.nodes[&3].xyz, [0.0, 1.0, 0.0]);
    let bar = &m.elements[&11];
    assert_eq!(
        (bar.kind, bar.pid, bar.nodes.clone()),
        (ElementKind::Bar, 5, vec![1, 2])
    );
    assert!(
        matches!(&bar.extra, ElementExtra::Line { orient: Orient::Vector(v), .. } if *v == [0.0, 0.0, 1.0])
    );
    let bar = &m.elements[&12];
    assert_eq!(bar.pid, 6);
    assert!(matches!(
        &bar.extra,
        ElementExtra::Line { orient: Orient::Vector(v), pins_a, pins_b, .. }
            if *v == [1.0, 0.0, 0.0] && pins_a.digits() == "456" && pins_b.is_empty()
    ));
    let PropertyData::Bar { section, shape, .. } = &m.properties[&6].data else {
        panic!("not a bar")
    };
    assert_eq!(shape.as_ref().unwrap().kind, "ROD");
    assert!((section.area - 16.0 * std::f64::consts::PI).abs() < 1e-9 && section.nsm == 0.5);
    assert!(matches!(m.elements[&13].extra, ElementExtra::Mass { mass, .. } if mass == 2.5));
    let a = &m.analyses[&1];
    assert_eq!(
        a.kind,
        AnalysisKind::Modes {
            count: 8,
            f_min: Some(0.1),
            f_max: Some(500.0),
            method: "LANCZOS".into()
        }
    );
    assert_eq!(a.subcases[0].constraint_set, Some(1));
}

/// Free field: empty fields, tabs, lower case, THRU/BY, unknown cards.
const FREE: &str = "\
sol 105
cend
spc=1
subcase 1
load=2
subcase 2
method=3
begin bulk
eigrl,3,,,4
grid,1,,0.,0.,0.
grid,2,,1.,0.,0.
grid,3,,1.,1.,0.
grid,4,,0.,1.,0.
grid,5,,0.,0.,1.
grid,6,,1.,0.,1.
grid,7,,1.,1.,1.
grid,8,,0.,1.,1.
grid,9,,2.,0.,0.
chexa,1,4,1,2,3,4,5,6,+h
+h,7,8
psolid,4,2
mat1,2,200000.,,0.3
conrod,2,2,9,2,50.,
rbe2,3,9,123456,5,6,7,8
rbe3,4,,4,123456,1.0,123,1,2,3
pload4,2,1,-5.,,,,1,3
tempd,2,100.
load,9,2.,1.0,2
spc1,1,123,1,thru,9,by,4
spc1,1,3,2, 3, 4, 6, 7, 8, 9
dmig,kaax,0,6,1,0
dmig,kaax,1,1,,2,1,1.0
ploteL,77,1,2
grid\t10\t\t2.\t1.\t0.
enddata
garbage after enddata is ignored
";

#[test]
fn free_field_deck() {
    let out = read_bdf(FREE).unwrap();
    let m = &out.model;
    assert_eq!(m.nodes.len(), 10);
    assert_eq!(m.nodes[&10].xyz, [2.0, 1.0, 0.0]);
    let hexa = &m.elements[&1];
    assert_eq!(
        (hexa.kind, hexa.nodes.clone()),
        (ElementKind::Hexa8, (1..=8).collect())
    );
    let rod = &m.elements[&2];
    assert_eq!(
        (rod.kind, rod.nodes.clone()),
        (ElementKind::Rod, vec![2, 9])
    );
    assert!(
        matches!(m.properties[&rod.pid].data, PropertyData::Rod { mid: 2, area, .. } if area == 50.0)
    );
    assert_eq!(rod.pid, 5, "first property id after those in use");
    assert_eq!(m.elements[&3].nodes, vec![9, 5, 6, 7, 8]);
    assert!(
        matches!(&m.elements[&4].extra, ElementExtra::Interp { terms, .. } if terms.len() == 1 && terms[0].nodes == [1, 2, 3])
    );
    assert_eq!(
        m.load_sets[&2].loads,
        vec![
            Load::Pressure {
                element: 1,
                pressure: -5.0,
                face: Some((1, 3)),
                direction: None
            },
            Load::DefaultTemperature { temperature: 100.0 },
        ]
    );
    assert_eq!(m.load_combinations[&9].terms, vec![(1.0, 2)]);
    let nodes: Vec<Id> = m.constraint_sets[&1].spcs.iter().map(|s| s.node).collect();
    assert_eq!(nodes, [1, 5, 9, 2, 3, 4, 6, 7, 8, 9]);
    assert_eq!(m.passthrough.len(), 3);
    assert_eq!(m.passthrough[2].text, "ploteL,77,1,2");
    assert!(
        out.warnings
            .contains(&"DMIG: card not recognised, kept unchanged (2 times)".to_string()),
        "{:?}",
        out.warnings
    );
    assert_eq!(
        out.warnings
            .iter()
            .filter(|w| w.starts_with("PLOTEL"))
            .count(),
        1
    );
    let a = &m.analyses[&1];
    assert_eq!(a.kind, AnalysisKind::Buckling { count: 4 });
    assert_eq!(a.subcases.len(), 1);
    assert_eq!(a.subcases[0].load_set, Some(2));
}
