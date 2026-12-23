//! The description of every table the reader understands. A new table with one
//! of the existing row shapes needs only a new entry here.

use sf_model::results::names as n;
use sf_model::Quantity::{self, *};

/// A table of six components per grid point.
pub struct Nodal {
    /// Heading with the letter spacing removed.
    pub title: &'static str,
    /// Names of T1, T2, T3, R1, R2, R3.
    pub names: [&'static str; 6],
    /// Names of the translational and rotational magnitudes.
    pub totals: [&'static str; 2],
    /// Quantity of the first three and last three columns.
    pub quantities: [Quantity; 2],
}

const DISPLACEMENT: Nodal = Nodal {
    title: "DISPLACEMENTS",
    names: [n::T1, n::T2, n::T3, n::R1, n::R2, n::R3],
    totals: [n::T_TOTAL, n::R_TOTAL],
    quantities: [Displacement, Rotation],
};

pub const NODAL: &[Nodal] = &[
    DISPLACEMENT,
    Nodal {
        title: "EIGENVECTOR",
        ..DISPLACEMENT
    },
    Nodal {
        title: "APPLIEDFORCES",
        names: [
            "T1 Applied Force",
            "T2 Applied Force",
            "T3 Applied Force",
            "R1 Applied Moment",
            "R2 Applied Moment",
            "R3 Applied Moment",
        ],
        totals: ["Total Applied Force", "Total Applied Moment"],
        quantities: [AppliedForce, AppliedMoment],
    },
    Nodal {
        title: "SPCFORCES",
        names: [n::CF1, n::CF2, n::CF3, n::CM1, n::CM2, n::CM3],
        totals: [n::CF_TOTAL, n::CM_TOTAL],
        quantities: [ConstraintForce, ConstraintMoment],
    },
    Nodal {
        title: "MPCFORCES",
        names: [
            "T1 MPC Force",
            "T2 MPC Force",
            "T3 MPC Force",
            "R1 MPC Moment",
            "R2 MPC Moment",
            "R3 MPC Moment",
        ],
        totals: ["Total MPC Force", "Total MPC Moment"],
        quantities: [ConstraintForce, ConstraintMoment],
    },
];

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Force,
    Stress,
    PlyStress,
    PlyStrain,
}

#[derive(Clone, Copy)]
pub enum Layout {
    /// `id v1 .. vn`, possibly several such groups on one line.
    Packed(&'static [(&'static str, Quantity)]),
    /// As `Packed` with X, Y, XY stress columns; von Mises is computed.
    ShearStress,
    /// Two lines per bar: end A with the axial stress, then end B.
    BarStress,
    /// Centre line for fibre Z1, then a line for fibre Z2.
    ShellStress,
    /// `id CENTER` and six components, usually followed by von Mises.
    SolidStress,
    /// One row per ply of a layered element.
    Ply,
}

pub struct ElementTable {
    pub kind: Kind,
    /// Element type names as headed in the file, letter spacing removed.
    pub types: &'static [&'static str],
    pub layout: Layout,
}

const SPRINGS: &[&str] = &["ELAS1", "ELAS2", "ELAS3", "ELAS4"];
const SHELLS: &[&str] = &["QUAD4", "QUAD4K", "TRIA3", "TRIA3K"];
const SOLIDS: &[&str] = &[
    "HEXA8", "HEXA20", "PENTA", "PENTA6", "PENTA15", "TETRA", "TETRA4", "TETRA10",
];

pub const ELEMENT: &[ElementTable] = &[
    ElementTable {
        kind: Kind::PlyStress,
        types: SHELLS,
        layout: Layout::Ply,
    },
    ElementTable {
        kind: Kind::PlyStrain,
        types: SHELLS,
        layout: Layout::Ply,
    },
    ElementTable {
        kind: Kind::Force,
        types: &["BAR"],
        layout: Layout::Packed(&[
            (n::BAR_A_MOMENT_1, Moment),
            (n::BAR_A_MOMENT_2, Moment),
            (n::BAR_B_MOMENT_1, Moment),
            (n::BAR_B_MOMENT_2, Moment),
            (n::BAR_SHEAR_1, Force),
            (n::BAR_SHEAR_2, Force),
            (n::BAR_AXIAL_FORCE, Force),
            (n::BAR_TORQUE, Moment),
        ]),
    },
    ElementTable {
        kind: Kind::Force,
        types: &["ROD"],
        layout: Layout::Packed(&[(n::ROD_AXIAL_FORCE, Force), (n::ROD_TORQUE, Moment)]),
    },
    ElementTable {
        kind: Kind::Force,
        types: SPRINGS,
        layout: Layout::Packed(&[(n::SPRING_FORCE, Force)]),
    },
    ElementTable {
        kind: Kind::Force,
        types: &["BUSH"],
        layout: Layout::Packed(&[
            ("Bush X Force", Force),
            ("Bush Y Force", Force),
            ("Bush Z Force", Force),
            ("Bush X Moment", Moment),
            ("Bush Y Moment", Moment),
            ("Bush Z Moment", Moment),
        ]),
    },
    ElementTable {
        kind: Kind::Force,
        types: SHELLS,
        layout: Layout::Packed(&[
            ("Plate X Membrane Force", Force),
            ("Plate Y Membrane Force", Force),
            ("Plate XY Membrane Force", Force),
            ("Plate X Moment", Moment),
            ("Plate Y Moment", Moment),
            ("Plate XY Moment", Moment),
            ("Plate XZ Shear Force", Force),
            ("Plate YZ Shear Force", Force),
        ]),
    },
    ElementTable {
        kind: Kind::Force,
        types: &["SHEAR"],
        layout: Layout::Packed(&[
            ("Plate X Membrane Force", Force),
            ("Plate Y Membrane Force", Force),
            ("Plate XY Membrane Force", Force),
        ]),
    },
    ElementTable {
        kind: Kind::Stress,
        types: &["BAR"],
        layout: Layout::BarStress,
    },
    ElementTable {
        kind: Kind::Stress,
        types: &["ROD"],
        layout: Layout::Packed(&[
            (n::ROD_AXIAL_STRESS, Stress),
            ("Rod Torsional Stress", Stress),
        ]),
    },
    ElementTable {
        kind: Kind::Stress,
        types: SPRINGS,
        layout: Layout::Packed(&[("Spring Stress", Stress)]),
    },
    ElementTable {
        kind: Kind::Stress,
        types: &["BUSH"],
        layout: Layout::Packed(&[
            ("Bush X Stress", Stress),
            ("Bush Y Stress", Stress),
            ("Bush Z Stress", Stress),
            ("Bush RX Stress", Stress),
            ("Bush RY Stress", Stress),
            ("Bush RZ Stress", Stress),
        ]),
    },
    ElementTable {
        kind: Kind::Stress,
        types: &["SHEAR"],
        layout: Layout::ShearStress,
    },
    ElementTable {
        kind: Kind::Stress,
        types: SHELLS,
        layout: Layout::ShellStress,
    },
    ElementTable {
        kind: Kind::Stress,
        types: SOLIDS,
        layout: Layout::SolidStress,
    },
];

pub const SHEAR_COLUMNS: [&str; 3] = [
    "Shear Panel X Normal Stress",
    "Shear Panel Y Normal Stress",
    "Shear Panel XY Shear Stress",
];
pub const SHEAR_VON_MISES: &str = "Shear Panel VonMises Stress";

/// Stress recovery points 1..4 of a bar (PBAR C, D, E, F) at each end.
pub const BAR_POINTS: [[&str; 4]; 2] = [
    [
        "Bar EndA Point C Stress",
        "Bar EndA Point D Stress",
        "Bar EndA Point E Stress",
        "Bar EndA Point F Stress",
    ],
    [
        "Bar EndB Point C Stress",
        "Bar EndB Point D Stress",
        "Bar EndB Point E Stress",
        "Bar EndB Point F Stress",
    ],
];
