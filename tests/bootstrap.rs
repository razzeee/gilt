use gilt::{engine, native, symbolic, syntax};

#[test]
fn operator_binding_respects_dialect_and_associativity() {
    let rules = include_str!("../bootstrap/precedence.gilt");
    let wrong = rules.replace("{ 5 }", "{ 6 }");
    assert_eq!(gilt::check(&wrong, false).status, "failed");
    assert_eq!(
        gilt::examples("test priority { 9 - 3 - 1 == 5 && 1 + 2 * 3 == 7 || false }").tests_passed,
        1
    );
    assert!(syntax::parse_web("export function f(x: u8): boolean { return x === 1n; }").is_ok());
    assert!(syntax::parse_web("export function f(x: u8): boolean { return x == 1n; }").is_err());
}

const SCANNER: &str = concat!(
    include_str!("../bootstrap/lexer.proof"),
    "\n",
    include_str!("../bootstrap/identifier.proof")
);

#[test]
#[ignore = "requires Z3 and GCC"]
fn identifier_pairs_detect_source_and_native_errors() {
    let solver = symbolic::solver_path();
    assert_eq!(
        symbolic::prove(SCANNER, None, &solver).report.status,
        "passed"
    );
    let wrong = SCANNER.replace("identifier_continue(second)", "identifier_start(second)");
    let bad = symbolic::prove(&wrong, None, &solver);
    assert!(
        bad.report
            .diagnostics
            .iter()
            .any(|d| d.code == "postcondition" && d.counterexample.is_some())
    );
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("scanner");
    native::validate(SCANNER, &out, None).unwrap();
    let output = std::fs::read_to_string(out.join("actual.txt")).unwrap();
    let mut results = output.lines().skip(1024);
    for second in 0..=u8::MAX {
        for first in 0..=u8::MAX {
            let expected = if !first.is_ascii_alphabetic() && first != b'_' {
                "0"
            } else if second.is_ascii_alphanumeric() || second == b'_' {
                "2"
            } else {
                "1"
            };
            assert_eq!(results.next(), Some(expected), "{first} {second}");
        }
    }
    assert_eq!(results.next(), None);
    let c = std::fs::read_to_string(out.join("program.c"))
        .unwrap()
        .replace("f3(a1)", "f2(a1)");
    let mutated = dir.path().join("mutated");
    assert!(
        native::validate(SCANNER, &mutated, Some(&c))
            .unwrap_err()
            .contains("native output mismatch")
    );
    let actual = std::fs::read_to_string(mutated.join("actual.txt")).unwrap();
    assert_eq!(
        actual
            .lines()
            .zip(output.lines())
            .filter(|(a, b)| a != b)
            .count(),
        530
    );
}

#[test]
#[ignore = "requires Z3"]
fn four_steps_are_necessary_and_sufficient() {
    let window = |steps: usize| {
        let body = ["a", "b", "c", "d"]
            .iter()
            .enumerate()
            .take(steps)
            .rev()
            .fold(
                if steps == 0 {
                    "len".into()
                } else {
                    steps.to_string()
                },
                |rest, (i, b)| {
                    format!("if {i} < len && whitespace({b}) {{ {rest} }} else {{ {i} }}")
                },
            );
        format!("{}\nfn skip(a:u8,b:u8,c:u8,d:u8,len:u8) -> u8 requires len <= 4;
            ensures result <= len;
            ensures result <= 0 || whitespace(a);
            ensures result <= 1 || whitespace(b);
            ensures result <= 2 || whitespace(c);
            ensures result <= 3 || whitespace(d);
            ensures !(result < len && whitespace(if result == 0 {{ a }} else {{ if result == 1 {{ b }} else {{ if result == 2 {{ c }} else {{ d }} }} }}));
            {{ {body} }}", include_str!("../bootstrap/lexer.proof"))
    };
    for steps in [0, 3, 4] {
        let source = window(steps);
        let run = symbolic::prove(&source, None, &symbolic::solver_path());
        assert_eq!(
            run.report.status,
            if steps == 4 { "passed" } else { "failed" }
        );
        let mut p = syntax::parse(&source).unwrap();
        engine::validate(&mut p).unwrap();
        let f = p.functions.last().unwrap();
        for len in 0..=4 {
            for pattern in 0..16 {
                let bytes = [0, 1, 2, 3].map(|i| if pattern & (1 << i) == 0 { b' ' } else { b'x' });
                let expected = bytes[..len]
                    .iter()
                    .take_while(|b| b.is_ascii_whitespace())
                    .count();
                let mut env = f
                    .params
                    .iter()
                    .zip(bytes.into_iter().chain([len as u8]))
                    .map(|((n, _), v)| (n.clone(), engine::Value::Number(v.into())))
                    .collect();
                let result = engine::execute(f, &mut env, &p);
                if (steps == 0 && expected != len) || (steps > 0 && expected > steps) {
                    assert_eq!(result.unwrap_err().code, "postcondition");
                } else {
                    assert_eq!(result.unwrap(), engine::Value::Number(expected.into()));
                }
            }
        }
    }
}

#[test]
#[ignore = "requires Z3 and GCC"]
fn shared_cursor_stops_at_the_first_non_whitespace_byte() {
    let source = include_str!("../bootstrap/skip.gilt");
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("scanner");
    let build = std::process::Command::new(env!("CARGO_BIN_EXE_gilt"))
        .args(["runtime", "bootstrap/skip.gilt", "--verify", "--out"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(build.status.success(), "{build:?}");
    for (from, to) in [
        ("i = start;", "i = limit;"),
        ("i < limit &&", "i <= limit &&"),
        ("i = i + 1;", "i = i;"),
        ("b[i] != 11", "b[i] != 10"),
    ] {
        let error = gilt::runtime::verify(&source.replace(from, to)).unwrap_err();
        assert!(error.message.contains("cannot prove"), "{from}: {error:?}");
    }
    for (len, start, stop) in [
        (0, 0, 0),
        (4, 0, 4),
        (5, 1, 3),
        (256, 0, 256),
        (256, 4, 255),
        (256, 256, 256),
    ] {
        for byte in [0u8, 9, 10, 11, 12, 13, 32, 255] {
            let expected = (start..len)
                .find(|&i| i == stop || !byte.is_ascii_whitespace())
                .unwrap_or(len);
            let result = std::process::Command::new(out.join("program"))
                .args([len, start, stop, usize::from(byte), 255].map(|n| n.to_string()))
                .output()
                .unwrap();
            assert!(result.status.success());
            assert_eq!(result.stdout, format!("{expected}\n").as_bytes());
        }
    }
}

#[test]
fn operator_pairs_match_the_grammar() {
    let operator: fn((u8, u8)) -> bool = include!("../bootstrap/operator_pairs.in");
    for a in 0..=u8::MAX {
        for b in 0..=u8::MAX {
            let pair = [a, b];
            assert_eq!(
                operator((a, b)),
                matches!(
                    &pair,
                    b"->" | b"=>" | b"==" | b"!=" | b"<=" | b">=" | b"&&" | b"||"
                ),
                "{pair:?}"
            );
        }
    }
}

#[test]
#[ignore = "requires Z3"]
fn operator_range_mutation_has_a_counterexample() {
    let source = include_str!("../bootstrap/operator.gilt");
    let solver = symbolic::solver_path();
    assert_eq!(
        symbolic::prove(source, None, &solver).report.status,
        "passed"
    );
    let bad = symbolic::prove(&source.replace("first >= 60", "first >= 59"), None, &solver);
    assert!(
        bad.report
            .diagnostics
            .iter()
            .any(|d| d.code == "postcondition" && d.counterexample.is_some())
    );
}

#[test]
fn compiled_byte_classes_match_rust() {
    let classes: [u8; 256] = include!("../bootstrap/byte_classes.in");
    for b in 0..=u8::MAX {
        let expected = u8::from(b.is_ascii_whitespace())
            | (u8::from(b.is_ascii_digit()) << 1)
            | (u8::from(b.is_ascii_alphabetic() || b == b'_') << 2)
            | (u8::from(b.is_ascii_alphanumeric() || b == b'_') << 3)
            | (u8::from(b"(){}:,;+-*/%<>!.".contains(&b)) << 4)
            | (u8::from(b == b'?') << 5)
            | (u8::from(b"[]=".contains(&b)) << 6);
        assert_eq!(classes[b as usize], expected, "byte {b}");
    }
}

#[test]
fn punctuation_rejects_dialect_leaks() {
    let source = include_str!("../bootstrap/punctuation.gilt");
    assert_eq!(gilt::check(source, false).status, "passed");
    let wrong = source.replace("byte == 63 { 2 }", "byte == 63 { 1 }");
    assert_eq!(gilt::check(&wrong, false).status, "failed");
    for symbol in ["?", "[", "]", "="] {
        assert_eq!(
            syntax::parse(symbol).unwrap_err().message,
            "unexpected character"
        );
    }
}

#[test]
#[ignore = "requires GCC"]
fn native_lexer_rules_match_rust_for_every_byte() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("lexer");
    let report = native::validate(include_str!("../bootstrap/lexer.proof"), &out, None).unwrap();
    assert_eq!(report.admitted_cases, 4 * 256);
    let output = std::fs::read_to_string(out.join("actual.txt")).unwrap();
    let mut values = output.lines();
    for rule in [
        u8::is_ascii_whitespace as fn(&u8) -> bool,
        u8::is_ascii_digit,
        |b| b.is_ascii_alphabetic() || *b == b'_',
        |b| b.is_ascii_alphanumeric() || *b == b'_',
    ] {
        for byte in 0..=u8::MAX {
            assert_eq!(
                values.next(),
                Some(if rule(&byte) { "1" } else { "0" }),
                "byte {byte}"
            );
        }
    }
    assert_eq!(values.next(), None);
}
