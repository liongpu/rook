//! Dense indexed CSS longhand table. Eliminates per-element BTreeMap/String-key overhead.
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Index;

pub const PROPERTY_COUNT: usize = crate::values::PROPERTIES.len() + crate::mask::PROPERTIES.len();

const _: () = assert!(PROPERTY_COUNT == 125);
const _: () = assert!(PROPERTY_COUNT <= 128);

pub mod prop {
    pub const LIST_STYLE_TYPE: usize = 0;
    pub const LIST_STYLE_POSITION: usize = 1;
    pub const LIST_STYLE_IMAGE: usize = 2;
    pub const APPEARANCE: usize = 3;
    pub const POINTER_EVENTS: usize = 4;
    pub const FILL: usize = 5;
    pub const FILL_OPACITY: usize = 6;
    pub const FILL_RULE: usize = 7;
    pub const CLIP_RULE: usize = 8;
    pub const CLIP_PATH: usize = 9;
    pub const MASK: usize = 10;
    pub const MASK_TYPE: usize = 11;
    pub const STROKE: usize = 12;
    pub const STROKE_OPACITY: usize = 13;
    pub const STROKE_WIDTH: usize = 14;
    pub const STROKE_DASHARRAY: usize = 15;
    pub const STROKE_DASHOFFSET: usize = 16;
    pub const STROKE_LINECAP: usize = 17;
    pub const STROKE_LINEJOIN: usize = 18;
    pub const STROKE_MITERLIMIT: usize = 19;
    pub const STOP_COLOR: usize = 20;
    pub const STOP_OPACITY: usize = 21;
    pub const COLOR: usize = 22;
    pub const BACKGROUND_COLOR: usize = 23;
    pub const DISPLAY: usize = 24;
    pub const CONTENT: usize = 25;
    pub const VISIBILITY: usize = 26;
    pub const OPACITY: usize = 27;
    pub const POSITION: usize = 28;
    pub const Z_INDEX: usize = 29;
    pub const BOX_SIZING: usize = 30;
    pub const WIDTH: usize = 31;
    pub const HEIGHT: usize = 32;
    pub const MIN_WIDTH: usize = 33;
    pub const MIN_HEIGHT: usize = 34;
    pub const MAX_WIDTH: usize = 35;
    pub const MAX_HEIGHT: usize = 36;
    pub const TOP: usize = 37;
    pub const RIGHT: usize = 38;
    pub const BOTTOM: usize = 39;
    pub const LEFT: usize = 40;
    pub const MARGIN_TOP: usize = 41;
    pub const MARGIN_RIGHT: usize = 42;
    pub const MARGIN_BOTTOM: usize = 43;
    pub const MARGIN_LEFT: usize = 44;
    pub const PADDING_TOP: usize = 45;
    pub const PADDING_RIGHT: usize = 46;
    pub const PADDING_BOTTOM: usize = 47;
    pub const PADDING_LEFT: usize = 48;
    pub const BORDER_TOP_WIDTH: usize = 49;
    pub const BORDER_RIGHT_WIDTH: usize = 50;
    pub const BORDER_BOTTOM_WIDTH: usize = 51;
    pub const BORDER_LEFT_WIDTH: usize = 52;
    pub const BORDER_TOP_STYLE: usize = 53;
    pub const BORDER_RIGHT_STYLE: usize = 54;
    pub const BORDER_BOTTOM_STYLE: usize = 55;
    pub const BORDER_LEFT_STYLE: usize = 56;
    pub const BORDER_TOP_COLOR: usize = 57;
    pub const BORDER_RIGHT_COLOR: usize = 58;
    pub const BORDER_BOTTOM_COLOR: usize = 59;
    pub const BORDER_LEFT_COLOR: usize = 60;
    pub const FONT_SIZE: usize = 61;
    pub const FONT_FAMILY: usize = 62;
    pub const FONT_WEIGHT: usize = 63;
    pub const FONT_STYLE: usize = 64;
    pub const FONT_STRETCH: usize = 65;
    pub const FONT_VARIANT_CAPS: usize = 66;
    pub const FONT_VARIANT_LIGATURES: usize = 67;
    pub const FONT_VARIANT_NUMERIC: usize = 68;
    pub const FONT_VARIANT_EAST_ASIAN: usize = 69;
    pub const FONT_VARIANT_ALTERNATES: usize = 70;
    pub const FONT_VARIANT_POSITION: usize = 71;
    pub const FONT_VARIANT_EMOJI: usize = 72;
    pub const FONT_SIZE_ADJUST: usize = 73;
    pub const FONT_LANGUAGE_OVERRIDE: usize = 74;
    pub const FONT_KERNING: usize = 75;
    pub const FONT_OPTICAL_SIZING: usize = 76;
    pub const FONT_FEATURE_SETTINGS: usize = 77;
    pub const FONT_VARIATION_SETTINGS: usize = 78;
    pub const FONT_SYNTHESIS_WEIGHT: usize = 79;
    pub const FONT_SYNTHESIS_STYLE: usize = 80;
    pub const FONT_SYNTHESIS_SMALL_CAPS: usize = 81;
    pub const FONT_PALETTE: usize = 82;
    pub const LINE_HEIGHT: usize = 83;
    pub const TEXT_ALIGN: usize = 84;
    pub const TABLE_LAYOUT: usize = 85;
    pub const BORDER_COLLAPSE: usize = 86;
    pub const BORDER_SPACING: usize = 87;
    pub const CAPTION_SIDE: usize = 88;
    pub const VERTICAL_ALIGN: usize = 89;
    pub const TEXT_TRANSFORM: usize = 90;
    pub const WHITE_SPACE: usize = 91;
    pub const DIRECTION: usize = 92;
    pub const OVERFLOW_X: usize = 93;
    pub const OVERFLOW_Y: usize = 94;
    pub const FLEX_DIRECTION: usize = 95;
    pub const FLEX_WRAP: usize = 96;
    pub const FLEX_GROW: usize = 97;
    pub const FLEX_SHRINK: usize = 98;
    pub const FLEX_BASIS: usize = 99;
    pub const ORDER: usize = 100;
    pub const JUSTIFY_CONTENT: usize = 101;
    pub const ALIGN_ITEMS: usize = 102;
    pub const ALIGN_SELF: usize = 103;
    pub const ALIGN_CONTENT: usize = 104;
    pub const GRID_TEMPLATE_COLUMNS: usize = 105;
    pub const GRID_TEMPLATE_ROWS: usize = 106;
    pub const GRID_TEMPLATE_AREAS: usize = 107;
    pub const GRID_AUTO_COLUMNS: usize = 108;
    pub const GRID_AUTO_ROWS: usize = 109;
    pub const GRID_AUTO_FLOW: usize = 110;
    pub const GRID_COLUMN_START: usize = 111;
    pub const GRID_COLUMN_END: usize = 112;
    pub const GRID_ROW_START: usize = 113;
    pub const GRID_ROW_END: usize = 114;
    pub const JUSTIFY_ITEMS: usize = 115;
    pub const JUSTIFY_SELF: usize = 116;
    pub const ROW_GAP: usize = 117;
    pub const COLUMN_GAP: usize = 118;
    pub const CURSOR: usize = 119;
    pub const MASK_IMAGE: usize = 120;
    pub const MASK_MODE: usize = 121;
    pub const MASK_SIZE: usize = 122;
    pub const MASK_POSITION: usize = 123;
    pub const MASK_REPEAT: usize = 124;

    #[inline]
    pub fn id(name: &str) -> Option<usize> {
        Some(match name {
            "list-style-type" => LIST_STYLE_TYPE,
            "list-style-position" => LIST_STYLE_POSITION,
            "list-style-image" => LIST_STYLE_IMAGE,
            "appearance" => APPEARANCE,
            "pointer-events" => POINTER_EVENTS,
            "fill" => FILL,
            "fill-opacity" => FILL_OPACITY,
            "fill-rule" => FILL_RULE,
            "clip-rule" => CLIP_RULE,
            "clip-path" => CLIP_PATH,
            "mask" => MASK,
            "mask-type" => MASK_TYPE,
            "stroke" => STROKE,
            "stroke-opacity" => STROKE_OPACITY,
            "stroke-width" => STROKE_WIDTH,
            "stroke-dasharray" => STROKE_DASHARRAY,
            "stroke-dashoffset" => STROKE_DASHOFFSET,
            "stroke-linecap" => STROKE_LINECAP,
            "stroke-linejoin" => STROKE_LINEJOIN,
            "stroke-miterlimit" => STROKE_MITERLIMIT,
            "stop-color" => STOP_COLOR,
            "stop-opacity" => STOP_OPACITY,
            "color" => COLOR,
            "background-color" => BACKGROUND_COLOR,
            "display" => DISPLAY,
            "content" => CONTENT,
            "visibility" => VISIBILITY,
            "opacity" => OPACITY,
            "position" => POSITION,
            "z-index" => Z_INDEX,
            "box-sizing" => BOX_SIZING,
            "width" => WIDTH,
            "height" => HEIGHT,
            "min-width" => MIN_WIDTH,
            "min-height" => MIN_HEIGHT,
            "max-width" => MAX_WIDTH,
            "max-height" => MAX_HEIGHT,
            "top" => TOP,
            "right" => RIGHT,
            "bottom" => BOTTOM,
            "left" => LEFT,
            "margin-top" => MARGIN_TOP,
            "margin-right" => MARGIN_RIGHT,
            "margin-bottom" => MARGIN_BOTTOM,
            "margin-left" => MARGIN_LEFT,
            "padding-top" => PADDING_TOP,
            "padding-right" => PADDING_RIGHT,
            "padding-bottom" => PADDING_BOTTOM,
            "padding-left" => PADDING_LEFT,
            "border-top-width" => BORDER_TOP_WIDTH,
            "border-right-width" => BORDER_RIGHT_WIDTH,
            "border-bottom-width" => BORDER_BOTTOM_WIDTH,
            "border-left-width" => BORDER_LEFT_WIDTH,
            "border-top-style" => BORDER_TOP_STYLE,
            "border-right-style" => BORDER_RIGHT_STYLE,
            "border-bottom-style" => BORDER_BOTTOM_STYLE,
            "border-left-style" => BORDER_LEFT_STYLE,
            "border-top-color" => BORDER_TOP_COLOR,
            "border-right-color" => BORDER_RIGHT_COLOR,
            "border-bottom-color" => BORDER_BOTTOM_COLOR,
            "border-left-color" => BORDER_LEFT_COLOR,
            "font-size" => FONT_SIZE,
            "font-family" => FONT_FAMILY,
            "font-weight" => FONT_WEIGHT,
            "font-style" => FONT_STYLE,
            "font-stretch" => FONT_STRETCH,
            "font-variant-caps" => FONT_VARIANT_CAPS,
            "font-variant-ligatures" => FONT_VARIANT_LIGATURES,
            "font-variant-numeric" => FONT_VARIANT_NUMERIC,
            "font-variant-east-asian" => FONT_VARIANT_EAST_ASIAN,
            "font-variant-alternates" => FONT_VARIANT_ALTERNATES,
            "font-variant-position" => FONT_VARIANT_POSITION,
            "font-variant-emoji" => FONT_VARIANT_EMOJI,
            "font-size-adjust" => FONT_SIZE_ADJUST,
            "font-language-override" => FONT_LANGUAGE_OVERRIDE,
            "font-kerning" => FONT_KERNING,
            "font-optical-sizing" => FONT_OPTICAL_SIZING,
            "font-feature-settings" => FONT_FEATURE_SETTINGS,
            "font-variation-settings" => FONT_VARIATION_SETTINGS,
            "font-synthesis-weight" => FONT_SYNTHESIS_WEIGHT,
            "font-synthesis-style" => FONT_SYNTHESIS_STYLE,
            "font-synthesis-small-caps" => FONT_SYNTHESIS_SMALL_CAPS,
            "font-palette" => FONT_PALETTE,
            "line-height" => LINE_HEIGHT,
            "text-align" => TEXT_ALIGN,
            "table-layout" => TABLE_LAYOUT,
            "border-collapse" => BORDER_COLLAPSE,
            "border-spacing" => BORDER_SPACING,
            "caption-side" => CAPTION_SIDE,
            "vertical-align" => VERTICAL_ALIGN,
            "text-transform" => TEXT_TRANSFORM,
            "white-space" => WHITE_SPACE,
            "direction" => DIRECTION,
            "overflow-x" => OVERFLOW_X,
            "overflow-y" => OVERFLOW_Y,
            "flex-direction" => FLEX_DIRECTION,
            "flex-wrap" => FLEX_WRAP,
            "flex-grow" => FLEX_GROW,
            "flex-shrink" => FLEX_SHRINK,
            "flex-basis" => FLEX_BASIS,
            "order" => ORDER,
            "justify-content" => JUSTIFY_CONTENT,
            "align-items" => ALIGN_ITEMS,
            "align-self" => ALIGN_SELF,
            "align-content" => ALIGN_CONTENT,
            "grid-template-columns" => GRID_TEMPLATE_COLUMNS,
            "grid-template-rows" => GRID_TEMPLATE_ROWS,
            "grid-template-areas" => GRID_TEMPLATE_AREAS,
            "grid-auto-columns" => GRID_AUTO_COLUMNS,
            "grid-auto-rows" => GRID_AUTO_ROWS,
            "grid-auto-flow" => GRID_AUTO_FLOW,
            "grid-column-start" => GRID_COLUMN_START,
            "grid-column-end" => GRID_COLUMN_END,
            "grid-row-start" => GRID_ROW_START,
            "grid-row-end" => GRID_ROW_END,
            "justify-items" => JUSTIFY_ITEMS,
            "justify-self" => JUSTIFY_SELF,
            "row-gap" => ROW_GAP,
            "column-gap" => COLUMN_GAP,
            "cursor" => CURSOR,
            "mask-image" => MASK_IMAGE,
            "mask-mode" => MASK_MODE,
            "mask-size" => MASK_SIZE,
            "mask-position" => MASK_POSITION,
            "mask-repeat" => MASK_REPEAT,
            _ => return None,
        })
    }
}

const fn build_table() -> [(&'static str, &'static str, bool); PROPERTY_COUNT] {
    let mut table = [("", "", false); PROPERTY_COUNT];
    let mut i = 0;
    while i < crate::values::PROPERTIES.len() {
        table[i] = crate::values::PROPERTIES[i];
        i += 1;
    }
    let mut j = 0;
    while j < crate::mask::PROPERTIES.len() {
        table[i + j] = crate::mask::PROPERTIES[j];
        j += 1;
    }
    table
}

pub const PROPERTY_TABLE: [(&str, &str, bool); PROPERTY_COUNT] = build_table();

const fn build_initial_strs() -> [&'static str; PROPERTY_COUNT] {
    let mut out = [""; PROPERTY_COUNT];
    let mut i = 0;
    while i < PROPERTY_COUNT {
        out[i] = PROPERTY_TABLE[i].1;
        i += 1;
    }
    out
}

pub const INITIAL_STRS: [&str; PROPERTY_COUNT] = build_initial_strs();

const fn build_inherited_mask() -> u128 {
    let mut mask = 0u128;
    let mut i = 0;
    while i < PROPERTY_COUNT {
        if PROPERTY_TABLE[i].2 {
            mask |= 1u128 << i;
        }
        i += 1;
    }
    mask
}

pub const INHERITED_MASK: u128 = build_inherited_mask();

#[inline]
pub const fn property_name(id: usize) -> &'static str {
    PROPERTY_TABLE[id].0
}

#[inline]
pub const fn property_initial(id: usize) -> &'static str {
    PROPERTY_TABLE[id].1
}

#[inline]
pub const fn property_inherited(id: usize) -> bool {
    PROPERTY_TABLE[id].2
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PropertyValues(Box<[Cow<'static, str>]>);

impl Default for PropertyValues {
    fn default() -> Self {
        let mut values = Vec::with_capacity(PROPERTY_COUNT);
        values.extend(INITIAL_STRS.iter().copied().map(Cow::Borrowed));
        Self(values.into_boxed_slice())
    }
}

impl PropertyValues {
    #[inline]
    pub fn inherit_from(parent: &Self) -> Self {
        let mut values = Vec::with_capacity(PROPERTY_COUNT);
        values.extend(INITIAL_STRS.iter().copied().map(Cow::Borrowed));
        let mut mask = INHERITED_MASK;
        while mask != 0 {
            let id = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            values[id] = parent.0[id].clone();
        }
        Self(values.into_boxed_slice())
    }

    #[inline]
    pub fn at(&self, id: usize) -> &str {
        self.0[id].as_ref()
    }

    #[inline]
    pub fn at_cow(&self, id: usize) -> &Cow<'static, str> {
        &self.0[id]
    }

    #[inline]
    pub fn at_mut(&mut self, id: usize) -> &mut Cow<'static, str> {
        &mut self.0[id]
    }

    #[inline]
    pub fn set(&mut self, id: usize, value: impl Into<Cow<'static, str>>) {
        self.0[id] = value.into();
    }

    #[inline]
    pub fn get(&self, name: &str) -> Option<&str> {
        prop::id(name).map(|id| self.0[id].as_ref())
    }

    #[inline]
    pub fn contains_key(&self, name: &str) -> bool {
        prop::id(name).is_some()
    }

    #[inline]
    pub fn insert(&mut self, name: &str, value: impl Into<Cow<'static, str>>) -> bool {
        if let Some(id) = prop::id(name) {
            self.0[id] = value.into();
            true
        } else {
            false
        }
    }

    #[inline]
    pub const fn len(&self) -> usize {
        PROPERTY_COUNT
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        false
    }

    pub fn iter(&self) -> impl Iterator<Item = (&'static str, &str)> {
        PROPERTY_TABLE
            .iter()
            .zip(self.0.iter())
            .map(|(spec, value)| (spec.0, value.as_ref()))
    }

    pub fn to_btree_map(&self) -> BTreeMap<String, String> {
        self.iter()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    }

    pub fn from_btree_map(map: &BTreeMap<String, String>) -> Self {
        let mut out = Self::default();
        for (name, value) in map {
            if let Some(id) = prop::id(name) {
                out.0[id] = Cow::Owned(value.clone());
            }
        }
        out
    }

    pub fn heap_bytes(&self) -> usize {
        let mut bytes = std::mem::size_of::<[Cow<'static, str>; PROPERTY_COUNT]>();
        for value in self.0.iter() {
            if let Cow::Owned(s) = value {
                bytes += s.capacity();
            }
        }
        bytes
    }
}

impl Index<&str> for PropertyValues {
    type Output = Cow<'static, str>;

    #[inline]
    fn index(&self, name: &str) -> &Self::Output {
        let id = prop::id(name).expect("unknown CSS longhand property");
        &self.0[id]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn property_table_matches_defaults_and_id_lookup() {
        let defaults: Vec<_> = crate::property_defaults().collect();
        assert_eq!(defaults.len(), PROPERTY_COUNT);
        for (index, &(name, initial, inherited)) in defaults.iter().enumerate() {
            assert_eq!(PROPERTY_TABLE[index], (name, initial, inherited));
            assert_eq!(prop::id(name), Some(index));
            assert_eq!(property_name(index), name);
            assert_eq!(property_initial(index), initial);
            assert_eq!(property_inherited(index), inherited);
            assert_eq!((INHERITED_MASK & (1u128 << index)) != 0, inherited);
        }
        assert_eq!(prop::id("--custom"), None);
        assert_eq!(prop::id("not-a-property"), None);
    }
}
