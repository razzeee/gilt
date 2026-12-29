use crate::{Diagnostic, syntax};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Comments {
    pub module: Vec<String>,
    pub declarations: BTreeMap<usize, Vec<String>>,
    pub notes: Vec<Diagnostic>,
    pub misplaced: Vec<Diagnostic>,
}

fn scan(
    source: &str,
    comment: impl FnMut(std::ops::Range<usize>),
) -> Result<Vec<syntax::Token<'_>>, Diagnostic> {
    let first = source
        .lines()
        .map(str::trim_start)
        .find(|line| !line.is_empty() && !line.starts_with("//"))
        .and_then(|line| line.split(|c: char| c.is_whitespace() || c == '/').next());
    let pure = matches!(first, Some("fn" | "test" | "record" | "enum"));
    syntax::scan(source, false, !pure, comment)
}

pub fn collect(source: &str) -> Result<Comments, Diagnostic> {
    let mut ranges = Vec::new();
    let tokens = scan(source, |range| ranges.push(range))?;
    let mut result = Comments::default();
    let mut index = 0;
    let mut depth = 0usize;
    let mut pending = Vec::new();
    let mut end = 0;
    for range in ranges {
        while tokens[index].start < range.start {
            match tokens[index].text {
                "{" => depth += 1,
                "}" => depth = depth.saturating_sub(1),
                _ => {}
            }
            index += 1;
        }
        let text = source[range.clone()].trim_end_matches('\r');
        let standalone = source[..range.start]
            .rsplit('\n')
            .next()
            .unwrap()
            .trim()
            .is_empty();
        let api = text.starts_with("///") && !text.starts_with("////");
        let module = text.starts_with("//!");
        if !pending.is_empty() && (!api || !adjacent(&source[end..range.start])) {
            result.misplaced.append(&mut pending);
        }
        end = range.end;
        if module && standalone && index == 0 && !text[3..].trim().is_empty() {
            result.module.push(text.to_owned());
        } else if api || module {
            let diagnostic = Diagnostic::new(
                "misplaced-documentation",
                "put nonempty `///` lines directly above a function or `//!` lines at the start of the module",
                range.start,
                range.start + text.len(),
            );
            if api && standalone && depth == 0 && !text[3..].trim().is_empty() {
                pending.push(diagnostic);
                let next = &tokens[index];
                if next.text == "fn" && adjacent(&source[end..next.start]) {
                    result.declarations.insert(
                        next.start,
                        pending
                            .drain(..)
                            .map(|d| source[d.start..d.end].to_owned())
                            .collect(),
                    );
                }
            } else {
                result.misplaced.append(&mut pending);
                result.misplaced.push(diagnostic);
            }
        } else {
            result.notes.push(Diagnostic::new(
                "implementation-comment",
                "implementation notes are forbidden; express the requirement in a contract or test",
                range.start,
                range.start + text.len(),
            ));
        }
    }
    result.misplaced.append(&mut pending);
    Ok(result)
}

fn adjacent(gap: &str) -> bool {
    gap.strip_prefix('\n')
        .is_some_and(|s| s.bytes().all(|b| matches!(b, b' ' | b'\t')))
}

pub fn unreviewed(source: &str, original: &str) -> Result<Vec<Diagnostic>, Diagnostic> {
    fn blocks(text: &str) -> Result<BTreeMap<String, (Vec<String>, usize)>, Diagnostic> {
        let mut comments = collect(text)?;
        let mut blocks = BTreeMap::new();
        if !comments.module.is_empty() {
            blocks.insert(String::new(), (comments.module, 0));
        }
        if !comments.declarations.is_empty() {
            for f in syntax::parse(text)?.functions {
                if let Some(lines) = comments.declarations.remove(&f.span.start) {
                    blocks.insert(f.name, (lines, f.name_start));
                }
            }
        }
        Ok(blocks)
    }
    let prior = blocks(original)?;
    let mut errors = Vec::new();
    for (name, (lines, start)) in blocks(source)? {
        if !prior.get(&name).is_some_and(|(old, _)| old == &lines) {
            errors.push(Diagnostic::new(
                "unreviewed-documentation",
                "new or changed documentation needs independent review",
                start,
                start + name.len(),
            ))
        }
    }
    Ok(errors)
}

pub fn violations(
    source: &str,
    original: Option<&str>,
    deny_all: bool,
) -> Result<Vec<Diagnostic>, Diagnostic> {
    fn select(source: &str, all: bool) -> Result<Vec<Diagnostic>, Diagnostic> {
        if all {
            let mut issues = Vec::new();
            scan(source, |r| {
                issues.push(Diagnostic::new(
                    "comment-forbidden",
                    "this project forbids source comments",
                    r.start,
                    r.start + source[r].trim_end_matches('\r').len(),
                ))
            })?;
            return Ok(issues);
        }
        let mut comments = collect(source)?;
        comments.notes.append(&mut comments.misplaced);
        comments.notes.sort_by_key(|d| d.start);
        Ok(comments.notes)
    }
    let mut notes = select(source, deny_all)?;
    if let Some(old) = original {
        let mut counts = BTreeMap::new();
        for d in select(old, deny_all)? {
            *counts.entry(&old[d.start..d.end]).or_insert(0usize) += 1;
        }
        notes.retain(|d| match counts.get_mut(&source[d.start..d.end]) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => true,
        });
    }
    Ok(notes)
}
