//! The display options each graphics view keeps to itself. The active view's
//! live in the settings, where every command and pane already works on them;
//! the others hold their own here and are lent to the settings to be drawn.

use crate::gfx::config::{
    ColorBy, ConversionChoice, DisplayMode, MapChoice, SplitChoice, SymbolSets, ViewConfig,
};
use serde::{Deserialize, Serialize};

macro_rules! look {
    ($($field:ident: $ty:ty,)*) => {
        #[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
        pub struct Look {
            $(pub $field: $ty,)*
        }

        impl Look {
            pub fn of(v: &ViewConfig) -> Look {
                Look { $($field: v.$field,)* }
            }

            /// Exchanges these options with the ones in the settings.
            pub fn swap(&mut self, v: &mut ViewConfig) {
                $(std::mem::swap(&mut self.$field, &mut v.$field);)*
            }
        }
    };
}

look! {
    display_mode: DisplayMode,
    color_by: ColorBy,
    perspective: bool,
    show_elements: bool,
    show_nodes: bool,
    show_node_labels: bool,
    show_element_labels: bool,
    show_loads: bool,
    show_constraints: bool,
    show_coord_systems: bool,
    show_basic_triad: bool,
    show_view_axes: bool,
    show_legend: bool,
    show_title: bool,
    symbol_sets: SymbolSets,
    free_edges_only: bool,
    contour_map: MapChoice,
    contour_levels: u32,
    contour_reversed: bool,
    contour_average: bool,
    contour_conversion: ConversionChoice,
    contour_split: SplitChoice,
    show_undeformed: bool,
    show_points: bool,
    show_curves: bool,
    show_surfaces: bool,
}

impl Default for Look {
    fn default() -> Self {
        Look::of(&ViewConfig::default())
    }
}
