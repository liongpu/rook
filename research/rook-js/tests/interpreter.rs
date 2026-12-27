use rook_js_research::{ErrorKind, Limits, MAX_SOURCE_BYTES, Value, execute};
use std::time::Duration;

fn result(script: &str) -> Value {
    execute(script, Limits::default()).unwrap().value
}
fn fails(script: &str, kind: ErrorKind) {
    assert_eq!(
        execute(script, Limits::default()).unwrap_err().kind,
        kind,
        "{script}"
    );
}

#[test]
fn arithmetic_precedence_and_primitives() {
    assert_eq!(result("2 + 3 * 4;"), Value::Number(14.0));
    assert_eq!(result("(2 + 3) * 4;"), Value::Number(20.0));
    assert_eq!(result("1e2 + .5;"), Value::Number(100.5));
    assert_eq!(result("null + true;"), Value::Number(1.0));
    assert_eq!(result("1 === '1';"), Value::Bool(false));
    assert_eq!(result("NaN === NaN;"), Value::Bool(false));
    assert_eq!(result("NaN <= 1;"), Value::Bool(false));
    assert_eq!(result("undefined === null;"), Value::Bool(false));
}

#[test]
fn lexical_scopes_and_loop() {
    assert_eq!(
        result("let n = 0; let total = 0; while (n < 10) { total = total + n; n = n + 1; } total;"),
        Value::Number(45.0)
    );
    assert_eq!(
        result("let x = 1; { let x = 2; x = 3; } x;"),
        Value::Number(1.0)
    );
    assert_eq!(
        result("let x = 1; if (false) x = 3; else x = 4; x;"),
        Value::Number(4.0)
    );
    fails("{ let x = 1; } x;", ErrorKind::Reference);
}

#[test]
fn temporal_dead_zone_and_early_errors() {
    fails("x; let x = 1;", ErrorKind::Reference);
    fails("let x = 1; { let x = x; }", ErrorKind::Reference);
    fails("x = 1; let x;", ErrorKind::Reference);
    fails("const x = 1; x = 2;", ErrorKind::Type);
    fails("const x;", ErrorKind::Syntax);
    fails("let x; let x;", ErrorKind::Syntax);
    fails("if (false) { let x; let x; }", ErrorKind::Syntax);
    fails("if (true) let x = 1;", ErrorKind::Syntax);
    fails("while (false) const x = 1;", ErrorKind::Syntax);
}

#[test]
fn short_circuit_and_assignment_order() {
    assert_eq!(
        result("let x = 0; false && (x = 1); true || (x = 2); x;"),
        Value::Number(0.0)
    );
    assert_eq!(
        result("let x = 0; let y = 0; x = y = 3; x + y;"),
        Value::Number(6.0)
    );
    assert_eq!(result("'hello' || missing;"), Value::String("hello".into()));
}

#[test]
fn unicode_strings_and_console() {
    let run = execute(
        "/* comment */ const x = 'Xin chào 🌊'; console.log(x + ' Rook', 45); // end",
        Limits::default(),
    )
    .unwrap();
    assert_eq!(run.console, ["Xin chào 🌊 Rook 45"]);
    // JS string relational comparison uses UTF-16 code units, not UTF-8 order.
    assert_eq!(result("'😀' < '\u{e000}';"), Value::Bool(true));
    assert_eq!(result("'a\\nb';"), Value::String("a\nb".into()));
}

#[test]
fn infinite_loop_and_allocation_bombs_are_bounded() {
    let limits = Limits {
        steps: 100,
        ..Limits::default()
    };
    assert_eq!(
        execute("while (true) {}", limits).unwrap_err().kind,
        ErrorKind::Limit
    );
    let limits = Limits {
        allocated_string_bytes: 128,
        ..Limits::default()
    };
    assert_eq!(
        execute("let x = 'x'; while (true) { x = x + x; }", limits)
            .unwrap_err()
            .kind,
        ErrorKind::Limit
    );
    let limits = Limits {
        output_bytes: 5,
        ..Limits::default()
    };
    assert_eq!(
        execute("while (true) console.log('x');", limits)
            .unwrap_err()
            .kind,
        ErrorKind::Limit
    );
    let limits = Limits {
        output_bytes: 2,
        ..Limits::default()
    };
    assert_eq!(
        execute("while (true) console.log();", limits)
            .unwrap_err()
            .kind,
        ErrorKind::Limit
    );
    let limits = Limits {
        wall_time: Duration::ZERO,
        ..Limits::default()
    };
    assert_eq!(execute("", limits).unwrap_err().kind, ErrorKind::Limit);
}

#[test]
fn hostile_syntax_is_rejected_without_stack_overflow() {
    let cases = [
        format!("{}1{};", "(".repeat(1000), ")".repeat(1000)),
        format!("{}1;", "!".repeat(1000)),
        format!("{}1;", "1+".repeat(1000)),
        format!("{};{}", "{".repeat(1000), "}".repeat(1000)),
        format!("{}1;", "x=".repeat(1000)),
        " ".repeat(MAX_SOURCE_BYTES + 1),
        ";".repeat(20_000),
    ];
    for script in cases {
        assert_eq!(
            execute(&script, Limits::default()).unwrap_err().kind,
            ErrorKind::Limit
        );
    }
}

#[test]
fn unsupported_or_malformed_programs_fail_closed() {
    for script in [
        "1 == 1;",
        "let x = ;",
        "'unterminated",
        "/* nope",
        "1e+;",
        "function f() {}",
        "import x from 'x';",
        "eval('1');",
        "fetch('https://example.com');",
        "console.error('x');",
        "console.log('x'",
        "1++2;",
        "let class = 1;",
        "'\\u0041';",
        "let x = 1\nx;",
    ] {
        assert!(
            execute(script, Limits::default()).is_err(),
            "unexpectedly accepted: {script}"
        );
    }
}

#[test]
fn realms_do_not_share_bindings() {
    execute("let secret = 'isolated';", Limits::default()).unwrap();
    fails("secret;", ErrorKind::Reference);
}

#[test]
fn console_effects_preserve_javascript_argument_evaluation_order() {
    let run = execute("console.log('a', console.log('b'));", Limits::default()).unwrap();
    assert_eq!(run.console, ["b", "a undefined"]);
}

#[test]
fn malformed_input_smoke_corpus_never_panics() {
    let alphabet = [
        "a", "1", "+", "-", "*", "=", "(", ")", "{", "}", ";", "'", "\"", "\\", "\n", " ", "🌊",
        "ệ", "!", "/", "&", "|", ".", ",",
    ];
    let mut seed = 0x2026_1214_u64;
    for _ in 0..1000 {
        let mut source = String::new();
        for _ in 0..80 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            source.push_str(alphabet[seed as usize % alphabet.len()]);
        }
        let limits = Limits {
            steps: 1000,
            wall_time: Duration::from_millis(20),
            ..Limits::default()
        };
        let _ = execute(&source, limits);
    }
}
