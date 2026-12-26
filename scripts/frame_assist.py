"""Bounded snapshot-invariant proposals. Generated facts are NEVER assumptions.

Only recognizes simple `let ghost name = variable@;` or `model(variable)` declarations before the
first loop. Suggests their equality at loop invariant lists. The caller must
reverify the complete candidate and retain failures; this is not a Rust parser.
"""
import re

from calibration import checked_body


def propose(body):
    checked_body(body, 'verus')
    first_loop = re.search(r'\bwhile\b', body)
    if first_loop is None:
        return None
    snapshots = re.findall(r'\blet\s+ghost\s+(\w+)\s*=\s*(\w+@|model\(\w+\))\s*;', body[:first_loop.start()])
    if not snapshots:
        return None
    facts = [f'{name} == {value},' for name, value in snapshots]
    # A failed equality is allowed as a proposal, but never as an accepted proof.
    # Even mutation of `value` remains sound because the full verifier checks it.
    generated = re.sub(r'\binvariant\b', lambda m: m.group(0)+'\n            '+'\n            '.join(facts), body)
    if generated == body:
        return None
    checked_body(generated, 'verus')
    return generated
