#[path = "application.rs"]
mod application;

pub use application::{Account, Transfer, Request, State};
use application::{Model, model, valid, result_code, step, total};
use vstd::prelude::*;

verus! {

pub struct Event {
    pub request: Request,
    pub linked: bool,
}

pub open spec fn success(code: u8) -> bool { code == 0 || code == 6 }

pub open spec fn prefix(m: Model, events: Seq<Event>, start: int, end: int) -> Model
    recommends 0 <= start <= end <= events.len(),
    decreases end - start,
{
    if end <= start { m }
    else { step(prefix(m, events, start, end - 1), events[end - 1].request) }
}

pub open spec fn prefix_ok(m: Model, events: Seq<Event>, start: int, end: int) -> bool {
    forall|i: int| start <= i < end ==>
        success(result_code(prefix(m, events, start, i), events[i].request))
}

pub open spec fn failing(m: Model, events: Seq<Event>, start: int, end: int, index: int) -> bool {
    start <= index < end && prefix_ok(m, events, start, index)
        && !success(result_code(prefix(m, events, start, index), events[index].request))
}

pub open spec fn first_failure(m: Model, events: Seq<Event>, start: int, end: int) -> int {
    if exists|i: int| failing(m, events, start, end, i) {
        choose|i: int| failing(m, events, start, end, i)
    } else { end }
}

pub open spec fn closed_state(m: Model, events: Seq<Event>, start: int, end: int) -> Model {
    if first_failure(m, events, start, end) == end { prefix(m, events, start, end) }
    else { m }
}

pub open spec fn closed_codes(m: Model, events: Seq<Event>, start: int, end: int) -> Seq<u8> {
    let failure = first_failure(m, events, start, end);
    Seq::new((end - start) as nat, |j: int|
        if failure == end || j + start == failure {
            result_code(prefix(m, events, start, j + start), events[j + start].request)
        } else { 12 })
}

pub fn copy_state(s: &State) -> (r: State)
    ensures model(r) == model(*s),
{
    let mut accounts: Vec<Account> = Vec::new();
    let mut i = 0;
    while i < s.accounts.len()
        invariant i <= s.accounts.len(), accounts@ == s.accounts@.take(i as int),
        decreases s.accounts.len() - i,
    {
        accounts.push(Account { ledger: s.accounts[i].ledger,
            debits: s.accounts[i].debits, credits: s.accounts[i].credits });
        i = i + 1;
        proof { assert(accounts@ =~= s.accounts@.take(i as int)); }
    }
    let mut history: Vec<Request> = Vec::new();
    i = 0;
    while i < s.history.len()
        invariant i <= s.history.len(), history@ == s.history@.take(i as int),
            accounts@ == s.accounts@,
        decreases s.history.len() - i,
    {
        history.push(application::copy_request(&s.history[i]));
        i = i + 1;
        proof { assert(history@ =~= s.history@.take(i as int)); }
    }
    proof { assert(history@ =~= s.history@); }
    State { accounts, history }
}

pub fn failure_codes(length: usize, failure: usize, code: u8) -> (r: Vec<u8>)
    requires failure < length,
    ensures r@ == Seq::new(length as nat, |i: int| if i == failure { code } else { 12 }),
{
    let mut result = Vec::new();
    let mut i = 0;
    while i < length
        invariant i <= length, result.len() == i,
            forall|j: int| 0 <= j < i ==> result@[j] == if j == failure { code } else { 12 },
        decreases length - i,
    {
        result.push(if i == failure { code } else { 12 });
        i = i + 1;
    }
    proof { assert(result@ =~= Seq::new(length as nat, |i: int| if i == failure { code } else { 12 })); }
    result
}

pub fn run_chain(s: State, events: &Vec<Event>, start: usize, end: usize) -> (r: (State, Vec<u8>))
    requires valid(model(s)), start < end <= events.len(),
    ensures valid(model(r.0)),
        total(model(r.0)) == total(model(s)),
        model(r.0) == closed_state(model(s), events@, start as int, end as int),
        r.1@ == closed_codes(model(s), events@, start as int, end as int),
{
    let ghost original = model(s);
    let mut tentative = copy_state(&s);
    let mut results: Vec<u8> = Vec::new();
    let mut i = start;
    while i < end
        invariant start <= i <= end <= events.len(), start < end,
            model(s) == original, valid(original),
            total(model(tentative)) == total(original),
            valid(model(tentative)), model(tentative) == prefix(original, events@, start as int, i as int),
            prefix_ok(original, events@, start as int, i as int),
            results.len() == i - start,
            forall|j: int| 0 <= j < results.len() ==> results@[j] ==
                result_code(prefix(original, events@, start as int, j + start), events@[j + start].request),
        decreases end - i,
    {
        let (next, code) = application::apply(tentative, application::copy_request(&events[i].request));
        if code != 0 && code != 6 {
            proof {
                assert(failing(original, events@, start as int, end as int, i as int));
                let chosen = first_failure(original, events@, start as int, end as int);
                assert(failing(original, events@, start as int, end as int, chosen));
                assert(chosen == i);
            }
            let failed = failure_codes(end - start, i - start, code);
            proof { assert(failed@ =~= closed_codes(original, events@, start as int, end as int)); }
            return (s, failed);
        }
        tentative = next;
        results.push(code);
        i = i + 1;
    }
    proof {
        assert(!exists|j: int| failing(original, events@, start as int, end as int, j));
        assert(results@ =~= closed_codes(original, events@, start as int, end as int));
    }
    (tentative, results)
}

pub open spec fn boundary_candidate(events: Seq<Event>, start: int, end: int) -> bool {
    start < end <= events.len() && !events[end - 1].linked
        && (forall|i: int| start <= i < end - 1 ==> events[i].linked)
}

pub open spec fn boundary(events: Seq<Event>, start: int) -> int {
    if exists|end: int| boundary_candidate(events, start, end) {
        choose|end: int| boundary_candidate(events, start, end)
    } else { events.len() as int }
}

pub fn next_boundary(events: &Vec<Event>, start: usize) -> (r: usize)
    requires start < events.len(),
    ensures r as int == boundary(events@, start as int), start < r <= events.len(),
        forall|i: int| start <= i < r - 1 ==> events@[i].linked,
        r < events.len() ==> !events@[r as int - 1].linked,
{
    let mut i = start;
    while i < events.len()
        invariant start <= i <= events.len(), start < events.len(),
            forall|j: int| start <= j < i ==> events@[j].linked,
        decreases events.len() - i,
    {
        if !events[i].linked {
            proof {
                assert(boundary_candidate(events@, start as int, i as int + 1));
                let chosen = boundary(events@, start as int);
                assert(boundary_candidate(events@, start as int, chosen));
                assert(chosen == i + 1);
            }
            return i + 1;
        }
        i = i + 1;
    }
    proof { assert(!exists|end: int| boundary_candidate(events@, start as int, end)); }
    i
}

pub open spec fn batch_state(m: Model, events: Seq<Event>, start: int) -> Model
    recommends 0 <= start <= events.len(),
    decreases events.len() - start,
{
    if start >= events.len() { m }
    else {
        let end = boundary(events, start);
        if events[end - 1].linked { m }
        else { batch_state(closed_state(m, events, start, end), events, end) }
    }
}

pub open spec fn batch_codes(m: Model, events: Seq<Event>, start: int) -> Seq<u8>
    recommends 0 <= start <= events.len(),
    decreases events.len() - start,
{
    if start >= events.len() { Seq::empty() }
    else {
        let end = boundary(events, start);
        if events[end - 1].linked {
            Seq::new((end - start) as nat, |j: int| if j == end - start - 1 { 13 } else { 12 })
        } else {
            closed_codes(m, events, start, end)
                + batch_codes(closed_state(m, events, start, end), events, end)
        }
    }
}

pub fn append_codes(mut a: Vec<u8>, b: Vec<u8>) -> (r: Vec<u8>)
    requires a.len() + b.len() <= usize::MAX,
    ensures r@ == a@ + b@,
{
    let ghost original = a@;
    let mut i = 0;
    while i < b.len()
        invariant i <= b.len(), original.len() + b.len() <= usize::MAX,
            a@ == original + b@.take(i as int),
        decreases b.len() - i,
    {
        a.push(b[i]);
        i = i + 1;
        proof { assert(a@ =~= original + b@.take(i as int)); }
    }
    proof { assert(a@ =~= original + b@); }
    a
}

pub fn process_from(s: State, events: &Vec<Event>, start: usize) -> (r: (State, Vec<u8>))
    requires valid(model(s)), start <= events.len(),
    ensures valid(model(r.0)),
        total(model(r.0)) == total(model(s)),
        model(r.0) == batch_state(model(s), events@, start as int),
        r.1@ == batch_codes(model(s), events@, start as int),
        r.1.len() == events.len() - start,
    decreases events.len() - start,
{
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

pub fn process(s: State, events: &Vec<Event>) -> (r: (State, Vec<u8>))
    requires valid(model(s)),
    ensures valid(model(r.0)), model(r.0) == batch_state(model(s), events@, 0),
        total(model(r.0)) == total(model(s)),
        r.1@ == batch_codes(model(s), events@, 0), r.1.len() == events.len(),
{
    process_from(s, events, 0)
}

}

fn main() {}
