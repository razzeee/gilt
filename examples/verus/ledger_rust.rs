pub struct Ledger {
    pub sender: u64,
    pub recipient: u64,
    pub treasury: u64,
    pub last_seq: u64,
}

pub fn batch_total(amounts: &Vec<u64>, limit: u64) -> (bool, u64) {
    // BEGIN batch_total
    let mut i: usize = 0;
    let mut acc: u64 = 0;
    while i < amounts.len() {
        let amount = amounts[i];
        if amount > limit - acc {
            return (false, 0);
        }
        acc = acc + amount;
        i = i + 1;
    }
    (true, acc)
    // END batch_total
}

pub fn apply_batch(s: Ledger, seq: u64, authorized: bool, revoked: bool,
    frozen: bool, amounts: &Vec<u64>, fee: u64) -> (Ledger, bool) {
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

pub fn rejected_retry(s: Ledger, seq: u64, amounts: &Vec<u64>, fee: u64) -> Ledger {
    let (next, _) = apply_batch(s, seq, true, false, false, amounts, fee);
    next
}

fn main() {}
