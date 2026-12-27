use std::{collections::BTreeMap, iter::Peekable, str::SplitWhitespace};

type Tokens<'a> = Peekable<SplitWhitespace<'a>>;

fn expression(tokens: &mut Tokens, values: &BTreeMap<&str, bool>) -> Option<bool> {
    match tokens.next()? {
        "true" => Some(true),
        "false" => Some(false),
        "(" => {
            let op = tokens.next()?;
            let mut args = Vec::new();
            while *tokens.peek()? != ")" {
                args.push(expression(tokens, values)?);
            }
            tokens.next();
            match (op, args.as_slice()) {
                ("and", _) => Some(args.iter().all(|v| *v)),
                ("or", _) => Some(args.iter().any(|v| *v)),
                ("not", [a]) => Some(!a),
                ("=", [a, b]) => Some(a == b),
                ("=>", [a, b]) => Some(!a || *b),
                ("ite", [c, a, b]) => Some(if *c { *a } else { *b }),
                _ => None,
            }
        }
        name => values.get(name).copied(),
    }
}

fn violation(query: &str, assignment: &str) -> Option<bool> {
    let mut values = BTreeMap::new();
    let mut input = assignment.bytes();
    let mut assertions = Vec::new();
    let mut lines = query.lines();
    for line in lines.by_ref() {
        match line {
            "" | "( set-logic ALL )" | "( set-option :timeout 5000 )" => continue,
            s if s.starts_with(';') => continue,
            "( check-sat )" => {
                return (input.next().is_none() && assertions.len() == 2 && lines.next().is_none())
                    .then(|| assertions.into_iter().all(|v| v));
            }
            _ => {}
        }
        let mut tokens = line.split_whitespace().peekable();
        if tokens.next()? != "(" {
            return None;
        }
        let name = match tokens.next()? {
            "declare-const" => {
                let name = tokens.next()?;
                if !tokens.eq(["Bool", ")"]) || values.insert(name, input.next()? == b'1').is_some()
                {
                    return None;
                }
                continue;
            }
            "define-fun" => {
                let name = tokens.next()?;
                if tokens.next()? != "(" || tokens.next()? != ")" || tokens.next()? != "Bool" {
                    return None;
                }
                Some(name)
            }
            "assert" => None,
            _ => return None,
        };
        let value = expression(&mut tokens, &values)?;
        if !tokens.eq([")"]) {
            return None;
        }
        if let Some(name) = name {
            if values.insert(name, value).is_some() {
                return None;
            }
        } else {
            assertions.push(value);
        }
    }
    None
}

pub(super) fn check(query: &str, width: usize, steps: &[String]) -> Result<(), String> {
    let query = query.replace('(', "( ").replace(')', " )");
    let mut stack: Vec<&str> = Vec::new();
    let mut remaining = 1usize << width;
    for (i, step) in steps.iter().enumerate() {
        if step.len() > width || !step.bytes().all(|b| matches!(b, b'0' | b'1')) {
            return Err(format!("invalid assignment at step {i}"));
        }
        if step.len() == width {
            remaining = remaining.checked_sub(1).ok_or("unused proof steps")?;
            if violation(&query, step) != Some(false) {
                return Err(format!(
                    "step {i} does not refute the violation query at {step}"
                ));
            }
        } else if stack.pop().and_then(|s| s.strip_suffix('1')) != Some(step)
            || stack.pop().and_then(|s| s.strip_suffix('0')) != Some(step)
        {
            return Err(format!("missing or incorrect split premises at step {i}"));
        }
        stack.push(step);
    }
    if stack.pop() != Some("") {
        return Err("missing final contradiction".into());
    }
    if !stack.is_empty() {
        return Err("unused proof steps".into());
    }
    Ok(())
}
