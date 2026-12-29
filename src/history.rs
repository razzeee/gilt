use gilt::{
    Diagnostic,
    engine::{self, Env, Value},
    syntax::{self, Function, Program, Type},
};
use serde_json::json;

const DEPTH: usize = 4;
const INITIAL: &str = "idle, epoch 0, no pending responses";
const DOMAINS: [&str; 3] = [
    "start the next ticket when idle",
    "cancel the active request without dropping its pending response",
    "respond once to any pending ticket",
];
const LIMITS: &str = "No examples, induction, symbolic proof, certificate replay or executable validation. Fairness and eventual completion are unchecked.";

#[derive(Default)]
struct Exploration {
    history: Vec<String>,
    depth_cutoffs: usize,
}

#[derive(Clone, Default)]
struct State {
    epoch: u64,
    active: bool,
    pending: Vec<u64>,
}

fn decision<'a>(program: &'a Program, name: &str) -> Result<&'a Function, Diagnostic> {
    let function = program.functions.iter().find(|f| f.name == name);
    if let Some(f) = function
        && f.params
            .iter()
            .map(|p| p.1)
            .eq([Type::U64, Type::Bool, Type::U64])
        && f.returns == Type::Bool
    {
        return Ok(f);
    }
    Err(Diagnostic::new(
        "history-policy",
        format!("expected fn {name}(epoch: u64, active: bool, ticket: u64) -> bool"),
        function.map_or(0, |f| f.name_start),
        function.map_or(0, |f| f.header_end),
    ))
}

struct Policy<'a> {
    program: &'a Program,
    publish: &'a Function,
    keep_active: &'a Function,
}

fn respond(policy: &Policy, state: &State, ticket: u64) -> Result<(), Diagnostic> {
    let current = state.active && ticket == state.epoch;
    for (f, expected) in [
        (policy.publish, current),
        (policy.keep_active, state.active && !current),
    ] {
        let name = &f.name;
        let inputs: Env = f
            .params
            .iter()
            .map(|p| p.0.clone())
            .zip([
                Value::Number(state.epoch.into()),
                Value::Bool(state.active),
                Value::Number(ticket.into()),
            ])
            .collect();
        let result = engine::admitted(f, &inputs, policy.program).and_then(|admitted| {
            if !admitted {
                return Err(Diagnostic::new(
                    "history-precondition",
                    format!("{name} excludes a reachable response"),
                    f.name_start,
                    f.header_end,
                ));
            }
            engine::execute(f, &mut inputs.clone(), policy.program)
        });
        let mut failure = match result {
            Ok(value) if value == Value::Bool(expected) => continue,
            Ok(_) => Diagnostic::new(
                "history-response",
                format!("{name} returned {}, expected {expected}", !expected),
                f.body.start,
                f.body.end,
            ),
            Err(d) => d,
        };
        failure.counterexample = Some(inputs);
        return Err(failure);
    }
    Ok(())
}

fn explore(policy: &Policy, state: State, run: &mut Exploration) -> Result<(), Diagnostic> {
    if run.history.len() == DEPTH {
        run.depth_cutoffs += 1;
        return Ok(());
    }
    let mut next = state.clone();
    if state.active {
        run.history.push(format!("cancel {}", state.epoch));
        next.active = false;
    } else {
        next.epoch += 1;
        run.history.push(format!("start {}", next.epoch));
        next.active = true;
        next.pending.push(next.epoch);
    }
    explore(policy, next, run)?;
    run.history.pop();
    for (index, &ticket) in state.pending.iter().enumerate() {
        run.history.push(format!("respond {ticket}"));
        respond(policy, &state, ticket)?;
        let mut next = state.clone();
        next.pending.remove(index);
        next.active &= ticket != state.epoch;
        explore(policy, next, run)?;
        run.history.pop();
    }
    Ok(())
}

fn check(source: &str, run: &mut Exploration) -> Result<(), Diagnostic> {
    let mut program = syntax::parse(source)?;
    engine::validate(&mut program)?;
    let policy = Policy {
        program: &program,
        publish: decision(&program, "publish")?,
        keep_active: decision(&program, "keep_active")?,
    };
    explore(&policy, State::default(), run)
}

pub fn run(args: &[String]) -> Result<bool, Box<dyn std::error::Error>> {
    let file = match args {
        [file] => file,
        [file, option] if matches!(option.as_str(), "--json" | "--jsonl") => file,
        _ => return Err("usage: gilt history FILE [--json | --jsonl]".into()),
    };
    let (source, error) = super::review_input(file)?;
    let mut run = Exploration::default();
    let diagnostic = error.or_else(|| check(&source, &mut run).err());
    let status = match &diagnostic {
        None => "passed",
        Some(d) if matches!(d.code.as_str(), "execution-limit" | "history-policy") => "incomplete",
        Some(_) => "failed",
    };
    if args.len() == 2 {
        println!(
            "{}",
            json!({
                "schema_version": 1, "event": "summary", "command": "history",
                "source": file, "method": "bounded exploration", "initial": INITIAL,
                "event_domains": DOMAINS, "depth": DEPTH, "depth_cutoffs": run.depth_cutoffs,
                "history": run.history, "diagnostic": diagnostic, "limits": LIMITS,
                "status": status, "exit": u8::from(diagnostic.is_some())
            })
        );
    } else {
        println!(
            "{file}: bounded exploration, depth {DEPTH}, {} depth cutoffs",
            run.depth_cutoffs
        );
        println!(
            "initial: {INITIAL}\nevents: {}\n{LIMITS}",
            DOMAINS.join("; ")
        );
        if let Some(d) = &diagnostic {
            if !run.history.is_empty() {
                println!("history: {}", run.history.join(", "));
            }
            super::show_diagnostic(file, &source, d, "error");
        }
        println!("history: {status}");
    }
    Ok(diagnostic.is_none())
}
