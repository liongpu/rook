//! Measurement-only canvas contexts. No pixel buffer, paint, readback or font IO.
use super::dom::Host;
use rook_css::Declarations;
use rook_dom::NodeId;
use serde_json::{Value, json};
use std::collections::BTreeMap;
const MAX_CONTEXTS: usize = 128;
const MAX_CALLS: usize = 4096;
const MAX_WORK: usize = 1024 * 1024;
#[derive(Clone)]
struct State {
    font: String,
    size: f64,
    options: rook_font::Options,
    direction: String,
    align: String,
    kerning: String,
    baseline: String,
}
impl Default for State {
    fn default() -> Self {
        Self {
            font: "10px sans-serif".into(),
            size: 10.,
            options: rook_font::Options::default(),
            direction: "inherit".into(),
            align: "start".into(),
            kerning: "auto".into(),
            baseline: "alphabetic".into(),
        }
    }
}
struct Context {
    epoch: u64,
    state: State,
    stack: Vec<State>,
}
#[derive(Default)]
pub(crate) struct Canvases {
    contexts: BTreeMap<NodeId, Context>,
    calls: usize,
    work: usize,
}
impl Canvases {
    fn retained_bytes(&self) -> usize {
        fn heap(s: &State) -> usize {
            s.font.capacity()
                + s.direction.capacity()
                + s.align.capacity()
                + s.kerning.capacity()
                + s.baseline.capacity()
        }
        self.contexts
            .values()
            .map(|c| {
                std::mem::size_of::<Context>()
                    + 64
                    + heap(&c.state)
                    + c.stack.capacity() * std::mem::size_of::<State>()
                    + c.stack.iter().map(heap).sum::<usize>()
            })
            .sum()
    }
}
fn font(
    value: &str,
    base: f64,
    root: f64,
    env: rook_css::Environment,
) -> Result<Option<State>, String> {
    if value.len() > 4096 {
        return Err("canvas font limit exceeded".into());
    }
    let mut d = Declarations::default();
    if !d.set("font", value, "")? || d.entries.iter().any(|e| e.pending.is_some()) {
        return Ok(None);
    }
    if d.get("font-family").is_empty()
        || d.get("font-variant-caps") != "normal"
        || d.get("font-stretch") != "normal"
    {
        return Ok(None);
    }
    if rook_css::tokenize(&d.get("font-size"))?.iter().any(|t| matches!(&t.kind,rook_css::Kind::Dimension(_,u) if matches!(u.as_str(),"ex"|"ch"|"cap"|"ic"|"lh"|"rlh"))) { return Ok(None); }
    let size =
        rook_css::computed_length_environment(&d.get("font-size"), base, root, Some(base), env);
    let Some(size) = size
        .strip_suffix("px")
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|n| n.is_finite() && *n > 0. && *n <= 4096.)
    else {
        return Ok(None);
    };
    let weight = d.get("font-weight");
    let weight = if weight == "bold" {
        700.
    } else if weight == "normal" {
        400.
    } else {
        let Ok(w) = weight.parse::<f64>() else {
            return Ok(None);
        };
        w
    };
    let family_tokens = rook_css::tokenize(&d.get("font-family"))?;
    let mut arabic = false;
    for family in family_tokens.split(|t| t.kind == rook_css::Kind::Comma) {
        let name = family
            .iter()
            .filter_map(|t| match &t.kind {
                rook_css::Kind::Ident(n) | rook_css::Kind::String(n) => Some(n.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();
        if name == "noto sans arabic" {
            arabic = true;
            break;
        }
        if matches!(
            name.as_str(),
            "noto sans"
                | "sans-serif"
                | "serif"
                | "monospace"
                | "system-ui"
                | "cursive"
                | "fantasy"
        ) {
            break;
        }
    }
    d.set("line-height", "normal", "")?;
    d.set("font-size", &(rook_css::number(size) + "px"), "")?;
    if weight == 400. {
        d.set("font-weight", "normal", "")?;
    }
    if weight == 700. {
        d.set("font-weight", "bold", "")?;
    }
    Ok(Some(State {
        font: d.get("font"),
        size,
        options: rook_font::Options {
            bold: weight > 500.,
            italic: d.get("font-style") != "normal",
            arabic,
            ..Default::default()
        },
        ..Default::default()
    }))
}
pub(super) fn operation(
    host: &mut Host,
    op: &str,
    id: NodeId,
    a: &str,
    b: &str,
) -> Result<Value, String> {
    if !host.document.is_html(id, "canvas") {
        return Err("Illegal HTMLCanvasElement receiver".into());
    }
    if op == "canvas_dimension" {
        let default = if a == "width" {
            300
        } else if a == "height" {
            150
        } else {
            return Err("Unknown canvas dimension".into());
        };
        let value = host
            .document
            .attr_ns(id, "", a)?
            .unwrap_or("")
            .trim_start_matches([' ', '\t', '\n', '\r', '\x0c']);
        let value = value.strip_prefix('+').unwrap_or(value);
        let digits: String = value.chars().take_while(char::is_ascii_digit).collect();
        return Ok(json!(
            digits
                .parse::<u32>()
                .ok()
                .filter(|n| *n <= i32::MAX as u32)
                .unwrap_or(default)
        ));
    }
    host.canvases.calls = host.canvases.calls.saturating_add(1);
    if host.canvases.calls > MAX_CALLS {
        return Err("canvas operation budget exceeded".into());
    }
    if host.canvases.retained_bytes() > 256 * 1024 {
        return Err("canvas retained state budget exceeded".into());
    }
    let epoch = host.document.canvas_epoch(id);
    if op == "canvas_context" {
        if a != "2d" {
            return Ok(Value::Bool(false));
        }
        if !host.canvases.contexts.contains_key(&id) {
            if host.canvases.contexts.len() >= MAX_CONTEXTS {
                return Err("canvas context limit exceeded".into());
            }
            host.canvases.contexts.insert(
                id,
                Context {
                    epoch,
                    state: State::default(),
                    stack: Vec::new(),
                },
            );
        }
        return Ok(Value::Bool(true));
    }
    let base = if op == "canvas_font" {
        host.sync_sheets()?;
        host.styles
            .computed(&host.document, id)?
            .values
            .get("font-size")
            .and_then(|s| s.strip_suffix("px"))
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(16.)
    } else {
        16.
    };
    let root = if op == "canvas_font" {
        if let Some(root) = host.document.query(0, "html")?.first() {
            host.styles
                .computed(&host.document, *root)?
                .values
                .get("font-size")
                .and_then(|s| s.strip_suffix("px"))
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(16.)
        } else {
            16.
        }
    } else {
        16.
    };
    let env = host.styles.environment();
    let Some(context) = host.canvases.contexts.get_mut(&id) else {
        return Err("Canvas context not initialized".into());
    };
    if context.epoch != epoch {
        context.epoch = epoch;
        context.state = State::default();
        context.stack = Vec::new();
    }
    let state = &mut context.state;
    let result = match op {
        "canvas_state" => Ok(
            json!({"font":state.font,"direction":state.direction,"textAlign":state.align,"fontKerning":state.kerning,"textBaseline":state.baseline}),
        ),
        "canvas_font" => {
            if let Some(font) = font(a, base, root, env)? {
                state.font = font.font;
                state.size = font.size;
                state.options = font.options;
            }
            Ok(Value::Null)
        }
        "canvas_property" => {
            match a {
                "direction" if matches!(b, "ltr" | "rtl" | "inherit") => state.direction = b.into(),
                "textAlign" if matches!(b, "start" | "end" | "left" | "right" | "center") => {
                    state.align = b.into()
                }
                "textBaseline"
                    if matches!(
                        b,
                        "top" | "hanging" | "middle" | "alphabetic" | "ideographic" | "bottom"
                    ) =>
                {
                    state.baseline = b.into()
                }
                "fontKerning" if matches!(b, "auto" | "normal" | "none") => {
                    state.kerning = b.into()
                }
                _ => (),
            }
            Ok(Value::Null)
        }
        "canvas_save" => {
            if context.stack.len() >= 32 {
                return Err("canvas state stack limit exceeded".into());
            }
            context.stack.push(state.clone());
            Ok(Value::Null)
        }
        "canvas_restore" => {
            if let Some(saved) = context.stack.pop() {
                context.state = saved;
            }
            Ok(Value::Null)
        }
        "canvas_reset" => {
            context.state = State::default();
            context.stack = Vec::new();
            Ok(Value::Null)
        }
        "canvas_measure" => {
            host.canvases.work = host.canvases.work.saturating_add(a.len().max(1));
            if host.canvases.calls > MAX_CALLS || host.canvases.work > MAX_WORK {
                return Err("canvas font work budget exceeded".into());
            }
            let state = state.clone();
            let rtl = if state.direction == "inherit" {
                host.sync_sheets()?;
                host.styles
                    .computed(&host.document, id)?
                    .values
                    .get("direction")
                    .is_some_and(|v| v == "rtl")
            } else {
                state.direction == "rtl"
            };
            let options = rook_font::Options {
                rtl,
                disable_kerning: state.kerning == "none",
                ..state.options
            };
            let m = rook_font::measure(a, state.size, options)?;
            // Canvas preserves a degenerate point at the final glyph origin
            // when the whole run has no ink (e.g. spaces). This is metadata,
            // not a claim that whitespace has a painted outline.
            let empty_origin = if m.has_ink {
                0.
            } else {
                m.glyphs.last().map_or(0., |g| g.x)
            };
            let offset = match state.align.as_str() {
                "center" => m.width / 2.,
                "right" => m.width,
                "start" if rtl => m.width,
                "end" if !rtl => m.width,
                _ => 0.,
            };
            // First available font supplies the stable font/em box even when
            // glyph fallback uses another font. Ink bounds still use all runs.
            let ascent = m.font_ascent.round();
            let descent = m.font_descent.round();
            let em_ascent =
                (m.font_ascent / (m.font_ascent + m.font_descent) * state.size * 64.).round() / 64.;
            let baseline = match state.baseline.as_str() {
                "top" => em_ascent,
                "hanging" => ascent * 0.8,
                "middle" => em_ascent - state.size / 2.,
                "ideographic" => -descent,
                "bottom" => em_ascent - state.size,
                _ => 0.,
            };
            Ok(
                json!({"width":m.width,"actualBoundingBoxLeft":m.left-empty_origin+offset,"actualBoundingBoxRight":m.right+empty_origin-offset,"actualBoundingBoxAscent":m.ascent-baseline,"actualBoundingBoxDescent":m.descent+baseline,"fontBoundingBoxAscent":ascent-baseline,"fontBoundingBoxDescent":descent+baseline}),
            )
        }
        _ => Err("Unknown canvas operation".into()),
    };
    if host.canvases.retained_bytes() > 256 * 1024 {
        return Err("canvas retained state budget exceeded".into());
    }
    result
}
