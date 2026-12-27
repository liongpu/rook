//! Original, deliberately small JavaScript interpreter foundation.
//! This is not an ECMAScript-conformant engine or an OS security boundary.

mod lexer;
mod parser;
mod runtime;

pub use runtime::Value;
use std::time::Duration;

/// Hard ceilings also bound parser work before execution starts.
pub const MAX_SOURCE_BYTES: usize = 64 * 1024;
pub(crate) const MAX_TOKENS: usize = 16 * 1024;
pub(crate) const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Syntax,
    Reference,
    Type,
    Limit,
}

impl Error {
    pub(crate) fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}
impl std::error::Error for Error {}

/// Logical resource budgets, not a substitute for OS CPU/RSS limits.
#[derive(Debug, Clone)]
pub struct Limits {
    pub steps: u64,
    pub allocated_string_bytes: usize,
    pub output_bytes: usize,
    pub wall_time: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            steps: 100_000,
            allocated_string_bytes: 1024 * 1024,
            output_bytes: 64 * 1024,
            wall_time: Duration::from_millis(250),
        }
    }
}

#[derive(Debug)]
pub struct Execution {
    pub value: Value,
    pub console: Vec<String>,
    pub steps: u64,
}

/// Each call starts a fresh realm. No filesystem, network, native evaluation,
/// imports, process APIs, or shared script state are exposed to the script.
pub fn execute(source: &str, limits: Limits) -> Result<Execution, Error> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(Error::new(ErrorKind::Limit, "source byte limit exceeded"));
    }
    let started = std::time::Instant::now();
    let tokens = lexer::lex(source)?;
    let program = parser::parse(tokens)?;
    runtime::run(&program, limits, started)
}
