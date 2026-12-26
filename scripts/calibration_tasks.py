"""Host-owned calibration definitions/references. Never send references to models."""
MAX = (1 << 64) - 1

TASKS = [
    dict(id="midpoint", kind="repair", params=[("lo", "u64"), ("hi", "u64")], returns="u64",
         requirement="Return floor((lo + hi) / 2) for 0 <= lo <= hi <= u64::MAX without intermediate overflow.",
         requires="lo <= hi", ensures="result == (lo + hi) / 2",
         verus_requires="lo <= hi", verus_ensures="r as int == (lo as int + hi as int) / 2",
         seed="(lo + hi) / 2", reference="lo + (hi - lo) / 2", examples=[(0, 10), (10, 20)]),
    dict(id="rounded-fee", kind="feature", params=[("amount", "u64"), ("cap", "u64")], returns="u64",
         requirement="Charge ceil(amount / 1000), capped at cap. Zero amount or zero cap costs zero. Handle the full u64 range.",
         requires="true", ensures="result == if ((amount + 999) / 1000) <= cap { (amount + 999) / 1000 } else { cap }",
         verus_requires="true", verus_ensures="r as int == if (amount as int + 999) / 1000 <= cap as int { (amount as int + 999) / 1000 } else { cap as int }",
         seed="amount / 1000",
         reference="if amount / 1000 + (if amount % 1000 == 0 { 0 } else { 1 }) <= cap { amount / 1000 + (if amount % 1000 == 0 { 0 } else { 1 }) } else { cap }",
         examples=[(0, 100), (1000, 100), (1001, 100), (9000, 3)]),
    dict(id="revocation", kind="repair", params=[("balance", "u64"), ("amount", "u64"), ("owner", "bool"), ("delegate", "bool"), ("revoked", "bool"), ("frozen", "bool")], returns="u64",
         requirement="Debit amount only when owner OR delegate grants access, neither revoked nor frozen is true, and funds suffice. Revocation overrides both owner and delegate. Otherwise preserve balance.",
         requires="true", ensures="result == if (owner || delegate) && !revoked && !frozen && amount <= balance { balance - amount } else { balance }",
         verus_requires="true", verus_ensures="r == if (owner || delegate) && !revoked && !frozen && amount <= balance { (balance - amount) as u64 } else { balance }",
         seed="if (owner || (delegate && !revoked)) && !frozen && amount <= balance { balance - amount } else { balance }",
         reference="if (owner || delegate) && !revoked && !frozen && amount <= balance { balance - amount } else { balance }",
         examples=[(100, 30, True, False, False, False), (100, 30, False, False, False, False), (100, 101, True, False, False, False)]),
    dict(id="fee-composition", kind="refactor", params=[("gross", "u64"), ("fee", "u64"), ("cap", "u64")], returns="u64",
         requirement="A merged peer now debits gross INCLUDING fee. Recipient gets min(cap, gross-fee); the treasury gets the remainder of gross. Preserve this joint accounting rule. Refactor the correct branch-based implementation into a simpler expression without overflow or underflow.",
         requires="fee <= gross", ensures="result <= cap && result + fee <= gross && (result == cap || result + fee == gross)",
         verus_requires="fee <= gross", verus_ensures="r <= cap, r as int + fee as int <= gross as int, r == cap || r as int + fee as int == gross as int",
         seed="if gross - fee < cap { gross - fee } else { cap }", reference="if cap <= gross - fee { cap } else { gross - fee }",
         examples=[(100, 5, 100), (100, 5, 50), (0, 0, 0)]),
    dict(id="retry-receipt", kind="refactor", params=[("balance", "u64"), ("last", "u64"), ("seq", "u64"), ("amount", "u64"), ("authorized", "bool")], returns="(u64, u64)",
         requirement="Return the pair (new balance, new last sequence). Apply a debit only if authorized, seq > last, and amount <= balance; update last to seq only on application. Reject duplicate/old sequence numbers without changing either field. Simplify the nested implementation while preserving idempotent retry behavior. This is in-memory state, not durable storage.",
         verus_requires="true", verus_ensures="r.0 == if authorized && seq > last && amount <= balance { (balance - amount) as u64 } else { balance }, r.1 == if authorized && seq > last && amount <= balance { seq } else { last }",
         seed="if authorized { if seq > last { if amount <= balance { (balance - amount, seq) } else { (balance, last) } } else { (balance, last) } } else { (balance, last) }",
         reference="if authorized && seq > last && amount <= balance { (balance - amount, seq) } else { (balance, last) }",
         unsupported="proof-lang has no tuple/record return type; state is not split into unrelated scalar substitutes",
         examples=[(100, 1, 2, 30, True), (70, 2, 2, 30, True), (100, 1, 2, 30, False)]),
    dict(id="batch-admission", kind="feature", params=[("amounts", "&Vec<u64>"), ("balance", "u64")], returns="bool",
         requirement="Return true exactly when the mathematical sum of the batch amounts is <= balance. Do not mutate input or partially apply payments. Empty batch is accepted. Handle sums larger than u64::MAX without overflow. Implement admission for a variable-length batch.",
         verus_requires="true", verus_ensures="r == fits(amounts@, amounts@.len() as int, balance as int)",
         seed="true",
         reference="let mut remaining = balance; for amount in amounts { if *amount > remaining { return false; } remaining -= *amount; } true",
         verus_reference="let mut i = amounts.len(); let mut remaining = balance; while i > 0 invariant i <= amounts.len(), fits(amounts@, amounts@.len() as int, balance as int) == fits(amounts@, i as int, remaining as int), decreases i, { let amount = amounts[i - 1]; reveal(fits); if amount > remaining { return false; } remaining = remaining - amount; i = i - 1; } reveal(fits); true",
         unsupported="proof-lang has no vectors or loops; batch length is not silently bounded/unrolled",
         examples=[([], 0), ([10, 20], 30), ([10, 20], 29)]),
]

FITS_SPEC = """
spec fn fits(values: Seq<u64>, n: int, balance: int) -> bool
    recommends 0 <= n <= values.len(),
    decreases n,
{
    if n <= 0 { true } else { values[n - 1] <= balance && fits(values, n - 1, balance - values[n - 1]) }
}
"""


def oracle(task, args):
    name = task["id"]
    if name == "midpoint":
        return (args[0] + args[1]) // 2
    if name == "rounded-fee":
        return min((args[0] + 999) // 1000, args[1])
    if name == "revocation":
        balance, amount, owner, delegate, revoked, frozen = args
        return balance - amount if (owner or delegate) and not revoked and not frozen and amount <= balance else balance
    if name == "fee-composition":
        return min(args[2], args[0] - args[1])
    if name == "retry-receipt":
        balance, last, seq, amount, authorized = args
        return [balance - amount, seq] if authorized and seq > last and amount <= balance else [balance, last]
    if name == "batch-admission":
        return sum(args[0]) <= args[1]
    raise ValueError(name)


def source(task, arm, body):
    params = ", ".join(f"{name}: {ty}" for name, ty in task["params"])
    if arm == "proof":
        return f"fn candidate({params}) -> {task['returns']}\n requires {task['requires']};\n ensures {task['ensures']};\n{{\n {body}\n}}\n"
    if arm == "rust":
        return f"fn candidate({params}) -> {task['returns']} {{\n {body}\n}}\n"
    prefix = FITS_SPEC if task["id"] == "batch-admission" else ""
    return f"use vstd::prelude::*;\nverus! {{\n{prefix}\nfn candidate({params}) -> (r: {task['returns']})\n requires {task['verus_requires']},\n ensures {task['verus_ensures']},\n{{\n {body}\n}}\n}}\n"
