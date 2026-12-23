//! Meshing defaults, saved with the other settings. "Restore defaults" in the
//! Meshing Toolbox puts back the company (or built-in) values.

use serde::{Deserialize, Serialize};
use sf_mesh::between::BetweenOptions;
use sf_mesh::copy::CopyOptions;
use sf_mesh::merge::{ConstraintRule, Keep, MergeOptions};
use sf_mesh::quality::Thresholds;
use sf_mesh::refine::CombineOptions;
use sf_mesh::sweep::SweepOptions;
use sf_mesh::{IdRule, IdRules};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct QualityLimits {
    pub aspect: f64,
    pub skew: f64,
    pub taper: f64,
    pub warp: f64,
    pub jacobian: f64,
    pub min_angle: f64,
    pub max_angle: f64,
}

impl Default for QualityLimits {
    fn default() -> Self {
        let t = Thresholds::default();
        QualityLimits {
            aspect: t.aspect,
            skew: t.skew,
            taper: t.taper,
            warp: t.warp,
            jacobian: t.jacobian,
            min_angle: t.min_angle,
            max_angle: t.max_angle,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MeshSettings {
    /// Coincidence distance for merging and checks, in model units.
    pub tolerance: f64,
    pub merge_keep_highest: bool,
    pub merge_same_output_cs: bool,
    pub merge_keep_constraints_apart: bool,
    /// Points this close stay one node on a revolve axis.
    pub weld_tolerance: f64,
    /// First ids to try for new entities; 0 means one past the largest.
    pub node_start: u32,
    pub element_start: u32,
    pub property_start: u32,
    pub group_start: u32,
    /// The most entities one operation may create.
    pub max_new: u64,
    pub combine_max_fold: f64,
    pub combine_max_angle_error: f64,
    pub quality: QualityLimits,
}

impl Default for MeshSettings {
    fn default() -> Self {
        let merge = MergeOptions::default();
        let combine = CombineOptions::default();
        MeshSettings {
            tolerance: merge.tolerance,
            merge_keep_highest: false,
            merge_same_output_cs: true,
            merge_keep_constraints_apart: false,
            weld_tolerance: SweepOptions::default().weld_tolerance,
            node_start: 0,
            element_start: 0,
            property_start: 0,
            group_start: 0,
            max_new: CopyOptions::default().max_new,
            combine_max_fold: combine.max_fold,
            combine_max_angle_error: combine.max_angle_error,
            quality: QualityLimits::default(),
        }
    }
}

impl MeshSettings {
    /// Keeps a hand-edited file from making an operation misbehave.
    pub fn sanitise(&mut self) {
        let d = MeshSettings::default();
        let fix = |v: &mut f64, d: f64| {
            if !(v.is_finite() && *v >= 0.0) {
                *v = d;
            }
        };
        fix(&mut self.tolerance, d.tolerance);
        fix(&mut self.weld_tolerance, d.weld_tolerance);
        fix(&mut self.combine_max_fold, d.combine_max_fold);
        fix(&mut self.combine_max_angle_error, d.combine_max_angle_error);
        let q = &mut self.quality;
        fix(&mut q.aspect, d.quality.aspect);
        fix(&mut q.skew, d.quality.skew);
        fix(&mut q.taper, d.quality.taper);
        fix(&mut q.warp, d.quality.warp);
        fix(&mut q.min_angle, d.quality.min_angle);
        fix(&mut q.max_angle, d.quality.max_angle);
        if !q.jacobian.is_finite() {
            q.jacobian = d.quality.jacobian;
        }
        self.max_new = self.max_new.clamp(1, 100_000_000);
    }

    pub fn rules(&self) -> IdRules {
        IdRules {
            node: IdRule {
                start: self.node_start,
            },
            element: IdRule {
                start: self.element_start,
            },
            property: IdRule {
                start: self.property_start,
            },
            group: IdRule {
                start: self.group_start,
            },
        }
    }

    pub fn between(&self) -> BetweenOptions {
        BetweenOptions {
            rules: self.rules(),
            max_new: self.max_new,
            ..BetweenOptions::default()
        }
    }

    pub fn copy(&self) -> CopyOptions {
        CopyOptions {
            rules: self.rules(),
            max_new: self.max_new,
            ..CopyOptions::default()
        }
    }

    pub fn sweep(&self) -> SweepOptions {
        SweepOptions {
            rules: self.rules(),
            max_new: self.max_new,
            weld_tolerance: self.weld_tolerance,
            ..SweepOptions::default()
        }
    }

    pub fn merge(&self) -> MergeOptions {
        MergeOptions {
            tolerance: self.tolerance,
            keep: if self.merge_keep_highest {
                Keep::Highest
            } else {
                Keep::Lowest
            },
            same_output_cs: self.merge_same_output_cs,
            constraints: if self.merge_keep_constraints_apart {
                ConstraintRule::KeepApart
            } else {
                ConstraintRule::Combine
            },
            ..MergeOptions::default()
        }
    }

    pub fn combine(&self) -> CombineOptions {
        CombineOptions {
            max_fold: self.combine_max_fold,
            max_angle_error: self.combine_max_angle_error,
        }
    }

    pub fn thresholds(&self) -> Thresholds {
        let q = &self.quality;
        Thresholds {
            aspect: q.aspect,
            skew: q.skew,
            taper: q.taper,
            warp: q.warp,
            jacobian: q.jacobian,
            min_angle: q.min_angle,
            max_angle: q.max_angle,
        }
    }
}
