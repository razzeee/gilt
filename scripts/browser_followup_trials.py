#!/usr/bin/env python3
"""One prospective follow-up after the observed checked-binding ergonomics fix."""
import browser_value_trials as engine
import browser_value_harness as harness
import browser_followup_tasks as tasks

engine.tasks=tasks
harness.tasks=tasks
engine.FILES += ['scripts/browser_followup_trials.py','scripts/browser_followup_tasks.py',
                 'benchmarks/browser-agent-value-followup-v1.md']
_base_prompt=engine.prompt


def prompt(task,arm,body,feedback,history):
    result=_base_prompt(task,arm,body,feedback,history)
    if arm=='verified':
        result['language']='Verified TypeScript-shaped subset: flat scalar records; u8/u64/boolean; BigInt n literals; ===/!==; arithmetic, short-circuit booleans and ternaries. Body allows up to 16 immutable scalar const bindings (inferred or annotated boolean/u8/u64), followed by one return {field: expression, ...}; record shorthand is allowed. Bindings can use parameters and earlier bindings; no shadowing, reassignment, loops, record aliases/calls, casts, spreads, imports or proof escapes. Every initializer is proved safe even if unused. Full-program proof checks all protected ensures and rejects wrapping arithmetic.'
    result['public_tests']['coverage']='Boundary cross products: zero/one/two/MAX-1/MAX counters and timestamps, active/inactive/closed states, matching/older/newer revisions and page tickets, success/failure, zero/MAX budget costs, empty/nonempty pages, inclusive timeout equality and clock rollback, plus deterministic samples.'
    return result


engine.prompt=prompt
MODEL=engine.MODEL
schedule=engine.schedule
check_frozen=engine.check_frozen


if __name__=='__main__':engine.main()
