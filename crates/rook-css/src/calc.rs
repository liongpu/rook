//! Bounded arithmetic for physical lengths and length-percentages.
use crate::{Environment, Kind, Token, computed_length_environment, number, tokenize};

#[derive(Clone, Copy)]
enum Quantity {
    Number(f64),
    Length { px: f64, percent: f64 },
}

impl Quantity {
    fn scale(self, factor: f64) -> Self {
        match self {
            Self::Number(n) => Self::Number(n * factor),
            Self::Length { px, percent } => Self::Length {
                px: px * factor,
                percent: percent * factor,
            },
        }
    }
    fn add(self, other: Self) -> Option<Self> {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => Some(Self::Number(a + b)),
            (
                Self::Length { px, percent },
                Self::Length {
                    px: dp,
                    percent: ds,
                },
            ) => Some(Self::Length {
                px: px + dp,
                percent: percent + ds,
            }),
            _ => None,
        }
    }
    fn bounded(self) -> Option<Self> {
        let usable = |v: f64| v.is_finite() && v.abs() <= 1e12;
        match self {
            Self::Number(n) if usable(n) => Some(self),
            Self::Length { px, percent } if usable(px) && usable(percent) => Some(self),
            _ => None,
        }
    }
}
struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
    font: f64,
    root: f64,
    env: Environment,
}

impl Parser<'_> {
    fn skip_space(&mut self) {
        while self
            .tokens
            .get(self.at)
            .is_some_and(|t| t.kind == Kind::Space)
        {
            self.at += 1;
        }
    }
    fn peek(&self) -> Option<&Kind> {
        self.tokens.get(self.at).map(|t| &t.kind)
    }
    fn sum(&mut self, depth: usize) -> Option<Quantity> {
        let mut result = self.product(depth)?;
        loop {
            self.skip_space();
            let sign = match self.peek() {
                Some(Kind::Delim('+')) => 1.,
                Some(Kind::Delim('-')) => -1.,
                _ => return Some(result),
            };
            if self.at == 0
                || self.tokens[self.at - 1].kind != Kind::Space
                || self.tokens.get(self.at + 1)?.kind != Kind::Space
            {
                return None;
            }
            self.at += 1;
            result = result.add(self.product(depth)?.scale(sign))?.bounded()?;
        }
    }
    fn product(&mut self, depth: usize) -> Option<Quantity> {
        let mut result = self.value(depth)?;
        loop {
            self.skip_space();
            let divide = match self.peek() {
                Some(Kind::Delim('*')) => false,
                Some(Kind::Delim('/')) => true,
                _ => return Some(result),
            };
            self.at += 1;
            let right = self.value(depth)?;
            result = match (result, right, divide) {
                (a, Quantity::Number(n), true) if n != 0. => a.scale(1. / n),
                (a, Quantity::Number(n), false) | (Quantity::Number(n), a, false) => a.scale(n),
                _ => return None,
            }
            .bounded()?;
        }
    }
    fn value(&mut self, depth: usize) -> Option<Quantity> {
        self.skip_space();
        let token = self.tokens.get(self.at)?;
        self.at += 1;
        match &token.kind {
            Kind::Number(v) => Some(Quantity::Number(crate::values::numeric(v)?)),
            Kind::Percentage(v) => Some(Quantity::Length {
                px: 0.,
                percent: crate::values::numeric(v)?,
            }),
            Kind::Dimension(value, unit) => {
                let source = format!("{value}{}", unit.to_ascii_lowercase());
                let px = computed_length_environment(&source, self.font, self.root, None, self.env)
                    .strip_suffix("px")?
                    .parse()
                    .ok()?;
                Some(Quantity::Length { px, percent: 0. })
            }
            Kind::Open('(') => self.group(depth),
            Kind::Function(name) if name.eq_ignore_ascii_case("calc") => self.group(depth),
            _ => None,
        }
    }
    fn group(&mut self, depth: usize) -> Option<Quantity> {
        if depth == 16 {
            return None;
        }
        let v = self.sum(depth + 1)?;
        self.skip_space();
        if self.peek()? != &Kind::Close(')') {
            return None;
        }
        self.at += 1;
        Some(v)
    }
}
fn components(tokens: &[Token], font: f64, root: f64, env: Environment) -> Option<(f64, f64)> {
    if tokens.len() > 128
        || !matches!(tokens.first()?.kind, Kind::Function(ref name) if name.eq_ignore_ascii_case("calc"))
    {
        return None;
    }
    let mut parser = Parser {
        tokens,
        at: 0,
        font,
        root,
        env,
    };
    let result = parser.value(0)?.bounded()?;
    if let Quantity::Length { px, percent } = result
        && parser.at == tokens.len()
    {
        return Some((px, percent));
    }
    None
}

pub(crate) fn valid(tokens: &[Token]) -> bool {
    components(tokens, 16., 16., Environment::default()).is_some()
}
pub(crate) fn computed(
    tokens: &[Token],
    font: f64,
    root: f64,
    base: Option<f64>,
    env: Environment,
) -> Option<String> {
    let (px, percent) = components(tokens, font, root, env)?;
    if let Some(base) = base {
        return Some(format!("{}px", number(px + percent * base / 100.)));
    }
    Some(if percent == 0. {
        format!("{}px", number(px))
    } else if px == 0. {
        format!("{}%", number(percent))
    } else {
        let op = if px < 0. { '-' } else { '+' };
        format!("calc({}% {op} {}px)", number(percent), number(px.abs()))
    })
}

/// Resolve a computed mixed length against the actual containing block.
pub fn resolve_calc(source: &str, base: Option<f64>) -> Option<f64> {
    let (px, percent) = components(&tokenize(source).ok()?, 16., 16., Environment::default())?;
    if percent == 0. {
        Some(px)
    } else {
        Some(px + percent * base? / 100.)
    }
}
