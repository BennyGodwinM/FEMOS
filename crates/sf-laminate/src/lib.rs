//! Composite laminate strength calculations for Stressfield.
//!
//! * [`Laminate`]: classical lamination theory (ABD, inverse, engineering
//!   constants, thermal resultants).
//! * [`recover_from_resultants`] / [`recover_from_strains`]: ply strains and stresses.
//! * [`evaluate`]: ply failure criteria with exact strength ratios.
//! * [`check_laminate`] / [`envelope`]: first ply failure and load-case envelopes.
//! * [`interlaminar_shear`]: tau_xz, tau_yz through the thickness.
//! * [`curved_beam`]: interlaminar tension (and shear) in a corner radius.
//! * [`analyze_element`]: bridge from finite element shell results.
//!
//! The theory, sign conventions and verification are written up in
//! `docs/theory/laminates.md`.
//!
//! # Sign convention
//!
//! `z` is the element normal, measured from the reference plane. Strain is
//! `eps(z) = eps0 + z kappa` (engineering shear and twist) and
//! `N = ∫sigma dz`, `M = ∫sigma z dz`, so **a positive moment puts the +z face
//! in tension**, and `Qx = ∫tau_xz dz = dMx/dx + dMxy/dy`.
//!
//! # What the application must supply from FE results
//!
//! Per shell element, in the element coordinate system: the membrane forces
//! `Nxx, Nyy, Nxy`, the moments `Mxx, Myy, Mxy` and the transverse shear forces
//! `Qx, Qy` (all per unit width), plus the element material angle and, for
//! thermal cases, the element temperature. MYSTRAN's `ELEMENT ENGINEERING
//! FORCES` table prints moments with the **opposite** sign to the convention
//! above; say which sign the source uses with [`MomentSign`].

#![warn(missing_docs)]

mod bridge;
mod error;
mod failure;
mod ils;
mod ilt;
mod kinematics;
mod laminate;
mod material;
mod math;
mod recovery;
mod strength;

pub use bridge::*;
pub use error::LamError;
pub use failure::*;
pub use ils::*;
pub use ilt::*;
pub use kinematics::*;
pub use laminate::*;
pub use material::*;
pub use recovery::*;
pub use strength::*;
