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
mod properties;
pub use properties::{
    INHERITED_MASK, INITIAL_STRS, PROPERTY_COUNT, PROPERTY_TABLE, PropertyValues, prop,
    property_inherited, property_initial, property_name,
};
mod syntax;
mod values;
pub use declarations::{Declaration, Declarations, property_names};
pub use syntax::{
    Kind, Rule, Token, parse_sheet, parse_sheet_environment, parse_sheet_with_deadline, serialize,
    tokenize,
};
pub use values::{
    computed_color, computed_length, computed_length_environment, fragment_url, normalize, number,
    supported,
};
pub type Result<T> = std::result::Result<T, String>;

/// Fast, per-process randomly seeded non-cryptographic hasher for internal
/// bounded tables (selector indices, style/cascade caches, width caches).
#[derive(Clone, Copy)]
pub struct FastBuildHasher(u64);

impl Default for FastBuildHasher {
    #[inline]
    fn default() -> Self {
        use std::hash::{BuildHasher, RandomState};
        use std::sync::OnceLock;
        static SEED: OnceLock<u64> = OnceLock::new();
        Self(*SEED.get_or_init(|| RandomState::new().hash_one(0x517c_c1b7_2722_0a95u64)))
    }
}

pub struct FastHasher(u64);

impl FastHasher {
    #[inline]
    fn mix(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl std::hash::Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        while bytes.len() >= 8 {
            let chunk = u64::from_ne_bytes(bytes[..8].try_into().unwrap());
            self.mix(chunk);
            bytes = &bytes[8..];
        }
        if bytes.len() >= 4 {
            let chunk = u32::from_ne_bytes(bytes[..4].try_into().unwrap()) as u64;
            self.mix(chunk);
            bytes = &bytes[4..];
        }
        if bytes.len() >= 2 {
            let chunk = u16::from_ne_bytes(bytes[..2].try_into().unwrap()) as u64;
            self.mix(chunk);
            bytes = &bytes[2..];
        }
        if let Some(&last) = bytes.first() {
            self.mix(last as u64);
        }
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.mix(i as u64);
    }
    #[inline]
    fn write_u16(&mut self, i: u16) {
        self.mix(i as u64);
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.mix(i as u64);
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.mix(i);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.mix(i as u64);
    }
}

impl std::hash::BuildHasher for FastBuildHasher {
    type Hasher = FastHasher;
    #[inline]
    fn build_hasher(&self) -> FastHasher {
        FastHasher(self.0)
    }
}

pub type FastHashMap<K, V> = std::collections::HashMap<K, V, FastBuildHasher>;
pub type FastHashSet<K> = std::collections::HashSet<K, FastBuildHasher>;
pub const MAX_BYTES: usize = 256 * 1024;
pub const MAX_TOKENS: usize = 65_536;
pub const MAX_DEPTH: usize = 64;
pub const MAX_DECLARATIONS: usize = 4096;
pub const MAX_RULES: usize = 1024;

/// Check the caller's absolute execution cutoff inside native CSS work.
pub fn check_execution_deadline(deadline: Option<std::time::Instant>) -> Result<()> {
    if deadline.is_some_and(|end| std::time::Instant::now() >= end) {
        return Err("execution deadline exceeded".into());
    }
    Ok(())
}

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
