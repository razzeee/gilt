use gilt::{
    Diagnostic, baseline, engine, symbolic,
    syntax::{self, Type},
};
use serde::Serialize;
use serde_json::json;
use std::collections::BTreeMap;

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
struct Located {
    source: &'static str,
    #[serde(flatten)]
    diagnostic: Diagnostic,
}

impl Located {
    fn candidate(diagnostic: Diagnostic) -> Self {
        Self {
            source: "candidate",
            diagnostic,
        }
    }
    fn example(diagnostic: Diagnostic) -> Self {
        Self {
            source: "examples",
            diagnostic,
        }
    }
    fn show(&self, args: &[String], candidate: &str, examples: &str) {
        let (file, text) = if self.source == "examples" {
            (&args[2], examples)
        } else {
            (&args[0], candidate)
        };
        crate::show_diagnostic(file, text, &self.diagnostic, "error");
    }
}

impl From<Diagnostic> for Located {
    fn from(diagnostic: Diagnostic) -> Self {
        Self {
            source: "review",
            diagnostic,
        }
    }
}

#[derive(Serialize)]
struct Attempt {
    name: &'static str,
    body: &'static str,
    contract: &'static str,
    examples: &'static str,
    rejected_by: Vec<String>,
    example_errors: BTreeMap<String, Located>,
    candidate: String,
    diagnostics: Vec<Located>,
}

fn review(source: &str, examples: &str) -> Result<Vec<Attempt>, Located> {
    let reviewed = syntax::parse(source)?;
    let [function] = reviewed.functions.as_slice() else {
        return Err(
            Diagnostic::new("unsupported", "expected one withdrawal function", 0, 0).into(),
        );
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
        )
        .into());
    }
    let protected = serde_json::to_string(&baseline::snapshot(&reviewed)).unwrap();
    let mut verifier = symbolic::Verifier::new(&symbolic::solver_path());
    let mut attempts = Vec::new();
    for (name, body) in BODIES {
        let candidate = format!("{} {{ {body} }}", &source[..function.header_end]);
        let mut program = syntax::parse(&candidate)?;
        program.tests.clear();
        engine::validate(&mut program)?;
        let mut program = syntax::parse_examples(examples, &program).map_err(Located::example)?;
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
            let (result, site) = engine::eval_example(&test.body, &program);
            match result {
                Ok(engine::Value::Bool(true)) => (),
                Ok(_) => rejected_by.push(test.name.clone()),
                Err(error) => {
                    example_errors.insert(
                        test.name.clone(),
                        if site.is_some() {
                            Located::candidate(error)
                        } else {
                            Located::example(error)
                        },
                    );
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
            candidate,
            diagnostics: proof
                .diagnostics
                .into_iter()
                .map(Located::candidate)
                .collect(),
        });
    }
    Ok(attempts)
}

pub fn run(args: &[String]) -> Result<bool, Box<dyn std::error::Error>> {
    let json = args.last().is_some_and(|s| s == "--json");
    if args.len() != 3 + usize::from(json) || args[1] != "--examples" {
        return Err("expected contract-alternatives FILE --examples FILE [--json]".into());
    }
    let (source, source_error) = crate::review_input(&args[0])?;
    let (examples, example_error) = crate::review_input(&args[2])?;
    let result = match (source_error, example_error) {
        (Some(d), _) => Err(Located::from(d)),
        (_, Some(d)) => Err(Located::example(d)),
        _ => review(&source, &examples),
    };
    let attempts = match result {
        Ok(a) => a,
        Err(e) => {
            if json {
                println!("{}", json!({"status":"invalid","diagnostics":[e]}));
            } else {
                e.show(args, &source, &examples);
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
                println!("  {test} ({})", d.source);
                d.show(args, &a.candidate, &examples);
            }
            for d in a.diagnostics {
                println!("  {} ({})", a.name, d.source);
                d.show(args, &a.candidate, &examples);
            }
        }
        println!("Survivors: {}\n{LIMIT}", json!(survivors));
    }
    Ok(complete)
}
