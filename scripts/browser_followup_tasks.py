"""New untrialed maintenance tasks after checked bindings; not independent authorship."""
import itertools
import random
from browser_value_tasks import MAX, EPOCH, body, source, encode

ack='state.saving && ack === state.pendingRevision'
page='state.active && responseEpoch === state.epoch && page === state.nextPage'
advance=f'{page} && count > 0n && state.nextPage < {EPOCH}'
reserve=f'!state.closed && cost <= state.remaining && state.inFlight < {EPOCH}'
expired='state.active && !state.closed && now >= state.lastActivity && now - state.lastActivity >= timeout'

TASKS=[
    dict(id='optimistic-save-ack',
         requirement='Handle an asynchronous save acknowledgment without erasing newer edits. Acknowledge only while saving and when ack equals pendingRevision. An accepted acknowledgment ends saving; on success dirty becomes (revision != ack), and on failure dirty becomes true. Stale/inactive acknowledgments preserve all state. Always preserve revision and pendingRevision. Return accepted. No ordering relationship between revision/pendingRevision/ack is assumed.',
         inputs=[('revision','u64'),('pendingRevision','u64'),('saving','boolean'),('dirty','boolean')],args=[('ack','u64'),('success','boolean')],
         outputs=[('revision','u64'),('pendingRevision','u64'),('saving','boolean'),('dirty','boolean'),('accepted','boolean')],
         expected=dict(revision='state.revision',pendingRevision='state.pendingRevision',saving=f'{ack} ? false : state.saving',dirty=f'{ack} ? (!success || state.revision !== ack) : state.dirty',accepted=ack),
         seed=dict(revision='state.revision',pendingRevision='state.pendingRevision',saving=f'{ack} ? false : state.saving',dirty=f'{ack} ? !success : state.dirty',accepted=ack),
         contracts=['result.revision === state.revision && result.pendingRevision === state.pendingRevision',f'result.accepted === ({ack})','!result.accepted || (!result.saving && result.dirty === (!success || state.revision !== ack))','result.accepted || (result.saving === state.saving && result.dirty === state.dirty)']),
    dict(id='ordered-page-completion',
         requirement='Accept a page completion only when active, responseEpoch matches epoch, and page matches nextPage. Rejected completions preserve all state. Accepted completion closes activity. If count>0 and nextPage<MAX, advance nextPage by one and keep hasMore=true; otherwise leave nextPage unchanged and set hasMore=false. Always preserve epoch. Return accepted. Input count is a scalar, not a collection to merge.',
         inputs=[('epoch','u64'),('nextPage','u64'),('active','boolean'),('hasMore','boolean')],args=[('responseEpoch','u64'),('page','u64'),('count','u64')],
         outputs=[('epoch','u64'),('nextPage','u64'),('active','boolean'),('hasMore','boolean'),('accepted','boolean')],
         expected=dict(epoch='state.epoch',nextPage=f'{advance} ? state.nextPage + 1n : state.nextPage',active=f'{page} ? false : state.active',hasMore=f'{page} ? (count > 0n && state.nextPage < {EPOCH}) : state.hasMore',accepted=page),
         seed={},
         contracts=['result.epoch === state.epoch',f'result.accepted === ({page})','!result.accepted || !result.active','result.accepted || (result.nextPage === state.nextPage && result.active === state.active && result.hasMore === state.hasMore)',f'!result.accepted || result.hasMore === (count > 0n && state.nextPage < {EPOCH})',f'!(result.accepted && result.hasMore) || (state.nextPage < {EPOCH} && result.nextPage === state.nextPage + 1n)','(result.accepted && result.hasMore) || result.nextPage === state.nextPage']),
    dict(id='closed-request-budget',
         requirement='Reserve a request budget atomically. Accept only if not closed, cost<=remaining and inFlight<MAX. Acceptance subtracts cost from remaining and increments inFlight by one. Rejection preserves both counters. Always preserve closed. Zero-cost requests still consume one inFlight slot. Return accepted. Support all u64 values without wrapping or underflow.',
         inputs=[('remaining','u64'),('inFlight','u64'),('closed','boolean')],args=[('cost','u64')],
         outputs=[('remaining','u64'),('inFlight','u64'),('closed','boolean'),('accepted','boolean')],
         expected=dict(remaining=f'{reserve} ? state.remaining - cost : state.remaining',inFlight=f'{reserve} ? state.inFlight + 1n : state.inFlight',closed='state.closed',accepted=reserve),
         seed={},
         contracts=['result.closed === state.closed',f'result.accepted === ({reserve})',f'!result.accepted || (cost <= state.remaining && state.inFlight < {EPOCH} && result.remaining === state.remaining - cost && result.inFlight === state.inFlight + 1n)','result.accepted || (result.remaining === state.remaining && result.inFlight === state.inFlight)']),
    dict(id='inclusive-idle-timeout',
         requirement='Make idle timeout inclusive and safe against clock rollback. Expire only when active, not already closed, now>=lastActivity, and elapsed now-lastActivity>=timeout. An expiration closes the session and clears active. Otherwise preserve state, including already-closed or inactive input states. Always preserve lastActivity. Return expired. Zero timeout expires at equality; timestamps and timeout are full u64 values.',
         inputs=[('lastActivity','u64'),('active','boolean'),('closed','boolean')],args=[('now','u64'),('timeout','u64')],
         outputs=[('lastActivity','u64'),('active','boolean'),('closed','boolean'),('expired','boolean')],
         expected=dict(lastActivity='state.lastActivity',active=f'{expired} ? false : state.active',closed=f'{expired} ? true : state.closed',expired=expired),
         seed={},
         contracts=['result.lastActivity === state.lastActivity',f'result.expired === ({expired})','!result.expired || (!result.active && result.closed)','result.expired || (result.active === state.active && result.closed === state.closed)']),
]
TASKS[1]['seed']={k:v.replace(' && page === state.nextPage','') for k,v in TASKS[1]['expected'].items()}
TASKS[2]['seed']={k:v.replace('!state.closed && ','') for k,v in TASKS[2]['expected'].items()}
TASKS[3]['seed']={k:v.replace('now - state.lastActivity >= timeout','now - state.lastActivity > timeout') for k,v in TASKS[3]['expected'].items()}


def oracle(task,c):
    s=c['state'];r=dict(s)
    if task['id']=='optimistic-save-ack':
        accepted=s['saving'] and c['ack']==s['pendingRevision']
        if accepted:r.update(saving=False,dirty=not c['success'] or s['revision']!=c['ack'])
        return dict(r,accepted=accepted)
    if task['id']=='ordered-page-completion':
        accepted=s['active'] and c['responseEpoch']==s['epoch'] and c['page']==s['nextPage']
        if accepted:
            more=c['count']>0 and s['nextPage']<MAX
            r.update(active=False,nextPage=s['nextPage']+int(more),hasMore=more)
        return dict(r,accepted=accepted)
    if task['id']=='closed-request-budget':
        accepted=not s['closed'] and c['cost']<=s['remaining'] and s['inFlight']<MAX
        if accepted:r.update(remaining=s['remaining']-c['cost'],inFlight=s['inFlight']+1)
        return dict(r,accepted=accepted)
    expired=s['active'] and not s['closed'] and c['now']>=s['lastActivity'] and c['now']-s['lastActivity']>=c['timeout']
    if expired:r.update(active=False,closed=True)
    return dict(r,expired=expired)


def cases(task,hidden=False):
    rng=random.Random(20261101+TASKS.index(task)+(1000 if hidden else 0));result=[]
    bounds=[0,1,2,MAX-1,MAX]
    if not hidden:
        if task['id']=='optimistic-save-ack':
            for revision,pending,saving,dirty,success in itertools.product(bounds,bounds,[False,True],[False,True],[False,True]):
                for ack in sorted({pending,max(0,pending-1),min(MAX,pending+1)}):
                    result.append(dict(state=dict(revision=revision,pendingRevision=pending,saving=saving,dirty=dirty),ack=ack,success=success))
        elif task['id']=='ordered-page-completion':
            for epoch,nextpage,active,more in itertools.product([0,1,MAX],[0,1,MAX],[False,True],[False,True]):
                for response,page,count in itertools.product(sorted({epoch,max(0,epoch-1),min(MAX,epoch+1)}),sorted({nextpage,max(0,nextpage-1),min(MAX,nextpage+1)}),[0,1,MAX]):
                    result.append(dict(state=dict(epoch=epoch,nextPage=nextpage,active=active,hasMore=more),responseEpoch=response,page=page,count=count))
        elif task['id']=='closed-request-budget':
            for remaining,inflight,closed,cost in itertools.product(bounds,bounds,[False,True],bounds):
                result.append(dict(state=dict(remaining=remaining,inFlight=inflight,closed=closed),cost=cost))
        else:
            for last,now,timeout,active,closed in itertools.product(bounds,bounds,bounds,[False,True],[False,True]):
                result.append(dict(state=dict(lastActivity=last,active=active,closed=closed),now=now,timeout=timeout))
    for _ in range(512 if hidden else 64):
        def sample(ty):return bool(rng.randrange(2)) if ty=='boolean' else rng.choice([0,1,MAX,rng.randrange(MAX+1)])
        case=dict(state={n:sample(t) for n,t in task['inputs']});case.update({n:sample(t) for n,t in task['args']})
        if 'ack' in case and rng.randrange(2):case['ack']=case['state']['pendingRevision']
        if 'responseEpoch' in case and rng.randrange(2):case['responseEpoch']=case['state']['epoch']
        if 'page' in case and rng.randrange(2):case['page']=case['state']['nextPage']
        result.append(case)
    return result


def mutants(task):
    yield 'old-behavior',body(task['seed'])
    ref=task['expected']
    if task['id']=='optimistic-save-ack':
        yield 'stale-accepted',body(dict(ref,accepted='state.saving'))
        yield 'forgets-revision',body(dict(ref,revision='0n'))
    elif task['id']=='ordered-page-completion':
        yield 'wraps-page',body(dict(ref,nextPage=f'{page} && count > 0n ? (state.nextPage < {EPOCH} ? state.nextPage + 1n : 0n) : state.nextPage'))
        yield 'forgets-close',body(dict(ref,active='state.active'))
    elif task['id']=='closed-request-budget':
        yield 'unchecked-subtraction',body(dict(ref,remaining='state.remaining - cost'))
        yield 'off-by-one-capacity',body({k:v.replace(f'state.inFlight < {EPOCH}',f'state.inFlight <= {EPOCH}') for k,v in ref.items()})
    else:
        yield 'rollback-expiry',body(dict(ref,expired='state.active && !state.closed && (now >= state.lastActivity ? now - state.lastActivity : state.lastActivity - now) >= timeout'))
        yield 'reopens-closed',body(dict(ref,closed='false'))
