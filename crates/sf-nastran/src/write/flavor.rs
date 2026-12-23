//! Every difference between the solver dialects the writer targets.

use crate::Flavor;

pub(super) struct Traits {
    /// Has PBARL / PBEAML. Without them the computed constants go on PBAR / PBEAM.
    pub library_sections: bool,
    /// Has EIGRL. Without it EIGR (modes) and EIGB (buckling) are written.
    pub lanczos: bool,
    /// Continuation lines carry unique names (NASTRAN-95 sorts the bulk data).
    pub named_continuations: bool,
    /// Executive control needs ID, APP, `SOL n,0` and TIME.
    pub rigid_formats: bool,
    /// Plain shell pressures go on PLOAD2 rather than PLOAD4.
    pub pload2: bool,
    /// Case control keyword for element forces.
    pub force_request: &'static str,
    /// Wants PSOLID `IN` for linear hexa and penta, and grid points at both
    /// ends of a spring.
    pub mystran_quirks: bool,
    /// Has a STRAIN output request.
    pub strain_output: bool,
    /// Solver name used in warnings.
    pub name: &'static str,
    /// Cards this solver does not run and for which nothing equivalent is
    /// generated. They are written as they are, with a warning.
    pub unknown_cards: &'static [&'static str],
}

pub(super) fn traits(flavor: Flavor) -> Traits {
    let msc = Traits {
        library_sections: true,
        lanczos: true,
        named_continuations: false,
        rigid_formats: false,
        pload2: false,
        force_request: "FORCE",
        strain_output: true,
        mystran_quirks: false,
        name: "MSC Nastran",
        unknown_cards: &[],
    };
    match flavor {
        Flavor::Msc => msc,
        // MYSTRAN 19.0.0 has no CBEAM matrices and ignores CTRIA6.
        Flavor::Mystran => Traits {
            force_request: "ELFORCE",
            mystran_quirks: true,
            name: "MYSTRAN",
            unknown_cards: &["CBEAM", "CTRIA6"],
            ..msc
        },
        // COSMIC NASTRAN has its own solid and rigid element cards (CIHEXi,
        // CWEDGE, a different CTETRA, CRIGDi); no translation is attempted.
        Flavor::Nastran95 => Traits {
            library_sections: false,
            lanczos: false,
            named_continuations: true,
            rigid_formats: true,
            pload2: true,
            force_request: "FORCE",
            mystran_quirks: false,
            strain_output: false,
            name: "NASTRAN-95",
            unknown_cards: &[
                "CBEAM", "PBEAM", "CBUSH", "PBUSH", "RBE2", "RBE3", "CTETRA", "CPENTA", "CHEXA", "PSOLID",
                "CTRIA6", "CQUAD8", "MAT9", "SPCD",
            ],
        },
    }
}
