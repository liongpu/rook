//! One bounded CSS mask layer for native PNG paint.
use super::*;

#[derive(Debug)]
pub(super) struct MaskStyle {
    pub url: Option<String>,
    pub luminance: bool,
    pub size: String,
    pub position: String,
    pub repeat: String,
}

impl MaskStyle {
    pub fn from_values(values: &StyleValues) -> Option<Self> {
        use rook_css::prop;
        let value = values.at(prop::MASK_IMAGE);
        (value != "none").then(|| Self {
            url: rook_css::mask_url_value(value),
            luminance: values.at(prop::MASK_MODE) == "luminance",
            size: values.at(prop::MASK_SIZE).to_owned(),
            position: values.at(prop::MASK_POSITION).to_owned(),
            repeat: values.at(prop::MASK_REPEAT).to_owned(),
        })
    }

    pub fn retained_bytes(&self) -> usize {
        self.url.as_ref().map_or(0, String::capacity)
            + self.size.capacity()
            + self.position.capacity()
            + self.repeat.capacity()
            + size_of::<Self>()
            + 128
    }

    pub fn geometry(&self, image: &MaskBitmap, area: Rect) -> Rect {
        let (iw, ih) = image.natural;
        let (w, h) = match self.size.as_str() {
            "cover" | "contain" => {
                let [a, b] = [area.width / iw, area.height / ih];
                let scale = if self.size == "cover" {
                    a.max(b)
                } else {
                    a.min(b)
                };
                (iw * scale, ih * scale)
            }
            _ => {
                let mut size = self.size.split_ascii_whitespace();
                match (
                    dimension(size.next(), area.width),
                    dimension(size.next(), area.height),
                ) {
                    (Some(w), Some(h)) => (w, h),
                    (Some(w), None) => (w, w * ih / iw),
                    (None, Some(h)) => (h * iw / ih, h),
                    (None, None) => (iw, ih),
                }
            }
        };
        let mut position = self.position.split_ascii_whitespace();
        Rect {
            x: area.x + dimension(position.next(), area.width - w).unwrap_or(0.),
            y: area.y + dimension(position.next(), area.height - h).unwrap_or(0.),
            width: w,
            height: h,
        }
    }

    pub fn alpha(&self, image: &MaskBitmap, geom: Rect, x: f64, y: f64) -> u8 {
        if geom.width <= 0. || geom.height <= 0. {
            return 0;
        }
        let mut u = (x - geom.x) / geom.width;
        let mut v = (y - geom.y) / geom.height;
        if matches!(self.repeat.as_str(), "repeat" | "repeat-x") {
            u = u.rem_euclid(1.);
        }
        if matches!(self.repeat.as_str(), "repeat" | "repeat-y") {
            v = v.rem_euclid(1.);
        }
        if !(0. ..1.).contains(&u) || !(0. ..1.).contains(&v) {
            return 0;
        }
        image.sample(u, v, self.luminance)
    }
}

fn dimension(value: Option<&str>, base: f64) -> Option<f64> {
    let v = value?;
    if let Some(percent) = v.strip_suffix('%') {
        Some(percent.parse::<f64>().ok()? * base / 100.)
    } else {
        v.strip_suffix("px")?.parse().ok()
    }
}

/// Alpha and premultiplied luminance channels. No page readback API uses this type.
pub struct MaskBitmap {
    channels: Vec<[u8; 2]>,
    width: usize,
    height: usize,
    natural: (f64, f64),
}

impl MaskBitmap {
    pub fn retained_bytes(&self) -> usize {
        self.channels.capacity() * 2
    }

    pub(super) fn from_rgba(
        width: u32,
        height: u32,
        natural: (f64, f64),
        rgba: &[u8],
        premultiplied: bool,
    ) -> Self {
        let channels = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[r, g, b, a]| {
                let luminance =
                    0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b);
                let opacity = if premultiplied {
                    1.
                } else {
                    f32::from(a) / 255.
                };
                [a, (luminance * opacity).round() as u8]
            })
            .collect();
        Self {
            channels,
            width: width as usize,
            height: height as usize,
            natural,
        }
    }

    fn sample(&self, u: f64, v: f64, luminance: bool) -> u8 {
        let x = (u * self.width as f64 - 0.5).clamp(0., (self.width - 1) as f64);
        let y = (v * self.height as f64 - 0.5).clamp(0., (self.height - 1) as f64);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let get = |x: usize, y: usize| {
            f64::from(self.channels[y * self.width + x][usize::from(luminance)])
        };
        let (fx, fy) = (x.fract(), y.fract());
        let a = get(x0, y0) * (1. - fx) + get(x1, y0) * fx;
        let b = get(x0, y1) * (1. - fx) + get(x1, y1) * fx;
        (a * (1. - fy) + b * fy).round() as u8
    }
}
