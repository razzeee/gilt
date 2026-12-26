#[path = "application_rust.rs"]
mod application;

pub use application::{Account, Transfer, Request, State};

pub struct Event {
    pub request: Request,
    pub linked: bool,
}

pub fn copy_state(s: &State) -> State {
    let mut accounts = Vec::new();
    let mut i = 0;
    while i < s.accounts.len() {
        accounts.push(Account { ledger: s.accounts[i].ledger,
            debits: s.accounts[i].debits, credits: s.accounts[i].credits });
        i += 1;
    }
    let mut history = Vec::new();
    i = 0;
    while i < s.history.len() {
        history.push(application::copy_request(&s.history[i]));
        i += 1;
    }
    State { accounts, history }
}

pub fn failure_codes(length: usize, failure: usize, code: u8) -> Vec<u8> {
    let mut result = Vec::new();
    let mut i = 0;
    while i < length {
        result.push(if i == failure { code } else { 12 });
        i += 1;
    }
    result
}

pub fn run_chain(s: State, events: &Vec<Event>, start: usize, end: usize) -> (State, Vec<u8>) {
    let mut tentative = copy_state(&s);
    let mut results = Vec::new();
    let mut i = start;
    while i < end {
        let (next, code) = application::apply(tentative, application::copy_request(&events[i].request));
        if code != 0 && code != 6 {
            let failed = failure_codes(end - start, i - start, code);
            return (s, failed);
        }
        tentative = next;
        results.push(code);
        i += 1;
    }
    (tentative, results)
}

pub fn next_boundary(events: &Vec<Event>, start: usize) -> usize {
    let mut i = start;
    while i < events.len() {
        if !events[i].linked {
            return i + 1;
        }
        i += 1;
    }
    i
}

pub fn append_codes(mut a: Vec<u8>, b: Vec<u8>) -> Vec<u8> {
    let mut i = 0;
    while i < b.len() {
        a.push(b[i]);
        i += 1;
    }
    a
}

pub fn process_from(s: State, events: &Vec<Event>, start: usize) -> (State, Vec<u8>) {
    if start == events.len() { return (s, Vec::new()); }
    let end = next_boundary(events, start);
    if events[end - 1].linked {
        let codes = failure_codes(end - start, end - start - 1, 13);
        return (s, codes);
    }
    let (next, codes) = run_chain(s, events, start, end);
    let (final_state, tail) = process_from(next, events, end);
    let combined = append_codes(codes, tail);
    (final_state, combined)
}

pub fn process(s: State, events: &Vec<Event>) -> (State, Vec<u8>) {
    process_from(s, events, 0)
}

fn main() {}
