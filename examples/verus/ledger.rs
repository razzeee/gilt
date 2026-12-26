use vstd::prelude::*;

verus! {

pub struct Ledger {
    pub sender: u64,
    pub recipient: u64,
    pub treasury: u64,
    pub last_seq: u64,
}

pub open spec fn sum_prefix(values: Seq<u64>, n: int) -> int
    recommends 0 <= n <= values.len(),
    decreases n,
{
    if n <= 0 { 0 } else { sum_prefix(values, n - 1) + values[n - 1] }
}

proof fn sum_monotone(values: Seq<u64>, lo: int, hi: int)
    requires 0 <= lo <= hi <= values.len(),
    ensures sum_prefix(values, lo) <= sum_prefix(values, hi),
    decreases hi - lo,
{
    if lo < hi {
        sum_monotone(values, lo, hi - 1);
    }
}

pub open spec fn same(a: Ledger, b: Ledger) -> bool {
    a.sender == b.sender && a.recipient == b.recipient
        && a.treasury == b.treasury && a.last_seq == b.last_seq
}

pub open spec fn total(s: Ledger) -> int {
    s.sender as int + s.recipient as int + s.treasury as int
}

pub open spec fn allowed(s: Ledger, seq: u64, authorized: bool, revoked: bool,
    frozen: bool, amounts: Seq<u64>, fee: u64) -> bool
{
    authorized && !revoked && !frozen && seq > s.last_seq
        && fee <= s.sender
        && sum_prefix(amounts, amounts.len() as int) <= s.sender - fee
        && sum_prefix(amounts, amounts.len() as int) <= u64::MAX - s.recipient
        && fee <= u64::MAX - s.treasury
}

pub fn batch_total(amounts: &Vec<u64>, limit: u64) -> (r: (bool, u64))
    ensures
        r.0 == (sum_prefix(amounts@, amounts@.len() as int) <= limit),
        r.0 ==> r.1 as int == sum_prefix(amounts@, amounts@.len() as int),
        r.0 ==> r.1 <= limit,
        !r.0 ==> r.1 == 0,
{
    // BEGIN batch_total
    let mut i: usize = 0;
    let mut acc: u64 = 0;
    while i < amounts.len()
        invariant
            i <= amounts.len(),
            acc <= limit,
            acc as int == sum_prefix(amounts@, i as int),
        decreases amounts.len() - i,
    {
        let amount = amounts[i];
        if amount > limit - acc {
            proof { sum_monotone(amounts@, i as int + 1, amounts@.len() as int); }
            return (false, 0);
        }
        acc = acc + amount;
        i = i + 1;
    }
    (true, acc)
    // END batch_total
}

pub fn apply_batch(s: Ledger, seq: u64, authorized: bool, revoked: bool,
    frozen: bool, amounts: &Vec<u64>, fee: u64) -> (r: (Ledger, bool))
    ensures
        r.1 == allowed(s, seq, authorized, revoked, frozen, amounts@, fee),
        total(r.0) == total(s),
        r.0.last_seq >= s.last_seq,
        r.1 ==> r.0.sender as int == s.sender - sum_prefix(amounts@, amounts@.len() as int) - fee,
        r.1 ==> r.0.recipient as int == s.recipient + sum_prefix(amounts@, amounts@.len() as int),
        r.1 ==> r.0.treasury as int == s.treasury + fee,
        r.1 ==> r.0.last_seq == seq,
        !r.1 ==> same(r.0, s),
{
    // BEGIN apply_batch
    if !authorized || revoked || frozen || seq <= s.last_seq || fee > s.sender {
        return (s, false);
    }
    let (fits, amount) = batch_total(amounts, s.sender - fee);
    if !fits || amount > u64::MAX - s.recipient || fee > u64::MAX - s.treasury {
        return (s, false);
    }
    (Ledger {
        sender: s.sender - amount - fee,
        recipient: s.recipient + amount,
        treasury: s.treasury + fee,
        last_seq: seq,
    }, true)
    // END apply_batch
}

pub fn rejected_retry(s: Ledger, seq: u64, amounts: &Vec<u64>, fee: u64) -> (r: Ledger)
    requires seq <= s.last_seq,
    ensures same(r, s),
{
    let (next, _) = apply_batch(s, seq, true, false, false, amounts, fee);
    next
}

}

fn main() {}
