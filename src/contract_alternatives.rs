use gilt::{
    Diagnostic, baseline, engine, symbolic,
    syntax::{self, Type},
};
use serde::Serialize;
use serde_json::json;
use std::{collections::BTreeMap, fs};

const BODIES: [(&str, &str); 3] = [
    ("zero", "0"),
    ("unchanged", "balance"),
    (
        "amount-7",
        "if amount == 7 { balance } else { if amount <= balance { balance - amount } else { balance } }",
    ),
];
const LIMIT: &str = "Rejecting all three alternatives cannot establish completeness. Other faulty bodies may still pass.";

#[derive(Serialize)]
struct Attempt {
    name: &'static str,
    body: &'static str,
    contract: &'static str,
    examples: &'static str,
    rejected_by: Vec<String>,
    example_errors: BTreeMap<String, Diagnostic>,
    diagnostics: Vec<Diagnostic>,
}

fn review(source: &str, examples: &str) -> Result<Vec<Attempt>, Diagnostic> {
    let reviewed = syntax::parse(source)?;
    let [function] = reviewed.functions.as_slice() else {
        return Err(Diagnostic::new(
            "unsupported",
            "expected one withdrawal function",
            0,
            0,
        ));
    };
    if function.params != [("balance".into(), Type::U64), ("amount".into(), Type::U64)]
        || function.returns != Type::U64
        || function.decreases.is_some()
    {
        return Err(Diagnostic::new(
            "unsupported",
            "expected (balance: u64, amount: u64) -> u64 without decreases",
            function.name_start,
            function.header_end,
        ));
    }
    let cases = syntax::parse(examples)?;
    if cases.tests.is_empty() || !cases.functions.is_empty() {
        return Err(Diagnostic::new(
            "examples",
            "supply one or more test declarations only",
            0,
            examples.len(),
        ));
    }
    let protected = serde_json::to_string(&baseline::snapshot(&reviewed)).unwrap();
    let mut verifier = symbolic::Verifier::new(&symbolic::solver_path());
    let mut attempts = Vec::new();
    for (name, body) in BODIES {
        let candidate = format!(
            "{} {{ {body} }}",
            &source[function.span.start..function.header_end]
        );
        let mut program = syntax::parse(&candidate)?;
        program.tests.clone_from(&cases.tests);
        engine::validate(&mut program)?;
        let proof = verifier
            .prove_functions(&candidate, Some(&protected))
            .report;
        let contract = if proof.status == "passed" {
            "passed"
        } else if proof.functions.iter().any(|f| f.counterexample_replayed) {
            "rejected"
        } else {
            "incomplete"
        };
        program.functions[0].ensures.clear();
        let mut rejected_by = Vec::new();
        let mut example_errors = BTreeMap::new();
        for test in &program.tests {
            match engine::eval(&test.body, &engine::Env::new(), &program, false) {
                Ok(engine::Value::Bool(true)) => (),
                Ok(_) => rejected_by.push(test.name.clone()),
                Err(error) => {
                    example_errors.insert(test.name.clone(), error);
                }
            }
        }
        attempts.push(Attempt {
            name,
            body,
            contract,
            examples: if !example_errors.is_empty() {
                "incomplete"
            } else if rejected_by.is_empty() {
                "passed"
            } else {
                "rejected"
            },
            rejected_by,
            example_errors,
            diagnostics: proof.diagnostics,
        });
    }
    Ok(attempts)
}

pub fn run(args: &[String]) -> Result<bool, Box<dyn std::error::Error>> {
    let json = args.last().is_some_and(|s| s == "--json");
    if args.len() != 3 + usize::from(json) || args[1] != "--examples" {
        return Err("expected contract-alternatives FILE --examples FILE [--json]".into());
    }
    let source = fs::read_to_string(&args[0])?;
    let examples = fs::read_to_string(&args[2])?;
    let attempts = match review(&source, &examples) {
        Ok(a) => a,
        Err(e) => {
            if json {
                println!("{}", json!({"status":"invalid","diagnostics":[e]}));
            } else {
                eprintln!("{}: {}", e.code, e.message);
            }
            return Ok(false);
        }
    };
    let survivors: Vec<_> = attempts
        .iter()
        .filter(|a| a.contract == "passed" && a.examples == "passed")
        .map(|a| a.name)
        .collect();
    let complete = attempts
        .iter()
        .all(|a| a.contract != "incomplete" && a.examples != "incomplete");
    let status = if complete { "completed" } else { "incomplete" };
    if json {
        println!(
            "{}",
            json!({"status":status,"budget": BODIES.len(), "attempts":attempts, "survivors":survivors, "limit":LIMIT})
        );
    } else {
        println!("Withdrawal alternatives: {status}, budget {}", BODIES.len());
        for a in attempts {
            println!(
                "{}: {} | contract: {}, examples: {}",
                a.name, a.body, a.contract, a.examples
            );
            if !a.rejected_by.is_empty() {
                println!("  Rejected by: {}", a.rejected_by.join(", "));
            }
            for (test, d) in a.example_errors {
                println!("  {test}: {}: {}", d.code, d.message);
            }
            for d in a.diagnostics {
                println!("  {}: {}", d.code, d.message);
                if let Some(inputs) = d.counterexample {
                    println!("  {}", json!(inputs));
                }
            }
        }
        println!("Survivors: {}\n{LIMIT}", json!(survivors));
    }
    Ok(complete)
}
