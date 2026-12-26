"""Frozen application task briefs; correct alternative bodies stay host-only."""
from pathlib import Path

from application_changes import body_of, replace_body, reverse_reservations, iterative_chains
from specialize_chains import specialize


TASKS = [
    {'id': 'reservation-accounting', 'kind': 'repair',
     'allowed': ['kernel::reservation_total', 'kernel::admission_code'],
     'request': 'Repair both active-reservation accounting and admission. Outgoing reservations belong to debit accounts and constrain spendable posted credits; incoming reservations belong to credit accounts and reserve counter capacity. Preserve exact API errors, immutable history, and all other behavior.'},
    {'id': 'resolution-rollback', 'kind': 'repair',
     'allowed': ['kernel::apply', 'chain::run_chain'],
     'request': 'Repair reservation resolution and failed-chain rollback together. A successful post/void must mark its creation terminal and release the whole active reservation; a later failure in the same chain must restore the pre-chain accounts, history and terminal status. Preserve the first failing code and independent later-chain behavior.'},
    {'id': 'reverse-reservations', 'kind': 'refactor',
     'allowed': ['kernel::reservation_total'],
     'request': 'Refactor the correct reservation_total function to scan history from its last entry to its first using a decreasing index. Preserve all returned values, overflow safety and contracts. Renaming variables or retaining a forward scan is not completion.'},
    {'id': 'iterative-chains', 'kind': 'refactor',
     'allowed': ['chain::process_from'],
     'request': 'Refactor the correct recursive process_from into an iterative while-loop over independent chain boundaries. Do not call process_from or dispatch back through process. Preserve all state, result codes, contracts, termination and conservation. Retain the same function signature and use the existing helper APIs.'},
]

PUBLIC = [([[1, 0, 100], [1, 0, 0], [1, 0, 0]], [
    [([1, 1, 0, 0, 1, 1, 80], False)],
    [([2, 0, 0, 0, 2, 1, 30], False)],
    [([3, 2, 1, 0, 0, 0, 40], True), ([4, 0, 0, 1, 2, 1, 41], False)],
    [([5, 3, 1, 0, 0, 0, 0], False)],
])]


def bases(arm):
    suffix = '_rust' if arm == 'rust' else ''
    return {'kernel': Path(f'examples/verus/pending{suffix}.rs').read_text(),
            'chain': specialize(arm)}


def seed(programs, task, arm):
    result = dict(programs)
    if task['id'] == 'reservation-accounting':
        body = body_of(result['kernel'], 'reservation_total', arm)
        assert body.count('if outgoing {') == 1
        result['kernel'] = replace_body(result['kernel'], 'reservation_total', body.replace('if outgoing {', 'if !outgoing {'), arm)
        body = body_of(result['kernel'], 'admission_code', arm)
        result['kernel'] = replace_body(result['kernel'], 'admission_code',
            body.replace('let incoming = reservation_total(s, t.credit, false);', 'let incoming = 0;'), arm)
    elif task['id'] == 'resolution-rollback':
        body = body_of(result['kernel'], 'apply', arm)
        statement = 'status[index] = request.kind;' if arm == 'rust' else 'status.set(index, request.kind);'
        assert body.count(statement) == 1
        result['kernel'] = replace_body(result['kernel'], 'apply', body.replace(statement, 'let _ = index;'), arm)
        body = body_of(result['chain'], 'run_chain', arm)
        result['chain'] = replace_body(result['chain'], 'run_chain', body.replace('return (s, failed);', 'return (next, failed);'), arm)
    return result


def reference(programs, task, arm):
    result = dict(programs)
    if task['id'] == 'reverse-reservations':
        result['kernel'] = replace_body(result['kernel'], 'reservation_total', reverse_reservations(arm), arm)
    elif task['id'] == 'iterative-chains':
        result['chain'] = replace_body(result['chain'], 'process_from', iterative_chains(arm), arm)
    return result
