//! Per-document IntersectionObserver state backed by the native layout projection.
use super::dom::Host;
use rook_dom::{Document, Kind, Namespace, NodeId};
use rook_layout::{Rect, Scene, view::View};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

const MAX_OBSERVERS: usize = 256;
const MAX_TARGETS: usize = 128;
const MAX_THRESHOLDS: usize = 32;
const MAX_SAMPLES: usize = 262_144;
const MAX_CLIP_STEPS: usize = 4_194_304;
const MAX_ENTRIES: usize = 4096;
const UPDATE_INTERVAL: Duration = Duration::from_nanos(16_666_667);

type ViewStamp = (u64, u64, u64);

#[derive(Clone, Copy)]
enum Length {
    Pixels(f64),
    Percent(f64),
}

struct Margin([Length; 4]);

impl Margin {
    fn parse(value: &str) -> Result<Self, String> {
        let invalid =
            || "SyntaxError: expected up to four absolute lengths or percentage margins".to_owned();
        let mut sides = [Length::Pixels(0.); 4];
        let mut count = 0;
        for token in rook_css::tokenize(value).map_err(|_| invalid())? {
            use rook_css::Kind;
            if token.kind == Kind::Space {
                continue;
            }
            let side = sides.get_mut(count).ok_or_else(invalid)?;
            let (value, make): (String, fn(f64) -> Length) = match token.kind {
                Kind::Percentage(value) => (value, Length::Percent),
                Kind::Dimension(value, unit)
                    if matches!(unit.as_str(), "px" | "in" | "cm" | "mm" | "q" | "pt" | "pc") =>
                {
                    let length = rook_css::computed_length(&format!("{value}{unit}"), 0., 0., None);
                    (
                        length.strip_suffix("px").ok_or_else(invalid)?.to_owned(),
                        Length::Pixels,
                    )
                }
                _ => return Err(invalid()),
            };
            let amount: f64 = value.parse().map_err(|_| invalid())?;
            if !amount.is_finite() || amount.abs() > 1_000_000. {
                return Err(invalid());
            }
            *side = make(if amount == 0. { 0. } else { amount });
            count += 1;
        }
        match count {
            1 => sides = [sides[0]; 4],
            2 => {
                sides[2] = sides[0];
                sides[3] = sides[1];
            }
            3 => sides[3] = sides[1],
            _ => {}
        }
        Ok(Self(sides))
    }

    fn serialize(&self) -> String {
        self.0
            .iter()
            .map(|side| match *side {
                Length::Pixels(value) => format!("{value}px"),
                Length::Percent(value) => format!("{value}%"),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn expand(&self, rect: Rect, extra: Option<&Self>) -> Rect {
        let pixels = |side| match side {
            Length::Pixels(value) => value,
            Length::Percent(value) => rect.width * value / 100.,
        };
        let [top, right, bottom, left] = std::array::from_fn(|i| {
            pixels(self.0[i]) + extra.map_or(0., |margin| pixels(margin.0[i]))
        });
        Rect {
            x: rect.x - left,
            y: rect.y - top,
            width: (rect.width + left + right).max(0.),
            height: (rect.height + top + bottom).max(0.),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Options {
    root_margin: String,
    scroll_margin: String,
    thresholds: String,
}

#[derive(Clone, Copy, PartialEq)]
struct Observation {
    threshold_index: usize,
    intersecting: bool,
}

struct Target {
    id: NodeId,
    previous: Option<Observation>,
}

#[derive(Serialize)]
struct Entry {
    target: NodeId,
    root_bounds: Option<Rect>,
    bounding_client_rect: Rect,
    intersection_rect: Rect,
    intersection_ratio: f64,
    is_intersecting: bool,
    time: u64,
}

struct Observer {
    root: NodeId,
    root_margin: Margin,
    scroll_margin: Margin,
    thresholds: Vec<f64>,
    targets: Vec<Target>,
    records: Vec<Entry>,
}

#[derive(Default)]
pub(crate) struct Observers {
    observers: BTreeMap<usize, Observer>,
    targets: usize,
    queued: usize,
    emitted: usize,
    samples: usize,
    clip_steps: usize,
    last_view: Option<ViewStamp>,
    deadline: Option<Instant>,
}

impl Observers {
    fn create(&mut self, root: NodeId, options: Options) -> Result<Value, String> {
        if self.observers.len() >= MAX_OBSERVERS {
            return Err("IntersectionObserver creation budget exceeded".into());
        }
        let root_margin = Margin::parse(&options.root_margin)?;
        let scroll_margin = Margin::parse(&options.scroll_margin)?;
        let mut thresholds = Vec::new();
        for s in options.thresholds.split_ascii_whitespace() {
            let threshold: f64 = s.parse().map_err(|_| "Invalid intersection threshold")?;
            if !(0. ..=1.).contains(&threshold) {
                return Err("Invalid intersection threshold".into());
            }
            if thresholds.len() >= MAX_THRESHOLDS {
                return Err("IntersectionObserver threshold budget exceeded".into());
            }
            thresholds.push(threshold);
        }
        if thresholds.is_empty() {
            thresholds.push(0.);
        }
        thresholds.sort_by(f64::total_cmp);
        let id = self.observers.len() + 1;
        let created = json!({
            "id": id,
            "rootMargin": root_margin.serialize(),
            "scrollMargin": scroll_margin.serialize(),
            "thresholds": thresholds,
        });
        self.observers.insert(
            id,
            Observer {
                root,
                root_margin,
                scroll_margin,
                thresholds,
                targets: Vec::new(),
                records: Vec::new(),
            },
        );
        Ok(created)
    }

    pub(super) fn has_targets(&self) -> bool {
        self.targets != 0
    }

    fn needs_sample(&self, stamp: ViewStamp) -> bool {
        self.has_targets() && self.last_view != Some(stamp)
    }

    pub(super) fn next_delay(&self, stamp: ViewStamp) -> Option<Duration> {
        if self.queued != 0 {
            Some(Duration::ZERO)
        } else if self.needs_sample(stamp) {
            Some(self.deadline.map_or(Duration::ZERO, |due| {
                due.saturating_duration_since(Instant::now())
            }))
        } else {
            None
        }
    }
}

struct Geometry<'a> {
    doc: &'a Document,
    scene: &'a Scene,
    view: &'a View,
}

impl Geometry<'_> {
    fn padding_rect(&self, id: NodeId) -> Rect {
        self.view.rect(id, self.scene.boxes[&id].padding_box())
    }

    fn root_bounds(&self, observer: &Observer) -> Option<Rect> {
        let id = observer.root;
        let (bounds, scrollable) = if id == 0 {
            (self.view.scroll_boxes[&0].port, true)
        } else if !self.doc.connected(id) {
            return None;
        } else if let Some(port) = self.view.scroll_boxes.get(&id)
            && (port.clip_x || port.clip_y)
        {
            (self.padding_rect(id), port.x || port.y)
        } else if self.scene.rects.contains_key(&id) {
            (self.view.rect(id, self.scene.bounds(id)), false)
        } else {
            return None;
        };
        Some(
            observer
                .root_margin
                .expand(bounds, scrollable.then_some(&observer.scroll_margin)),
        )
    }

    fn entry(
        &self,
        target: NodeId,
        root: NodeId,
        bounds: Option<Rect>,
        margin: &Margin,
        time: u64,
        steps: &mut usize,
    ) -> Result<Entry, String> {
        let mut entry = Entry {
            target,
            root_bounds: bounds,
            bounding_client_rect: Rect::default(),
            intersection_rect: Rect::default(),
            intersection_ratio: 0.,
            is_intersecting: false,
            time,
        };
        let Some(bounds) = bounds else {
            return Ok(entry);
        };
        if !self.scene.rects.contains_key(&target) || !self.doc.connected(target) || target == root
        {
            return Ok(entry);
        }

        let target_rect = self.view.rect(target, self.scene.bounds(target));
        let mut clipped = overlap(target_rect, bounds, true, true);
        let mut ancestor = self.doc.node(target)?.parent;
        while let Some(id) = ancestor {
            if id == root {
                break;
            }
            *steps += 1;
            if *steps > MAX_CLIP_STEPS {
                return Err("IntersectionObserver ancestor work budget exceeded".into());
            }
            if let (Some(rect), Some(port)) = (clipped, self.view.scroll_boxes.get(&id))
                && (port.clip_x || port.clip_y)
            {
                let mut bounds = if self.doc.node(id)?.namespace == Namespace::Svg {
                    self.view.rect(id, port.port)
                } else {
                    self.padding_rect(id)
                };
                if port.x || port.y {
                    bounds = margin.expand(bounds, None);
                }
                clipped = overlap(rect, bounds, port.clip_x, port.clip_y);
            }
            ancestor = self.doc.node(id)?.parent;
        }
        if ancestor != Some(root) {
            return Ok(entry);
        }
        let intersecting = clipped.is_some();
        let intersection = clipped.unwrap_or_default();
        let area = target_rect.width * target_rect.height;
        entry.bounding_client_rect = target_rect;
        entry.intersection_rect = intersection;
        entry.is_intersecting = intersecting;
        entry.intersection_ratio = if area == 0. {
            f64::from(intersecting)
        } else {
            (intersection.width * intersection.height / area).clamp(0., 1.)
        };
        Ok(entry)
    }
}

// Unlike paint clips, a touching edge has a zero-area rectangle and is not disjoint.
fn overlap(a: Rect, b: Rect, x: bool, y: bool) -> Option<Rect> {
    let (left, right) = if x {
        (a.x.max(b.x), (a.x + a.width).min(b.x + b.width))
    } else {
        (a.x, a.x + a.width)
    };
    let (top, bottom) = if y {
        (a.y.max(b.y), (a.y + a.height).min(b.y + b.height))
    } else {
        (a.y, a.y + a.height)
    };
    (left <= right && top <= bottom).then_some(Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

impl Host {
    pub(super) fn intersection_stamp(&self) -> ViewStamp {
        (
            self.document.identity(),
            self.document.revision(),
            self.scrolls.serial,
        )
    }

    pub(super) fn sample_intersections(&mut self) -> Result<(), String> {
        let stamp = self.intersection_stamp();
        if !self.intersections.needs_sample(stamp) {
            return Ok(());
        }
        let now = Instant::now();
        let deadline = self
            .intersections
            .deadline
            .get_or_insert(now + UPDATE_INTERVAL);
        if now < *deadline {
            return Ok(());
        }
        self.sync_sheets()?;
        let (scene, view) = match self.layout.get_view(
            &self.document,
            &mut self.styles,
            &self.images.rasters,
            &mut self.scrolls,
        ) {
            Ok(view) => view,
            Err(error) if error.starts_with("NotSupportedError: layout ") => {
                // Unsupported CSS must not invalidate the DOM or fabricate observer geometry.
                self.intersections.last_view = Some(self.intersection_stamp());
                self.intersections.deadline = None;
                if self.document.warnings.len() < 32 {
                    self.document
                        .warnings
                        .push(format!("IntersectionObserver: {error}"));
                }
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        let geometry = Geometry {
            doc: &self.document,
            scene,
            view,
        };
        let time = self.jobs.now_ms();
        let state = &mut self.intersections;
        for observer in state
            .observers
            .values_mut()
            .filter(|o| !o.targets.is_empty())
        {
            let bounds = geometry.root_bounds(observer);
            for target in &mut observer.targets {
                state.samples += 1;
                if state.samples > MAX_SAMPLES {
                    return Err("IntersectionObserver sampling budget exceeded".into());
                }
                let entry = geometry.entry(
                    target.id,
                    observer.root,
                    bounds,
                    &observer.scroll_margin,
                    time,
                    &mut state.clip_steps,
                )?;
                let observation = Observation {
                    threshold_index: observer
                        .thresholds
                        .partition_point(|v| *v <= entry.intersection_ratio),
                    intersecting: entry.is_intersecting,
                };
                if target.previous != Some(observation) {
                    if state.emitted >= MAX_ENTRIES {
                        return Err("IntersectionObserver record budget exceeded".into());
                    }
                    observer.records.push(entry);
                    state.emitted += 1;
                    state.queued += 1;
                    target.previous = Some(observation);
                }
            }
        }
        state.last_view = Some((
            self.document.identity(),
            self.document.revision(),
            self.scrolls.serial,
        ));
        state.deadline = None;
        Ok(())
    }
}

pub(super) fn operation(host: &mut Host, op: &str, id: usize, arg: &str) -> Result<Value, String> {
    let state = &mut host.intersections;
    if op == "intersection_create" {
        if !matches!(
            host.document.node(id)?.kind,
            Kind::Element(_) | Kind::Document
        ) {
            return Err("IntersectionObserver root must be an Element or Document".into());
        }
        let options =
            serde_json::from_str(arg).map_err(|_| "Invalid IntersectionObserver options")?;
        return state.create(id, options);
    }
    let observer = state
        .observers
        .get_mut(&id)
        .ok_or("Unknown IntersectionObserver")?;
    match op {
        "intersection_observe" | "intersection_unobserve" => {
            let target: NodeId = arg
                .parse()
                .map_err(|_| "Invalid IntersectionObserver target")?;
            if !matches!(host.document.node(target)?.kind, Kind::Element(_)) {
                return Err("IntersectionObserver target must be an Element".into());
            }
            let position = observer.targets.iter().position(|item| item.id == target);
            if let Some(position) = position {
                if op == "intersection_unobserve" {
                    observer.targets.remove(position);
                    state.targets -= 1;
                }
            } else if op == "intersection_observe" {
                if state.targets >= MAX_TARGETS {
                    return Err("IntersectionObserver target budget exceeded".into());
                }
                observer.targets.push(Target {
                    id: target,
                    previous: None,
                });
                state.targets += 1;
                state.last_view = None;
            }
        }
        "intersection_disconnect" => {
            state.targets -= observer.targets.len();
            observer.targets.clear();
        }
        "intersection_take" => {
            let entries = std::mem::take(&mut observer.records);
            state.queued -= entries.len();
            return Ok(json!({"entries": entries, "active": !observer.targets.is_empty()}));
        }
        _ => return Err("Unknown IntersectionObserver operation".into()),
    }
    if state.targets == 0 {
        state.deadline = None;
    }
    Ok(json!(
        !observer.targets.is_empty() || !observer.records.is_empty()
    ))
}

impl super::Engine {
    pub(super) fn deliver_intersections(&mut self) -> Result<bool, String> {
        if self.host.borrow().intersections.queued == 0 {
            return Ok(false);
        }
        let ready: Vec<_> = self
            .host
            .borrow()
            .intersections
            .observers
            .iter()
            .filter_map(|(&id, observer)| (!observer.records.is_empty()).then_some(id))
            .collect();
        for id in ready {
            if self.has_navigation() {
                return Ok(true);
            }
            super::call_control(
                &mut self.isolate,
                &self.context,
                self.lifecycle.as_ref().ok_or("missing page controller")?,
                "intersection",
                id,
                "",
            )?;
        }
        Ok(self.has_navigation())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_contact_survives_but_an_ancestor_can_remove_it() {
        let target = Rect {
            x: 5.,
            y: 10.,
            width: 6.,
            height: 7.,
        };
        let viewport = Rect {
            x: 0.,
            y: 0.,
            width: 20.,
            height: 10.,
        };
        let edge = overlap(target, viewport, true, true).unwrap();
        assert_eq!((edge.x, edge.y, edge.width, edge.height), (5., 10., 6., 0.));
        let clip = Rect {
            x: 0.,
            y: 0.,
            width: 20.,
            height: 9.,
        };
        assert!(overlap(edge, clip, true, true).is_none());
        assert!(overlap(edge, clip, true, false).is_some());
    }

    #[test]
    fn margins_share_the_original_width_and_convert_absolute_units() {
        let rect = Rect {
            x: 0.,
            y: 0.,
            width: 100.,
            height: 60.,
        };
        let margin = Margin::parse("10%").unwrap();
        let expanded = margin.expand(rect, Some(&margin));
        assert_eq!(
            (expanded.x, expanded.y, expanded.width, expanded.height),
            (-20., -20., 140., 100.)
        );
        assert_eq!(
            Margin::parse("1in /* CSS whitespace */ -2px")
                .unwrap()
                .serialize(),
            "96px -2px 96px -2px"
        );
        assert_eq!(Margin::parse("").unwrap().serialize(), "0px 0px 0px 0px");
        assert!(Margin::parse("1em").is_err());
    }
}
