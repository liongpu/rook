//! Stroke dashing in user space, with an expansion budget before raster stroking.
use super::*;
use tiny_skia::{PathSegment, StrokeDash};

const MAX_PATTERN_VALUES: usize = 64;
const MAX_DASH_INTERVALS: usize = 8192;

impl Builder<'_> {
    pub(super) fn stroke_outline(
        &mut self,
        id: NodeId,
        path: &Path,
        stroke: &Stroke,
        style: &ComputedStyle,
        font: f64,
    ) -> Result<Option<Path>> {
        let pattern = value(style, "stroke-dasharray");
        if pattern == "none" {
            return Ok(path.stroke(stroke, 1.));
        }
        let diagonal = self.view.0.hypot(self.view.1) / 2_f64.sqrt();
        let mut intervals = Vec::new();
        for part in pattern.split(',') {
            if intervals.len() == MAX_PATTERN_VALUES {
                return Err("SVG dash pattern length budget exceeded".into());
            }
            intervals.push(len(part.trim(), diagonal, font)? as f32);
        }
        if intervals.iter().all(|value| *value == 0.) {
            return Ok(path.stroke(stroke, 1.));
        }
        if self.doc.attr_ns(id, "", "pathLength")?.is_some() {
            return Err(unsupported("SVG calibrated dash length"));
        }
        if intervals.len() % 2 == 1 {
            intervals.extend_from_within(..);
        }
        let period: f32 = intervals.iter().sum();
        let (length, contours) = control_polygon_length(path);
        // Each contour can start and end inside a pattern repeat.
        let repeats = (length / f64::from(period)).ceil() + 2. * contours as f64;
        let estimate = (repeats * intervals.len() as f64) as usize;
        self.dash_intervals = self.dash_intervals.saturating_add(estimate);
        if !period.is_finite() || self.dash_intervals > MAX_DASH_INTERVALS {
            return Err("SVG dash expansion budget exceeded".into());
        }
        let offset = len(value(style, "stroke-dashoffset"), diagonal, font)? as f32;
        let dash = StrokeDash::new(intervals, offset).ok_or("invalid SVG dash pattern")?;
        Ok(path.dash(&dash, 1.).and_then(|p| p.stroke(stroke, 1.)))
    }
}

fn control_polygon_length(path: &Path) -> (f64, usize) {
    let mut previous = Point::zero();
    let mut contours = 0;
    let mut length = 0.;
    let mut segments = path.segments();
    segments.set_auto_close(true);
    for segment in segments {
        let mut add = |point: Point| {
            let dx = f64::from(point.x) - f64::from(previous.x);
            let dy = f64::from(point.y) - f64::from(previous.y);
            length += dx.hypot(dy);
            previous = point;
        };
        match segment {
            PathSegment::MoveTo(point) => {
                previous = point;
                contours += 1;
            }
            PathSegment::LineTo(point) => add(point),
            PathSegment::QuadTo(control, end) => {
                add(control);
                add(end);
            }
            PathSegment::CubicTo(first, second, end) => {
                add(first);
                add(second);
                add(end);
            }
            PathSegment::Close => {}
        }
    }
    (length, contours)
}
