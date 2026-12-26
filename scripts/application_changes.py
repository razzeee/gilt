"""Host-owned body edit boundaries and independently composable application chunks."""
import hashlib
import re

from calibration import checked_body


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def body_span(source, function, arm):
    if not re.fullmatch(r'[A-Za-z_][A-Za-z_0-9]*', function):
        raise ValueError('invalid function name')
    declarations = list(re.finditer(r'\bpub fn '+re.escape(function)+r'\(', source))
    if len(declarations) != 1:
        raise ValueError('expected one host-owned function')
    start = declarations[0].start()
    opening = source.index('\n{\n', start)+1 if arm == 'verus' else source.index('{', start)
    depth = 1
    cursor = opening+1
    while cursor < len(source) and depth:
        depth += (source[cursor] == '{') - (source[cursor] == '}')
        cursor += 1
    if depth:
        raise ValueError('unterminated host-owned function')
    return opening+1, cursor-1


def body_of(source, function, arm):
    start, end = body_span(source, function, arm)
    return source[start:end].strip()


def replace_body(source, function, body, arm):
    checked_body(body, arm)
    start, end = body_span(source, function, arm)
    return source[:start] + '\n    ' + body.strip() + '\n' + source[end:]


def apply_proposal(programs, proposal, allowed, arm):
    if not isinstance(proposal, dict) or set(proposal) != {'bodies'} or not isinstance(proposal['bodies'], dict):
        raise ValueError('expected JSON object with only bodies object')
    if not proposal['bodies'] or not set(proposal['bodies']).issubset(set(allowed)):
        raise ValueError('unapproved or empty edit surface')
    result = dict(programs)
    for target, body in proposal['bodies'].items():
        file, function = target.split('::')
        result[file] = replace_body(result[file], function, body, arm)
    return result


def chunk(programs, target, body):
    return {'base_sha256': {name: sha(code) for name, code in programs.items()},
            'target': target, 'body': body, 'body_sha256': sha(body)}


def merge(programs, chunks, allowed, arm):
    expected = {name: sha(code) for name, code in programs.items()}
    bodies = {}
    for item in chunks:
        if item['base_sha256'] != expected:
            raise ValueError('stale program snapshot')
        if item['target'] in bodies:
            raise ValueError('conflicting body chunks')
        if sha(item['body']) != item['body_sha256']:
            raise ValueError('tampered body chunk')
        bodies[item['target']] = item['body']
    return apply_proposal(programs, {'bodies': bodies}, allowed, arm)


def reverse_reservations(arm):
    invariant = '' if arm == 'rust' else '''
        invariant valid(m), m == model(*s), account < s.accounts.len(),
            i <= s.history.len(),
            sum as int + reserved(m.history, m.status, account as int, outgoing, i as int)
                == total_reserved(m, account as int, outgoing),
        decreases i,
    '''
    proof = '' if arm == 'rust' else '''
        proof { reserved_monotone(m.history, m.status, account as int, outgoing, 0, i as int - 1); }
    '''
    ghost = '' if arm == 'rust' else 'let ghost m = model(*s);'
    return f'''{ghost}
    let mut i = s.history.len();
    let mut sum: u128 = 0;
    while i > 0 {invariant} {{
        {proof}
        i = i - 1;
        if s.history[i].kind == 1 && s.status[i] == 0
            && (if outgoing {{ s.history[i].transfer.debit }} else {{ s.history[i].transfer.credit }}) == account {{
            sum = sum + s.history[i].transfer.amount;
        }}
    }}
    sum'''


def iterative_chains(arm):
    ghost = '' if arm == 'rust' else 'let ghost original = model(s);'
    invariant = '' if arm == 'rust' else '''
        invariant start <= i <= events.len(), valid(model(current)), original == model(s),
            total(model(current)) == total(original),
            results.len() == i - start,
            batch_state(original, events@, start as int) == batch_state(model(current), events@, i as int),
            batch_codes(original, events@, start as int) == results@ + batch_codes(model(current), events@, i as int),
        decreases events.len() - i,
    '''
    return f'''{ghost}
    let mut current = s;
    let mut results: Vec<u8> = Vec::new();
    let mut i = start;
    while i < events.len() {invariant} {{
        let end = next_boundary(events, i);
        if events[end - 1].linked {{
            let tail = failure_codes(end - i, end - i - 1, 13);
            return (current, append_codes(results, tail));
        }}
        let (next, codes) = run_chain(current, events, i, end);
        results = append_codes(results, codes);
        current = next;
        i = end;
    }}
    (current, results)'''


def structural_check(task, programs, arm):
    if task == 'reverse-reservations':
        body = body_of(programs['kernel'], 'reservation_total', arm)
        matches = re.findall(r'let\s+mut\s+(\w+)\s*(?::\s*usize\s*)?=\s*s\.history\.len\(\)', body)
        return any(re.search(r'while\s+'+re.escape(i)+r'\s*(?:>\s*0|!=\s*0)', body)
                   and re.search(r'\b'+re.escape(i)+r'\s*(?:-=\s*1|=\s*'+re.escape(i)+r'\s*-\s*1)', body)
                   and re.search(r's\.history\[\s*'+re.escape(i)+r'(?:\s*-\s*1)?\s*\]', body)
                   for i in matches)
    if task == 'iterative-chains':
        body = body_of(programs['chain'], 'process_from', arm)
        return bool(re.search(r'\bwhile\b', body)) and not re.search(r'\b(?:process|process_from)\s*\(', body)
    return True
