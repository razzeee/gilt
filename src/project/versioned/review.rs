use crate::project::{Options, Output, Path, Result, Value, git_text, induction};
use gilt::{symbolic::Verifier, syntax::Program};

pub(in crate::project) fn check(
    (root, tree): (&Path, &str),
    (name, source): (&str, &str),
    program: &Program,
    snapshot: &Value,
    options: &Options,
    verifier: &mut Verifier,
    out: &mut Output,
) -> Result<()> {
    let old = git_text(root, &["cat-file", "blob", &format!("{tree}:./{name}")])?;
    let check = super::compatibility::check(
        name,
        (tree, &old),
        options.has("--allow-compatible"),
        source,
        program,
        &snapshot.to_string(),
        out,
    );
    if let Err(d) = check {
        out.diagnostic(name, source, &d, false);
        out.status("baseline", name, "failed");
        out.status("symbolic-induction", name, "blocked");
        out.status("proof", name, "blocked");
    } else {
        out.status("baseline", name, "passed");
        super::prove(name, source, program, verifier, out);
        if program.functions.iter().any(|f| f.name == "invariant") {
            induction::check(name, source, out);
        } else {
            out.status("symbolic-induction", name, "skipped");
        }
    }
    Ok(())
}
