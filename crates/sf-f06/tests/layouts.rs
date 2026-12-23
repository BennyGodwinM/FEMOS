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
    assert!(w.iter().any(|w| w.starts_with("2 corner")), "{w:?}");
}
