//! Layouts the fixtures do not cover. The rows are copied from output of
//! MYSTRAN 19.0.0 on small trial decks.

use sf_f06::read_f06;
use sf_model::results::names;
use sf_model::{CoordKind, CoordSys, Model, Node, ResultSet};

#[track_caller]
fn at(set: &ResultSet, name: &str, id: u32) -> f64 {
    set.vector(name)
        .and_then(|v| v.get(id))
        .unwrap_or_else(|| panic!("no {name} for {id}"))
}

const NODAL: &str = " OUTPUT FOR SUBCASE        7
 PROBE
 TIP LOAD Y

                    D I S P L A C E M E N T S
           GRID     COORD      T1            T2            T3            R1            R2            R3
                     SYS
              2        5  1.000000E+00  2.000000E+00  3.000000E+00  0.0           0.0           0.0
                         ------------- ------------- ------------- ------------- ------------- -------------
                MAX* :    1.000000E+00  2.000000E+00  3.000000E+00  0.0           0.0           0.0
";

#[test]
fn nodal_results_are_rotated_to_basic() {
    let mut model = Model::default();
    // Cylindrical about basic z; the node sits at theta = 90 degrees.
    model.coord_systems.insert(
        5,
        CoordSys {
            id: 5,
            title: String::new(),
            kind: CoordKind::Cylindrical,
            ref_cs: 0,
            origin: [0.0, 0.0, 0.0],
            z_point: [0.0, 0.0, 1.0],
            xz_point: [1.0, 0.0, 0.0],
        },
    );
    model.nodes.insert(
        2,
        Node {
            id: 2,
            xyz: [0.0, 10.0, 0.0],
            out_cs: 5,
            ..Node::default()
        },
    );
    let (r, w) = read_f06(NODAL, Some(&model)).unwrap();
    assert!(w.is_empty(), "{w:?}");
    let s = &r.sets[0];
    assert_eq!((s.subcase, s.title.as_str()), (7, "Subcase 7: TIP LOAD Y"));
    let t = s.translation(2).unwrap();
    for (got, want) in t.iter().zip([-2.0, 1.0, 3.0]) {
        assert!((got - want).abs() < 1e-12, "{t:?}");
    }

    let (r, w) = read_f06(NODAL, None).unwrap();
    assert_eq!(r.sets[0].translation(2), Some([1.0, 2.0, 3.0]));
    assert!(
        w.iter().any(|w| w.contains("output coordinate system")),
        "{w:?}"
    );
}

#[test]
fn rows_with_margins_and_several_elements_per_line() {
    let text = "
 OUTPUT FOR SUBCASE        1
             E L E M E N T   S T R E S S E S   I N   L O C A L   E L E M E N T   C O O R D I N A T E   S Y S T E M
                                          F O R   E L E M E N T   T Y P E   R O D
  Element     Axial       Safety     Torsional     Safety    Element    Axial       Safety     Torsional     Safety
     ID       Stress      Margin       Stress      Margin       ID      Stress      Margin       Stress      Margin
        1  9.090909E-01  2.19E+02   0.000000E+00                  2  1.000000E+01  1.90E+01   0.000000E+00
        3  0.000000E+00             0.000000E+00
          ------------- ---------  ------------- ---------
 MAX* :    1.000000E+01  1.00E+10   0.000000E+00  1.00E+10

 OUTPUT FOR SUBCASE        1
             E L E M E N T   S T R E S S E S   I N   L O C A L   E L E M E N T   C O O R D I N A T E   S Y S T E M
                                          F O R   E L E M E N T   T Y P E   B A R
  Element      SA1           SA2           SA3           SA4          Axial         SA-Max        SA-Min      M.S.-T
     ID        SB1           SB2           SB3           SB4          Stress        SB-Max        SB-Min      M.S.-C

       21  1.0           2.0           3.0           4.0           9.090909E-01  5.0           6.0           2.19E+02
           7.0           8.0           9.0           1.0                         2.0           3.0          -1.66E+02

 OUTPUT FOR SUBCASE        1
           E L E M E N T   S T R E S S E S   I N   L O C A L   E L E M E N T   C O O R D I N A T E   S Y S T E M
                                        F O R   E L E M E N T   T Y P E   E L A S 1
  Element     Stress     Element     Stress
     ID                     ID
       11  0.000000E+00       12 -1.000000E+02

 OUTPUT FOR SUBCASE        1
             E L E M E N T   S T R E S S E S   I N   L O C A L   E L E M E N T   C O O R D I N A T E   S Y S T E M
                                          F O R   E L E M E N T   T Y P E   S H E A R
  Element              S t r e s s e s                           Element              S t r e s s e s
     ID      Normal-X      Normal-Y      Shear-XY                   ID      Normal-X      Normal-Y      Shear-XY
       41  0.000000E+00  0.000000E+00  2.000000E+00                   42  1.000000E+00  0.000000E+00  0.000000E+00
";
    let (r, w) = read_f06(text, None).unwrap();
    assert!(w.is_empty(), "{w:?}");
    let s = &r.sets[0];
    assert_eq!(at(s, names::ROD_AXIAL_STRESS, 2), 10.0);
    assert_eq!(s.vector(names::ROD_AXIAL_STRESS).unwrap().ids, [1, 2, 3]);
    assert_eq!(at(s, "Bar EndA Point F Stress", 21), 4.0);
    assert_eq!(at(s, names::BAR_A_MIN_STRESS, 21), 6.0);
    assert_eq!(at(s, "Bar EndB Point C Stress", 21), 7.0);
    assert_eq!(at(s, names::BAR_B_MIN_STRESS, 21), 3.0);
    assert_eq!(at(s, "Spring Stress", 12), -100.0);
    assert!((at(s, "Shear Panel VonMises Stress", 41) - 12f64.sqrt()).abs() < 1e-12);
    assert_eq!(at(s, "Shear Panel X Normal Stress", 42), 1.0);
}

/// A table may be interrupted by a repeat of its page header, and corner rows
/// follow the centre row when corner output is asked for.
#[test]
fn repeated_headers_corner_rows_and_unknown_tables() {
    let header = " OUTPUT FOR SUBCASE        1
                                          E L E M E N T   S T R E S S E S   I N   L O C A L   E L E M E N T   C O O R D I N A T E   S Y S T E M
                                                                       F O R   E L E M E N T   T Y P E   Q U A D 4
     ID                  Distance   Normal-X     Normal-Y     Shear-XY     Angle     Major        Minor      von Mises    Shear-XZ     Shear-YZ    Fit Err
";
    let row = |id: u32| {
        format!(
            "       {id}  CENTER      -5.000E-01  7.0E+00 -2.0E+00  1.0E+00   12.84  8.0E+00 -3.0E+00  9.0E+00  0.0E+00  0.0E+00
                        5.000E-01 -7.0E+00  2.0E+00 -1.0E+00  -77.16  3.0E+00 -8.0E+00  9.5E+00
           GRD      31 -5.000E-01  1.6E+00  4.8E-01  6.5E-01   24.54  1.9E+00  1.8E-01  1.8E+00  0.0E+00  0.0E+00 -0.2E-13
                        5.000E-01  1.6E+00  4.8E-01  6.5E-01   24.54  1.9E+00  1.8E-01  1.8E+00
"
        )
    };
    let text = format!(
        "{header}{}1\n{header}{}
 OUTPUT FOR SUBCASE        1
                    E L E M E N T   S T R A I N   E N E R G Y
        1  1.0
",
        row(51),
        row(52)
    );
    let (r, w) = read_f06(&text, None).unwrap();
    let s = &r.sets[0];
    let top = s
        .vector(&names::plate("Top", names::VON_MISES_STRESS))
        .unwrap();
    assert_eq!(
        (top.ids.clone(), top.values.clone()),
        (vec![51, 52], vec![9.5, 9.5])
    );
    assert_eq!(
        at(s, &names::plate("Bot", names::MINOR_PRINCIPAL_STRESS), 52),
        -3.0
    );
    assert!(
        w.iter()
            .any(|w| w == "Unparsed table: ELEMENT STRAIN ENERGY"),
        "{w:?}"
    );
    let corner = names::corner(&names::plate("Top", names::VON_MISES_STRESS), 1);
    assert_eq!(at(s, &corner, 52), 1.8);
}

/// The layered-composite tables of `fixtures/laminate_plate` (MYSTRAN 19.0.0):
/// one vector per ply and component, ply 1 at the bottom.
#[test]
fn layered_composite_tables_give_ply_results() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/laminate_plate/mystran/laminate_plate_unsym.F06");
    let (r, w) = sf_f06::read_f06_file(&path, None).unwrap();
    assert!(
        !w.iter().any(|w| w.contains("table") || w.contains("row")),
        "{w:?}"
    );
    let tension = &r.sets[0];
    let stress = |ply, k: usize| at(tension, &names::ply(ply, names::PLY_STRESSES[k]), 1);
    // Rows of element 1, subcase 1.
    for (ply, fibre, matrix) in [
        (1, 12.354, -1.0113),
        (2, 285.405, 5.0565),
        (3, -5.0565, 41.0075),
        (4, 1.0113, 61.2335),
    ] {
        assert_eq!((stress(ply, 0), stress(ply, 1)), (fibre, matrix));
    }
    let strain = |k: usize| at(tension, &names::ply(1, names::PLY_STRAINS[k]), 1);
    assert_eq!((strain(0), strain(1)), (9.37587e-5, -1.28583e-4));
    assert!(tension
        .vector(&names::ply(5, names::PLY_STRESSES[0]))
        .is_none());
}

/// `STRESS(CORNER) = ALL` on a CQUAD4: a row per corner, named by grid.
const CORNERS: &str = " OUTPUT FOR SUBCASE        1

                                          E L E M E N T   S T R E S S E S   I N   L O C A L   E L E M E N T   C O O R D I N A T E   S Y S T E M
                                                                       F O R   E L E M E N T   T Y P E   Q U A D 4
    Elem  Location        Fiber      Stresses In Element Coord System     Principal Stresses (Zero Shear)                Transverse   Transverse   % Poly
     ID                  Distance   Normal-X     Normal-Y     Shear-XY     Angle     Major        Minor      von Mises    Shear-XZ     Shear-YZ    Fit Err
                                                                                                                         (max through thickness)

        1  CENTER      -1.000E+00 -7.12500E+01 -1.34151E+01 -3.71201E+00  -86.34 -1.31778E+01 -7.14873E+01  6.58941E+01 -1.50000E-01  2.35271E-01
                        1.000E+00  7.12500E+01  1.34151E+01  3.71201E+00    3.66  7.14873E+01  1.31778E+01  6.58941E+01

           GRD       1 -1.000E+00 -7.20155E+01 -2.16047E+01 -6.12300E+00  -83.17 -2.08716E+01 -7.27486E+01  6.48814E+01  8.77832E-01  1.04226E-01 -0.4E-13
                        1.000E+00  7.20155E+01  2.16047E+01  6.12300E+00    6.83  7.27486E+01  2.08716E+01  6.48814E+01

           GRD       2 -1.000E+00 -6.67673E+01 -4.11039E+00 -7.42402E+00  -83.33 -3.24275E+00 -6.76349E+01  6.60732E+01  8.77832E-01  3.66316E-01 -0.9E-13
                        1.000E+00  6.67673E+01  4.11039E+00  7.42402E+00    6.67  6.76349E+01  3.24275E+00  6.60732E+01
";

#[test]
fn corner_rows_are_kept_beside_the_centre_values() {
    let (r, w) = read_f06(CORNERS, None).unwrap();
    assert!(w.is_empty(), "{w:?}");
    let s = &r.sets[0];
    let bottom = names::plate("Bot", names::X_NORMAL_STRESS);
    let top = names::plate("Top", names::VON_MISES_STRESS);
    assert_eq!(at(s, &bottom, 1), -71.25);
    assert_eq!(at(s, &names::corner(&bottom, 1), 1), -72.0155);
    assert_eq!(at(s, &names::corner(&bottom, 2), 1), -66.7673);
    assert_eq!(at(s, &names::corner(&top, 2), 1), 66.0732);
}
