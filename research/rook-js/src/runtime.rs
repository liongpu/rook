use crate::{
    Error, ErrorKind, Execution, Limits,
    parser::{Expr, Stmt},
};
use std::{collections::BTreeMap, rc::Rc, time::Instant};

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(f64),
    String(Rc<str>),
    Bool(bool),
    Null,
    Undefined,
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(n) if n.is_nan() => write!(f, "NaN"),
            Self::Number(n) if *n == f64::INFINITY => write!(f, "Infinity"),
            Self::Number(n) if *n == f64::NEG_INFINITY => write!(f, "-Infinity"),
            Self::Number(n) if *n == 0.0 => write!(f, "0"),
            Self::Number(n) => write!(f, "{n}"),
            Self::String(s) => write!(f, "{s}"),
            Self::Bool(b) => write!(f, "{b}"),
            Self::Null => write!(f, "null"),
            Self::Undefined => write!(f, "undefined"),
        }
    }
}

impl Value {
    fn truthy(&self) -> bool {
        match self {
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::String(s) => !s.is_empty(),
            Self::Bool(b) => *b,
            Self::Null | Self::Undefined => false,
        }
    }
    fn number(&self) -> f64 {
        match self {
            Self::Number(n) => *n,
            Self::Bool(b) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            Self::Null => 0.0,
            Self::Undefined => f64::NAN,
            Self::String(s) => {
                let text = s.trim();
                if text.is_empty() {
                    0.0
                } else if text == "Infinity" || text == "+Infinity" {
                    f64::INFINITY
                } else if text == "-Infinity" {
                    f64::NEG_INFINITY
                } else if text.contains("inf") || text.contains("Inf") {
                    f64::NAN
                } else {
                    text.parse().unwrap_or(f64::NAN)
                }
            }
        }
    }
}

struct Binding {
    value: Option<Value>,
    constant: bool,
}
struct Runtime {
    scopes: Vec<BTreeMap<String, Binding>>,
    limits: Limits,
    started: Instant,
    steps: u64,
    string_bytes: usize,
    output_bytes: usize,
    console: Vec<String>,
}

pub(crate) fn run(program: &[Stmt], limits: Limits, started: Instant) -> Result<Execution, Error> {
    let mut runtime = Runtime {
        scopes: Vec::new(),
        limits,
        started,
        steps: 0,
        string_bytes: 0,
        output_bytes: 0,
        console: Vec::new(),
    };
    runtime.tick()?;
    let value = runtime.scope(program)?;
    Ok(Execution {
        value,
        console: runtime.console,
        steps: runtime.steps,
    })
}

impl Runtime {
    fn tick(&mut self) -> Result<(), Error> {
        if self.steps >= self.limits.steps {
            return Err(limit("execution step limit exceeded"));
        }
        if self.started.elapsed() >= self.limits.wall_time {
            return Err(limit("wall time limit exceeded"));
        }
        self.steps += 1;
        Ok(())
    }
    fn charge_string(&mut self, bytes: usize) -> Result<(), Error> {
        let next = self
            .string_bytes
            .checked_add(bytes)
            .ok_or_else(|| limit("string budget overflow"))?;
        if next > self.limits.allocated_string_bytes {
            return Err(limit("string allocation limit exceeded"));
        }
        self.string_bytes = next;
        Ok(())
    }
    fn scope(&mut self, statements: &[Stmt]) -> Result<Value, Error> {
        let mut bindings = BTreeMap::new();
        // Predeclare lexical bindings for the temporal dead zone.
        for statement in statements {
            if let Stmt::Declare { name, constant, .. } = statement
                && bindings
                    .insert(
                        name.clone(),
                        Binding {
                            value: None,
                            constant: *constant,
                        },
                    )
                    .is_some()
            {
                return Err(Error::new(
                    ErrorKind::Syntax,
                    format!("duplicate binding: {name}"),
                ));
            }
        }
        self.scopes.push(bindings);
        let result = (|| {
            let mut last = Value::Undefined;
            for statement in statements {
                last = self.statement(statement)?;
            }
            Ok(last)
        })();
        self.scopes.pop();
        result
    }
    fn statement(&mut self, statement: &Stmt) -> Result<Value, Error> {
        self.tick()?;
        match statement {
            Stmt::Empty => Ok(Value::Undefined),
            Stmt::Expr(expr) => self.eval(expr),
            Stmt::Declare { name, init, .. } => {
                let value = if let Some(expr) = init {
                    self.eval(expr)?
                } else {
                    Value::Undefined
                };
                let binding = self
                    .scopes
                    .last_mut()
                    .and_then(|scope| scope.get_mut(name))
                    .ok_or_else(|| {
                        Error::new(ErrorKind::Syntax, "lexical declaration requires a block")
                    })?;
                binding.value = Some(value);
                Ok(Value::Undefined)
            }
            Stmt::Block(body) => self.scope(body),
            Stmt::If(condition, yes, no) => {
                if self.eval(condition)?.truthy() {
                    self.statement(yes)
                } else if let Some(no) = no {
                    self.statement(no)
                } else {
                    Ok(Value::Undefined)
                }
            }
            Stmt::While(condition, body) => {
                let mut last = Value::Undefined;
                while self.eval(condition)?.truthy() {
                    last = self.statement(body)?;
                }
                Ok(last)
            }
        }
    }
    fn binding(&self, name: &str) -> Result<&Binding, Error> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name))
            .ok_or_else(|| Error::new(ErrorKind::Reference, format!("unknown binding: {name}")))
    }
    fn eval(&mut self, expr: &Expr) -> Result<Value, Error> {
        self.tick()?;
        match expr {
            Expr::Literal(value) => {
                if let Value::String(s) = value {
                    self.charge_string(s.len())?;
                }
                Ok(value.clone())
            }
            Expr::Name(name) => self.binding(name)?.value.clone().ok_or_else(|| {
                Error::new(
                    ErrorKind::Reference,
                    format!("binding not initialized: {name}"),
                )
            }),
            Expr::Assign(name, expr) => {
                let value = self.eval(expr)?;
                let binding = self
                    .scopes
                    .iter_mut()
                    .rev()
                    .find_map(|scope| scope.get_mut(name))
                    .ok_or_else(|| {
                        Error::new(ErrorKind::Reference, format!("unknown binding: {name}"))
                    })?;
                if binding.value.is_none() {
                    return Err(Error::new(ErrorKind::Reference, "binding not initialized"));
                }
                if binding.constant {
                    return Err(Error::new(ErrorKind::Type, "assignment to const"));
                }
                binding.value = Some(value.clone());
                Ok(value)
            }
            Expr::Unary(op, expr) => {
                let value = self.eval(expr)?;
                match *op {
                    "!" => Ok(Value::Bool(!value.truthy())),
                    "+" => Ok(Value::Number(value.number())),
                    "-" => Ok(Value::Number(-value.number())),
                    _ => Err(Error::new(ErrorKind::Syntax, "unknown unary operator")),
                }
            }
            Expr::Binary(op, left, right) => {
                let left = self.eval(left)?;
                if *op == "&&" {
                    return if left.truthy() {
                        self.eval(right)
                    } else {
                        Ok(left)
                    };
                }
                if *op == "||" {
                    return if left.truthy() {
                        Ok(left)
                    } else {
                        self.eval(right)
                    };
                }
                let right = self.eval(right)?;
                self.binary(op, left, right)
            }
            Expr::Log(args) => {
                // Charge before append, including the separator and newline.
                let mut line = String::new();
                for (index, arg) in args.iter().enumerate() {
                    let value = self.eval(arg)?;
                    // Number formatting is bounded by f64; strings already obey
                    // the materialized string budget before this temporary copy.
                    let text = match value {
                        Value::Number(n) if n == 0.0 && n.is_sign_negative() => "-0".to_owned(),
                        _ => value.to_string(),
                    };
                    let size = line
                        .len()
                        .checked_add(text.len())
                        .and_then(|n| n.checked_add(usize::from(index > 0)))
                        .ok_or_else(|| limit("output size overflow"))?;
                    self.check_output(size)?;
                    if index > 0 {
                        line.push(' ');
                    }
                    line.push_str(&text);
                }
                self.check_output(line.len())?;
                self.output_bytes += line.len() + 1;
                self.console.push(line);
                Ok(Value::Undefined)
            }
        }
    }
    fn check_output(&self, pending: usize) -> Result<(), Error> {
        let size = self
            .output_bytes
            .checked_add(pending)
            .and_then(|n| n.checked_add(1))
            .ok_or_else(|| limit("output size overflow"))?;
        if size > self.limits.output_bytes {
            return Err(limit("console output limit exceeded"));
        }
        Ok(())
    }
    fn binary(&mut self, op: &str, left: Value, right: Value) -> Result<Value, Error> {
        if op == "+" && (matches!(left, Value::String(_)) || matches!(right, Value::String(_))) {
            let left = left.to_string();
            let right = right.to_string();
            let len = left
                .len()
                .checked_add(right.len())
                .ok_or_else(|| limit("string size overflow"))?;
            self.charge_string(len)?;
            let mut combined = String::with_capacity(len);
            combined.push_str(&left);
            combined.push_str(&right);
            return Ok(Value::String(combined.into()));
        }
        if op == "===" || op == "!==" {
            let equal = left == right;
            return Ok(Value::Bool(if op == "===" { equal } else { !equal }));
        }
        if matches!(op, "<" | "<=" | ">" | ">=") {
            let ordering = match (&left, &right) {
                (Value::String(a), Value::String(b)) => {
                    Some(a.encode_utf16().cmp(b.encode_utf16()))
                }
                _ => left.number().partial_cmp(&right.number()),
            };
            use std::cmp::Ordering::{Equal, Greater, Less};
            return Ok(Value::Bool(matches!(
                (op, ordering),
                ("<", Some(Less))
                    | ("<=", Some(Less | Equal))
                    | (">", Some(Greater))
                    | (">=", Some(Greater | Equal))
            )));
        }
        let a = left.number();
        let b = right.number();
        Ok(Value::Number(match op {
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            "/" => a / b,
            "%" => a % b,
            _ => return Err(Error::new(ErrorKind::Syntax, "unknown binary operator")),
        }))
    }
}

fn limit(message: &str) -> Error {
    Error::new(ErrorKind::Limit, message)
}
