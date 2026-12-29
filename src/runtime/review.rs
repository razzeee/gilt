use super::{Block, Expr, Step};
use std::collections::{BTreeMap, BTreeSet};

type Names = BTreeSet<String>;

#[derive(Default)]
struct Selection {
    roots: BTreeMap<String, Names>,
    protected: BTreeSet<usize>,
}

pub(super) fn protect_selection(program: &Block, editable: &mut BTreeSet<usize>) {
    let mut selection = Selection::default();
    selection.before(program, &mut Names::new(), false);
    editable.retain(|at| !selection.protected.contains(at));
}

impl Selection {
    fn roots_of(&self, name: &str) -> Names {
        self.roots
            .get(name)
            .cloned()
            .unwrap_or_else(|| Names::from([name.into()]))
    }

    fn inputs(&self, expr: &Expr, needed: &mut Names) {
        match expr {
            Expr::Var(name) => {
                needed.insert(name.clone());
            }
            Expr::Index(name, index, _) | Expr::BufferIndex(name, index) => {
                needed.extend(self.roots_of(name));
                self.inputs(index, needed);
            }
            Expr::Binary(_, left, right, _) => {
                self.inputs(left, needed);
                self.inputs(right, needed);
            }
            Expr::Offset(index, ..) | Expr::Arg(index, _) | Expr::Call(_, index, _) => {
                self.inputs(index, needed);
            }
            _ => {}
        }
    }

    fn before(&mut self, block: &Block, needed: &mut Names, continuation: bool) -> bool {
        let mut relevant = false;
        for (at, step) in block.steps.iter().rev() {
            match step {
                Step::Return => {
                    needed.clear();
                    relevant = continuation;
                }
                Step::Assign(dst, rhs, _) => {
                    let affects = match dst {
                        Expr::Var(name) => needed.remove(name),
                        Expr::Index(name, index, _) | Expr::BufferIndex(name, index)
                            if !self.roots_of(name).is_disjoint(needed) =>
                        {
                            self.inputs(index, needed);
                            true
                        }
                        _ => false,
                    };
                    if affects {
                        self.protected.insert(*at);
                        self.inputs(rhs, needed);
                        relevant = true;
                    }
                }
                Step::Init(name, expr) if needed.remove(name) => self.inputs(expr, needed),
                Step::Array(name, ..) => {
                    needed.remove(name);
                }
                Step::Slice(slice, body) => {
                    let mut roots = self.roots_of(&slice.owner);
                    if let Some((_, other)) = &slice.choice {
                        roots.extend(self.roots_of(&other.owner));
                    }
                    self.roots.insert(slice.name.clone(), roots);
                    self.before(body, needed, relevant || continuation);
                    self.roots.remove(&slice.name);
                    self.inputs(&slice.start, needed);
                    self.inputs(&slice.count, needed);
                    if let Some((guard, other)) = &slice.choice {
                        self.inputs(guard, needed);
                        self.inputs(&other.start, needed);
                        self.inputs(&other.count, needed);
                    }
                    relevant = true;
                }
                Step::If(condition, yes, no) => {
                    let mut other = needed.clone();
                    let later = relevant || continuation;
                    let mut controls = self.before(yes, needed, later);
                    if let Some(no) = no {
                        controls |= self.before(no, &mut other, later);
                    }
                    needed.extend(other);
                    if controls {
                        self.inputs(condition, needed);
                        relevant = true;
                    }
                }
                Step::Loop(condition, _, _, body) => loop {
                    let mut previous = needed.clone();
                    let later = relevant || continuation;
                    if self.before(body, &mut previous, later) {
                        self.inputs(condition, &mut previous);
                        relevant = true;
                    }
                    if previous.is_subset(needed) && later == (relevant || continuation) {
                        break;
                    }
                    needed.extend(previous);
                },
                _ => {}
            }
        }
        relevant
    }
}
