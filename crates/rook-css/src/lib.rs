//! Bounded, original CSS syntax and value processing. No IO or script authority.
mod calc;
pub use calc::resolve_calc;
mod declarations;
mod flex;
mod font;
mod font_values;
pub use font::stretch_percent;
pub use font_values::{
    computed_features as computed_font_features, computed_style as computed_font_style,
    computed_variant as computed_font_variant, computed_variations as computed_font_variations,
    shaping_features,
};
mod grid;
pub use grid::{
    GridArea, GridAreas, GridBreadth, GridLine, GridTrack, MAX_GRID_TRACKS, computed_grid_tracks,
    grid_areas, grid_line, grid_tracks,
};
mod imports;
mod mask;
pub use mask::{mask_url_value, serialize_mask_url};
mod media;
pub use imports::imports;
pub use media::Environment;
mod named_colors;
mod syntax;
mod values;
pub use declarations::{Declaration, Declarations, property_names};
pub use syntax::{Kind, Rule, Token, parse_sheet, parse_sheet_environment, serialize, tokenize};
pub use values::{
    computed_color, computed_length, computed_length_environment, fragment_url, normalize, number,
    supported,
};
pub type Result<T> = std::result::Result<T, String>;
pub const MAX_BYTES: usize = 256 * 1024;
pub const MAX_TOKENS: usize = 65_536;
pub const MAX_DEPTH: usize = 64;
pub const MAX_DECLARATIONS: usize = 4096;
pub const MAX_RULES: usize = 1024;

pub fn initial_values() -> Vec<(&'static str, &'static str)> {
    property_defaults()
        .map(|(name, value, _)| (name, value))
        .collect()
}

pub fn property_defaults() -> impl Iterator<Item = (&'static str, &'static str, bool)> {
    values::PROPERTIES.iter().chain(mask::PROPERTIES).copied()
}

pub fn inherited(name: &str) -> bool {
    values::PROPERTIES.iter().any(|p| p.0 == name && p.2)
}

pub fn table_display_is_internal(display: &str) -> bool {
    matches!(
        display,
        "table-caption"
            | "table-cell"
            | "table-row"
            | "table-row-group"
            | "table-header-group"
            | "table-footer-group"
            | "table-column"
            | "table-column-group"
    )
}
