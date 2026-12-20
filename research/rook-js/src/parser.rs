use crate::{Error, ErrorKind, MAX_DEPTH, lexer::Token, runtime::Value};

#[derive(Debug)]
pub(crate) enum Expr {
    Literal(Value),
    Name(String),
    Unary(&'static str, Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    Assign(String, Box<Expr>),
    Log(Vec<Expr>),
}

#[derive(Debug)]
pub(crate) enum Stmt {
    Empty,
    Expr(Expr),
    Declare {
        name: String,
        constant: bool,
        init: Option<Expr>,
    },
    Block(Vec<Stmt>),
    If(Expr, Box<Stmt>, Option<Box<Stmt>>),
    While(Expr, Box<Stmt>),
}

fn syntax(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::Syntax, message)
}

pub(crate) fn parse(tokens: Vec<Token>) -> Result<Vec<Stmt>, Error> {
    let mut parser = Parser {
        tokens,
        cursor: 0,
        depth: 0,
    };
    let mut result = Vec::new();
    while parser.peek() != &Token::End {
        result.push(parser.statement()?);
    }
    validate_scope(&result)?;
    Ok(result)
}

struct Parser {
    tokens: Vec<Token>,
    cursor: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.tokens[self.cursor]
    }
    fn take(&mut self) -> Token {
        let token = self.tokens[self.cursor].clone();
        if token != Token::End {
            self.cursor += 1;
        }
        token
    }
    fn symbol(&mut self, symbol: &str) -> bool {
        if matches!(self.peek(), Token::Symbol(s) if *s == symbol) {
            self.take();
            true
        } else {
            false
        }
    }
    fn keyword(&mut self, name: &str) -> bool {
        if matches!(self.peek(), Token::Name(s) if s == name) {
            self.take();
            true
        } else {
            false
        }
    }
    fn expect(&mut self, symbol: &str) -> Result<(), Error> {
        if self.symbol(symbol) {
            Ok(())
        } else {
            Err(syntax(format!(
                "expected '{symbol}', found {:?}",
                self.peek()
            )))
        }
    }
    fn terminator(&mut self) -> Result<(), Error> {
        if self.symbol(";") || self.peek() == &Token::End || self.peek() == &Token::Symbol("}") {
            Ok(())
        } else {
            Err(syntax("explicit semicolon required in this subset"))
        }
    }
    fn enter(&mut self) -> Result<(), Error> {
        if self.depth >= MAX_DEPTH {
            return Err(Error::new(
                ErrorKind::Limit,
                "syntax nesting limit exceeded",
            ));
        }
        self.depth += 1;
        Ok(())
    }
    fn statement(&mut self) -> Result<Stmt, Error> {
        self.enter()?;
        let result = self.statement_inner();
        self.depth -= 1;
        result
    }
    fn statement_inner(&mut self) -> Result<Stmt, Error> {
        if self.symbol(";") {
            return Ok(Stmt::Empty);
        }
        if self.symbol("{") {
            let mut body = Vec::new();
            while self.peek() != &Token::Symbol("}") {
                if self.peek() == &Token::End {
                    return Err(syntax("unterminated block"));
                }
                body.push(self.statement()?);
            }
            self.expect("}")?;
            return Ok(Stmt::Block(body));
        }
        let constant = if self.keyword("const") {
            Some(true)
        } else if self.keyword("let") {
            Some(false)
        } else {
            None
        };
        if let Some(constant) = constant {
            let Token::Name(name) = self.take() else {
                return Err(syntax("expected binding name"));
            };
            if reserved(&name) {
                return Err(syntax("reserved or unsupported binding name"));
            }
            let init = if self.symbol("=") {
                Some(self.expression(0)?)
            } else {
                None
            };
            if constant && init.is_none() {
                return Err(syntax("const requires an initializer"));
            }
            self.terminator()?;
            return Ok(Stmt::Declare {
                name,
                constant,
                init,
            });
        }
        if self.keyword("if") {
            self.expect("(")?;
            let condition = self.expression(0)?;
            self.expect(")")?;
            let yes = Box::new(self.statement()?);
            let no = if self.keyword("else") {
                Some(Box::new(self.statement()?))
            } else {
                None
            };
            reject_bare_declaration(&yes)?;
            if let Some(no) = &no {
                reject_bare_declaration(no)?;
            }
            return Ok(Stmt::If(condition, yes, no));
        }
        if self.keyword("while") {
            self.expect("(")?;
            let condition = self.expression(0)?;
            self.expect(")")?;
            let body = Box::new(self.statement()?);
            reject_bare_declaration(&body)?;
            return Ok(Stmt::While(condition, body));
        }
        let expr = self.expression(0)?;
        self.terminator()?;
        Ok(Stmt::Expr(expr))
    }
    fn expression(&mut self, min: u8) -> Result<Expr, Error> {
        self.enter()?;
        let result = self.expression_inner(min);
        self.depth -= 1;
        result
    }
    fn expression_inner(&mut self, min: u8) -> Result<Expr, Error> {
        let mut left = match self.take() {
            Token::Number(n) => Expr::Literal(Value::Number(n)),
            Token::String(s) => Expr::Literal(Value::String(s.into())),
            Token::Name(name) => match name.as_str() {
                "true" => Expr::Literal(Value::Bool(true)),
                "false" => Expr::Literal(Value::Bool(false)),
                "null" => Expr::Literal(Value::Null),
                "undefined" => Expr::Literal(Value::Undefined),
                "NaN" => Expr::Literal(Value::Number(f64::NAN)),
                "Infinity" => Expr::Literal(Value::Number(f64::INFINITY)),
                "console" => {
                    self.expect(".")?;
                    if !self.keyword("log") {
                        return Err(syntax("only console.log is implemented"));
                    }
                    self.expect("(")?;
                    let mut args = Vec::new();
                    if !self.symbol(")") {
                        loop {
                            args.push(self.expression(0)?);
                            if self.symbol(")") {
                                break;
                            }
                            self.expect(",")?;
                        }
                    }
                    Expr::Log(args)
                }
                _ if reserved(&name) => return Err(syntax(format!("'{name}' is not implemented"))),
                _ => Expr::Name(name),
            },
            Token::Symbol("(") => {
                let expr = self.expression(0)?;
                self.expect(")")?;
                expr
            }
            Token::Symbol(op @ ("!" | "+" | "-")) => Expr::Unary(op, Box::new(self.expression(8)?)),
            token => return Err(syntax(format!("expected expression, found {token:?}"))),
        };
        // Also bound left-associated AST depth. Pratt parser recursion alone
        // would not bound a long flat chain such as 1+1+1+... .
        let mut chain = 0;
        while let Token::Symbol(op) = self.peek() {
            let op = *op;
            let precedence = match op {
                "=" => 1,
                "||" => 2,
                "&&" => 3,
                "===" | "!==" => 4,
                "<" | "<=" | ">" | ">=" => 5,
                "+" | "-" => 6,
                "*" | "/" | "%" => 7,
                _ => break,
            };
            if precedence < min {
                break;
            }
            chain += 1;
            if chain + self.depth >= MAX_DEPTH {
                return Err(Error::new(
                    ErrorKind::Limit,
                    "expression chain limit exceeded",
                ));
            }
            self.take();
            let right = self.expression(if op == "=" {
                precedence
            } else {
                precedence + 1
            })?;
            left = if op == "=" {
                let Expr::Name(name) = left else {
                    return Err(syntax("invalid assignment target"));
                };
                Expr::Assign(name, Box::new(right))
            } else {
                Expr::Binary(op, Box::new(left), Box::new(right))
            };
            check_expr_depth(&left)?;
        }
        check_expr_depth(&left)?;
        Ok(left)
    }
}

fn reject_bare_declaration(statement: &Stmt) -> Result<(), Error> {
    if matches!(statement, Stmt::Declare { .. }) {
        Err(syntax("lexical declaration requires a block"))
    } else {
        Ok(())
    }
}

fn validate_scope(statements: &[Stmt]) -> Result<(), Error> {
    let mut names = std::collections::BTreeSet::new();
    for statement in statements {
        if let Stmt::Declare { name, .. } = statement
            && !names.insert(name)
        {
            return Err(syntax(format!("duplicate binding: {name}")));
        }
        validate_nested(statement)?;
    }
    Ok(())
}

fn validate_nested(statement: &Stmt) -> Result<(), Error> {
    match statement {
        Stmt::Block(body) => validate_scope(body),
        Stmt::If(_, yes, no) => {
            validate_nested(yes)?;
            if let Some(no) = no {
                validate_nested(no)?;
            }
            Ok(())
        }
        Stmt::While(_, body) => validate_nested(body),
        _ => Ok(()),
    }
}

fn check_expr_depth(expr: &Expr) -> Result<(), Error> {
    fn depth(expr: &Expr) -> usize {
        match expr {
            Expr::Literal(_) | Expr::Name(_) => 1,
            Expr::Unary(_, child) | Expr::Assign(_, child) => 1 + depth(child),
            Expr::Binary(_, a, b) => 1 + depth(a).max(depth(b)),
            Expr::Log(args) => 1 + args.iter().map(depth).max().unwrap_or(0),
        }
    }
    if depth(expr) > MAX_DEPTH {
        Err(Error::new(ErrorKind::Limit, "AST depth limit exceeded"))
    } else {
        Ok(())
    }
}

fn reserved(name: &str) -> bool {
    matches!(
        name,
        "let"
            | "const"
            | "var"
            | "if"
            | "else"
            | "while"
            | "for"
            | "do"
            | "break"
            | "continue"
            | "function"
            | "return"
            | "class"
            | "new"
            | "this"
            | "throw"
            | "try"
            | "catch"
            | "finally"
            | "switch"
            | "case"
            | "default"
            | "import"
            | "export"
            | "async"
            | "await"
            | "yield"
            | "typeof"
            | "void"
            | "delete"
            | "instanceof"
            | "in"
            | "with"
            | "debugger"
            | "true"
            | "false"
            | "null"
            | "undefined"
            | "NaN"
            | "Infinity"
            | "console"
            | "super"
            | "extends"
            | "enum"
            | "implements"
            | "interface"
            | "package"
            | "private"
            | "protected"
            | "public"
            | "static"
    )
}
