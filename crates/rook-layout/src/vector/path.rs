//! Original bounded SVG numeric/path/transform grammar. No XML, URL or IO parser.
use crate::{Result, unsupported};
use tiny_skia::{Path, PathBuilder, Transform};
pub(super) struct Numbers<'a> {
    pub s: &'a [u8],
    pub at: usize,
}
impl<'a> Numbers<'a> {
    pub fn new(s: &'a str) -> Result<Self> {
        if s.len() > 65536 {
            return Err("SVG syntax byte budget exceeded".into());
        }
        Ok(Self {
            s: s.as_bytes(),
            at: 0,
        })
    }
    pub fn skip(&mut self) {
        while self.at < self.s.len()
            && (self.s[self.at].is_ascii_whitespace() || self.s[self.at] == b',')
        {
            self.at += 1;
        }
    }
    pub fn more(&mut self) -> bool {
        self.skip();
        self.at < self.s.len()
    }
    pub fn numeric(&mut self) -> bool {
        self.skip();
        self.s
            .get(self.at)
            .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.'))
    }
    pub fn number(&mut self) -> Result<f64> {
        self.skip();
        let start = self.at;
        if self
            .s
            .get(self.at)
            .is_some_and(|b| matches!(b, b'+' | b'-'))
        {
            self.at += 1;
        }
        let mut digits = 0;
        while self.s.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
            digits += 1;
        }
        if self.s.get(self.at) == Some(&b'.') {
            self.at += 1;
            while self.s.get(self.at).is_some_and(u8::is_ascii_digit) {
                self.at += 1;
                digits += 1;
            }
        }
        if digits == 0 {
            return Err(unsupported("SVG number"));
        }
        if self
            .s
            .get(self.at)
            .is_some_and(|b| matches!(b, b'e' | b'E'))
        {
            self.at += 1;
            if self
                .s
                .get(self.at)
                .is_some_and(|b| matches!(b, b'+' | b'-'))
            {
                self.at += 1;
            }
            let old = self.at;
            while self.s.get(self.at).is_some_and(u8::is_ascii_digit) {
                self.at += 1;
            }
            if old == self.at {
                return Err(unsupported("SVG exponent"));
            }
        }
        let n = std::str::from_utf8(&self.s[start..self.at])
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .ok_or("Invalid SVG number")?;
        if !n.is_finite() || n.abs() > 1_000_000. {
            return Err("SVG number limit exceeded".into());
        }
        Ok(n)
    }
    pub fn flag(&mut self) -> Result<bool> {
        self.skip();
        match self.s.get(self.at) {
            Some(b'0') => {
                self.at += 1;
                Ok(false)
            }
            Some(b'1') => {
                self.at += 1;
                Ok(true)
            }
            _ => Err(unsupported("SVG arc flag")),
        }
    }
}
fn point(p: &mut Numbers<'_>, base: (f64, f64)) -> Result<(f64, f64)> {
    Ok((p.number()? + base.0, p.number()? + base.1))
}
fn arc(
    b: &mut PathBuilder,
    start: (f64, f64),
    end: (f64, f64),
    radii: (f64, f64),
    angle: f64,
    large: bool,
    sweep: bool,
) -> Result<()> {
    let (rx, ry) = radii;
    if start == end {
        return Ok(());
    }
    if rx < 0. || ry < 0. {
        return Err(unsupported("SVG negative arc radius"));
    }
    let mut rx = rx;
    let mut ry = ry;
    if rx == 0. || ry == 0. {
        b.line_to(end.0 as f32, end.1 as f32);
        return Ok(());
    }
    let a = angle.to_radians();
    let (sin, cos) = a.sin_cos();
    let dx = (start.0 - end.0) / 2.;
    let dy = (start.1 - end.1) / 2.;
    let x = cos * dx + sin * dy;
    let y = -sin * dx + cos * dy;
    let lambda = x * x / (rx * rx) + y * y / (ry * ry);
    if !lambda.is_finite() {
        return Err("SVG arc arithmetic limit exceeded".into());
    }
    if lambda > 1. {
        let k = lambda.sqrt();
        rx *= k;
        ry *= k;
    }
    let denom = rx * rx * y * y + ry * ry * x * x;
    let k = if denom == 0. {
        0.
    } else {
        ((rx * rx * ry * ry - denom) / denom).max(0.).sqrt() * if large == sweep { -1. } else { 1. }
    };
    let cx1 = k * rx * y / ry;
    let cy1 = -k * ry * x / rx;
    let cx = cos * cx1 - sin * cy1 + (start.0 + end.0) / 2.;
    let cy = sin * cx1 + cos * cy1 + (start.1 + end.1) / 2.;
    let u = ((x - cx1) / rx, (y - cy1) / ry);
    let v = ((-x - cx1) / rx, (-y - cy1) / ry);
    let theta = u.1.atan2(u.0);
    let mut delta = (u.0 * v.1 - u.1 * v.0).atan2(u.0 * v.0 + u.1 * v.1);
    if !sweep && delta > 0. {
        delta -= std::f64::consts::TAU;
    } else if sweep && delta < 0. {
        delta += std::f64::consts::TAU;
    }
    let steps = (delta.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.) as usize;
    let step = delta / steps as f64;
    let map = |x: f64, y: f64| -> Result<(f32, f32)> {
        let mapped_x = cx + rx * cos * x - ry * sin * y;
        let y = cy + rx * sin * x + ry * cos * y;
        let x = mapped_x;
        if !x.is_finite() || !y.is_finite() || x.abs() > 10_000_000. || y.abs() > 10_000_000. {
            return Err("SVG arc coordinate limit exceeded".into());
        }
        Ok((x as f32, y as f32))
    };
    for i in 0..steps {
        let t = theta + i as f64 * step;
        let t2 = t + step;
        let k = 4. / 3. * (step / 4.).tan();
        let (s, c) = t.sin_cos();
        let (s2, c2) = t2.sin_cos();
        let a = map(c - k * s, s + k * c)?;
        let z = map(c2 + k * s2, s2 - k * c2)?;
        let e = if i + 1 == steps {
            (end.0 as f32, end.1 as f32)
        } else {
            map(c2, s2)?
        };
        b.cubic_to(a.0, a.1, z.0, z.1, e.0, e.1);
    }
    Ok(())
}
pub(super) fn data(source: &str) -> Result<Option<Path>> {
    let mut p = Numbers::new(source)?;
    let mut b = PathBuilder::new();
    let mut cmd = 0u8;
    let mut prev = 0u8;
    let mut at = (0., 0.);
    let mut start = at;
    let mut control = at;
    let mut count = 0;
    while p.more() {
        count += 1;
        if count > 8192 {
            return Err("SVG path segment budget exceeded".into());
        }
        if p.s[p.at].is_ascii_alphabetic() {
            cmd = p.s[p.at];
            p.at += 1;
        } else if !p.numeric() || cmd == 0 {
            return Err(unsupported("SVG path command"));
        }
        let lower = cmd.to_ascii_lowercase();
        let base = if cmd.is_ascii_lowercase() {
            at
        } else {
            (0., 0.)
        };
        if prev == 0 && lower != b'm' {
            return Err(unsupported("SVG path must start with moveto"));
        }
        match lower {
            b'm' => {
                at = point(&mut p, base)?;
                b.move_to(at.0 as f32, at.1 as f32);
                start = at;
                cmd = if cmd.is_ascii_lowercase() { b'l' } else { b'L' };
            }
            b'l' => {
                at = point(&mut p, base)?;
                b.line_to(at.0 as f32, at.1 as f32);
            }
            b'h' => {
                at.0 = p.number()? + base.0;
                b.line_to(at.0 as f32, at.1 as f32);
            }
            b'v' => {
                at.1 = p.number()? + base.1;
                b.line_to(at.0 as f32, at.1 as f32);
            }
            b'c' | b's' => {
                let a = if lower == b'c' {
                    point(&mut p, base)?
                } else if matches!(prev, b'c' | b's') {
                    (2. * at.0 - control.0, 2. * at.1 - control.1)
                } else {
                    at
                };
                let c = point(&mut p, base)?;
                at = point(&mut p, base)?;
                b.cubic_to(
                    a.0 as f32,
                    a.1 as f32,
                    c.0 as f32,
                    c.1 as f32,
                    at.0 as f32,
                    at.1 as f32,
                );
                control = c;
            }
            b'q' | b't' => {
                let a = if lower == b'q' {
                    point(&mut p, base)?
                } else if matches!(prev, b'q' | b't') {
                    (2. * at.0 - control.0, 2. * at.1 - control.1)
                } else {
                    at
                };
                at = point(&mut p, base)?;
                b.quad_to(a.0 as f32, a.1 as f32, at.0 as f32, at.1 as f32);
                control = a;
            }
            b'a' => {
                let rx = p.number()?;
                let ry = p.number()?;
                let angle = p.number()?;
                let large = p.flag()?;
                let sweep = p.flag()?;
                let end = point(&mut p, base)?;
                arc(&mut b, at, end, (rx, ry), angle, large, sweep)?;
                at = end;
            }
            b'z' => {
                b.close();
                at = start;
                cmd = 0;
            }
            _ => return Err(unsupported("SVG path command")),
        }
        if at.0.abs() > 10_000_000. || at.1.abs() > 10_000_000. {
            return Err("SVG path coordinate limit exceeded".into());
        }
        prev = lower;
    }
    Ok(b.finish())
}
pub(super) fn transform(source: &str) -> Result<Transform> {
    let mut p = Numbers::new(source)?;
    let mut out = Transform::identity();
    let mut count = 0;
    while p.more() {
        count += 1;
        if count > 32 {
            return Err("SVG transform count exceeded".into());
        }
        let start = p.at;
        while p.s.get(p.at).is_some_and(u8::is_ascii_alphabetic) {
            p.at += 1;
        }
        let name = std::str::from_utf8(&p.s[start..p.at]).map_err(|_| "Invalid SVG transform")?;
        p.skip();
        if p.s.get(p.at) != Some(&b'(') {
            return Err(unsupported("SVG transform syntax"));
        }
        p.at += 1;
        let mut v = Vec::new();
        while p.numeric() {
            v.push(p.number()? as f32);
            if v.len() > 6 {
                return Err(unsupported("SVG transform arguments"));
            }
        }
        p.skip();
        if p.s.get(p.at) != Some(&b')') {
            return Err(unsupported("SVG transform syntax"));
        }
        p.at += 1;
        let t = match (name, v.as_slice()) {
            ("matrix", [a, b, c, d, e, f]) => Transform::from_row(*a, *b, *c, *d, *e, *f),
            ("translate", [x]) => Transform::from_translate(*x, 0.),
            ("translate", [x, y]) => Transform::from_translate(*x, *y),
            ("scale", [x]) => Transform::from_scale(*x, *x),
            ("scale", [x, y]) => Transform::from_scale(*x, *y),
            ("rotate", [a]) => Transform::from_rotate(*a),
            ("rotate", [a, x, y]) => Transform::from_rotate_at(*a, *x, *y),
            ("skewX", [a]) => Transform::from_row(1., 0., a.to_radians().tan(), 1., 0., 0.),
            ("skewY", [a]) => Transform::from_row(1., a.to_radians().tan(), 0., 1., 0., 0.),
            _ => return Err(unsupported("SVG transform arguments")),
        };
        out = out.pre_concat(t);
        if !out.is_finite() {
            return Err("SVG transform arithmetic limit exceeded".into());
        }
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn elliptical_arc_mapping_and_numeric_limits_are_independent_of_coordinate_order() {
        let p = data("M0 50A50 50 0 0 1 50 0").unwrap().unwrap();
        let r = p.compute_tight_bounds().unwrap();
        assert!(
            r.left().abs() < 0.001
                && r.top().abs() < 0.001
                && (r.right() - 50.).abs() < 0.001
                && (r.bottom() - 50.).abs() < 0.001
        );
        assert!(data("M0 0A-1 1 0 0 0 2 2").is_err());
        assert!(data("M1e308 0").is_err());
        assert!(transform("matrix(1,0,0,1,0,0) rotate(90)").is_ok());
    }
    #[test]
    fn deterministic_malformed_path_and_transform_smoke_never_panics() {
        let alphabet = b"MmZzLlHhVvCcSsQqTtAa0123456789eE+-. ,()\t\n";
        let mut seed = 0x52_4f_4f_4bu64;
        for _ in 0..1200 {
            let mut s = String::new();
            for _ in 0..48 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                s.push(alphabet[(seed >> 32) as usize % alphabet.len()] as char);
            }
            let _ = data(&s);
            let _ = transform(&s);
        }
    }
}
