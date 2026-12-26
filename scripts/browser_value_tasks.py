"""Matched browser-maintenance fixtures; oracles are separate Python algorithms."""
import itertools
import random

MAX = 2**64 - 1
EPOCH = '18446744073709551615n'

TASKS = [
    dict(id='coalesce-refresh',
         requirement='Change start to coalesce refreshes. If already active, preserve epoch/activity and mark queued=true without starting. If idle and epoch<MAX, increment epoch, activate, clear queued and report started=true. If idle at MAX, preserve the entire state and report started=false. Never wrap epochs.',
         inputs=[('epoch','u64'),('active','boolean'),('queued','boolean')], args=[],
         outputs=[('epoch','u64'),('active','boolean'),('queued','boolean'),('started','boolean')],
         expected=dict(epoch=f'!state.active && state.epoch < {EPOCH} ? state.epoch + 1n : state.epoch',
                       active=f'state.active || state.epoch < {EPOCH}',
                       queued=f'state.active ? true : (state.epoch < {EPOCH} ? false : state.queued)',
                       started=f'!state.active && state.epoch < {EPOCH}'),
         seed=dict(epoch=f'state.epoch < {EPOCH} ? state.epoch + 1n : state.epoch',
                   active=f'state.epoch < {EPOCH} ? true : state.active',
                   queued=f'state.epoch < {EPOCH} ? false : state.queued',
                   started=f'state.epoch < {EPOCH}')),
    dict(id='drain-refresh',
         requirement='Change completion to drain one coalesced refresh. A stale ticket or inactive state preserves state and reports published=false, restarted=false. A current active completion publishes. If queued and epoch<MAX, advance epoch, remain active, clear queued, and report restarted=true. Otherwise close activity and clear queued without advancing epoch; published remains true even at MAX.',
         inputs=[('epoch','u64'),('active','boolean'),('queued','boolean')],args=[('ticket','u64')],
         outputs=[('epoch','u64'),('active','boolean'),('queued','boolean'),('published','boolean'),('restarted','boolean')],
         expected=dict(epoch=f'state.active && ticket === state.epoch && state.queued && state.epoch < {EPOCH} ? state.epoch + 1n : state.epoch',
                       active=f'state.active && ticket === state.epoch ? (state.queued && state.epoch < {EPOCH}) : state.active',
                       queued='state.active && ticket === state.epoch ? false : state.queued',
                       published='state.active && ticket === state.epoch',
                       restarted=f'state.active && ticket === state.epoch && state.queued && state.epoch < {EPOCH}'),
         seed=dict(epoch='state.epoch',active='state.active && ticket !== state.epoch',
                   queued='state.active && ticket === state.epoch ? false : state.queued',
                   published='state.active && ticket === state.epoch',restarted='false')),
    dict(id='retry-budget',
         requirement='Add bounded retry to a failed search. Stale/inactive failures preserve state and report restarted=false. For a current active failure, restart only when retryable, retries<limit and epoch<MAX; advance epoch and retries by one, stay active, report restarted=true. Otherwise close activity with epoch/retries unchanged and restarted=false. All supplied retries/limits are u8, including inconsistent states with retries>limit.',
         inputs=[('epoch','u64'),('active','boolean'),('retries','u8')],args=[('ticket','u64'),('retryable','boolean'),('limit','u8')],
         outputs=[('epoch','u64'),('active','boolean'),('retries','u8'),('restarted','boolean')],
         expected={},
         seed=dict(epoch='state.epoch',active='state.active && ticket !== state.epoch',retries='state.retries',restarted='false')),
    dict(id='resize-selection',
         requirement='Update pagination after total item count changes. Preserve generation. Set count to newCount. If newCount is zero set selected to zero; otherwise clamp old selected to at most newCount-1. Old count/selection need not be consistent. Full u64 inputs are supported without overflow or underflow.',
         inputs=[('generation','u64'),('count','u64'),('selected','u64')],args=[('newCount','u64')],
         outputs=[('generation','u64'),('count','u64'),('selected','u64')],
         expected=dict(generation='state.generation',count='newCount',selected='newCount === 0n ? 0n : (state.selected < newCount ? state.selected : newCount - 1n)'),
         seed=dict(generation='state.generation',count='newCount',selected='state.selected')),
]
retry = f'state.active && ticket === state.epoch && retryable && state.retries < limit && state.epoch < {EPOCH}'
TASKS[2]['expected'] = dict(epoch=f'{retry} ? state.epoch + 1n : state.epoch',
                           active=f'state.active && ticket === state.epoch ? (retryable && state.retries < limit && state.epoch < {EPOCH}) : state.active',
                           retries=f'{retry} ? state.retries + 1n : state.retries',restarted=retry)

# Relational guarantees expose requirements rather than reference field expressions.
TASKS[0]['contracts'] = [
    f'result.started === (!state.active && state.epoch < {EPOCH})',
    f'!result.started || (state.epoch < {EPOCH} && result.epoch === state.epoch + 1n && result.active && !result.queued)',
    'result.started || (result.epoch === state.epoch && result.active === state.active)',
    '!state.active || result.queued',
    'state.active || result.started || result.queued === state.queued',
]
TASKS[1]['contracts'] = [
    'result.published === (state.active && ticket === state.epoch)',
    f'result.restarted === (result.published && state.queued && state.epoch < {EPOCH})',
    f'!result.restarted || (state.epoch < {EPOCH} && result.epoch === state.epoch + 1n && result.active)',
    'result.restarted || result.epoch === state.epoch',
    '!result.published || !result.queued',
    'result.published || (result.queued === state.queued && result.active === state.active)',
    '!result.published || result.restarted || !result.active',
]
TASKS[2]['contracts'] = [
    f'result.restarted === ({retry})',
    f'!result.restarted || (state.epoch < {EPOCH} && state.retries < 255n && result.epoch === state.epoch + 1n && result.retries === state.retries + 1n && result.active)',
    'result.restarted || (result.epoch === state.epoch && result.retries === state.retries && result.active === (state.active && ticket !== state.epoch))',
]
TASKS[3]['contracts'] = [
    'result.generation === state.generation && result.count === newCount',
    'newCount !== 0n || result.selected === 0n',
    'newCount === 0n || result.selected < newCount',
    'result.selected <= state.selected',
    '!(state.selected < newCount) || result.selected === state.selected',
    '!(newCount > 0n && state.selected >= newCount) || result.selected === newCount - 1n',
]


def body(expressions):
    return 'return {\n' + ',\n'.join(f'    {name}: {expr}' for name,expr in expressions.items()) + '\n};'


def source(task, arm, implementation):
    def ty(t):
        return ('bigint' if t != 'boolean' else t) if arm == 'typescript' else t
    def record(name,fields):
        readonly='readonly ' if arm=='typescript' else ''
        return 'type '+name+' = { '+ ' '.join(f'{readonly}{n}: {ty(t)};' for n,t in fields)+' };\n'
    code = record('Input',task['inputs']) + record('Output',task['outputs'])
    params = ', '.join(['state: Input']+[f'{n}: {ty(t)}' for n,t in task['args']])
    code += f'export function candidate({params}): Output {{\n'
    if arm == 'verified':
        code += ''.join(f'    ensures({expr});\n' for expr in task['contracts'])
    return code+implementation+'\n}\n'


def oracle(task, case):
    s = case['state']; out = dict(s)
    if task['id'] == 'coalesce-refresh':
        started = False
        if s['active']:
            out['queued'] = True
        elif s['epoch'] < MAX:
            out.update(epoch=s['epoch']+1,active=True,queued=False); started=True
        return dict(out,started=started)
    if task['id'] == 'drain-refresh':
        published = s['active'] and case['ticket']==s['epoch']; restarted=False
        if published:
            restarted=s['queued'] and s['epoch'] < MAX
            out.update(epoch=s['epoch']+int(restarted),active=restarted,queued=False)
        return dict(out,published=published,restarted=restarted)
    if task['id'] == 'retry-budget':
        restarted=False
        if s['active'] and case['ticket']==s['epoch']:
            restarted=case['retryable'] and s['retries'] < case['limit'] and s['epoch'] < MAX
            out.update(epoch=s['epoch']+int(restarted),active=restarted,retries=s['retries']+int(restarted))
        return dict(out,restarted=restarted)
    count=case['newCount']
    return dict(generation=s['generation'],count=count,selected=min(s['selected'],max(count-1,0)))


def cases(task, hidden=False):
    rng=random.Random(20261018+TASKS.index(task)+(1000 if hidden else 0))
    bounds=[0,1,2,MAX-1,MAX]
    result=[]
    if not hidden:
        if task['id']=='resize-selection':
            result=[dict(state=dict(generation=g,count=c,selected=i),newCount=n)
                    for g,c,i,n in itertools.product([0,MAX],[0,MAX],bounds,bounds)]
        elif task['id']=='retry-budget':
            for epoch,active,retries,limit,retryable in itertools.product(bounds,[False,True],[0,1,254,255],[0,1,254,255],[False,True]):
                for ticket in sorted({epoch,max(0,epoch-1),min(MAX,epoch+1)}):
                    result.append(dict(state=dict(epoch=epoch,active=active,retries=retries),ticket=ticket,retryable=retryable,limit=limit))
        else:
            for epoch,active,queued in itertools.product(bounds,[False,True],[False,True]):
                state=dict(epoch=epoch,active=active,queued=queued)
                if task['id']=='coalesce-refresh': result.append(dict(state=state))
                else:
                    for ticket in sorted({epoch,max(0,epoch-1),min(MAX,epoch+1)}):result.append(dict(state=state,ticket=ticket))
    for _ in range(512 if hidden else 64):
        def sample(ty):
            if ty=='boolean':return bool(rng.randrange(2))
            maximum=255 if ty=='u8' else MAX
            return rng.choice([0,1,maximum,rng.randrange(maximum+1)])
        case=dict(state={n:sample(t) for n,t in task['inputs']})
        case.update({n:sample(t) for n,t in task['args']})
        if 'ticket' in case and rng.randrange(2):case['ticket']=case['state']['epoch']
        result.append(case)
    return result


def encode(value):
    if type(value) is int:return str(value)
    if isinstance(value,list):return [encode(v) for v in value]
    if isinstance(value,dict):return {k:encode(v) for k,v in value.items()}
    return value


def mutants(task):
    """Ordinary boundary/control-flow faults, not secret magic constants."""
    yield 'old-behavior', body(task['seed'])
    ref=body(task['expected'])
    if task['id']=='coalesce-refresh':
        yield 'drops-queued', body(dict(task['expected'],queued='false'))
        yield 'wraps-exhausted',body(dict(task['expected'],epoch=f'state.active ? state.epoch : (state.epoch < {EPOCH} ? state.epoch + 1n : 0n)'))
    elif task['id']=='drain-refresh':
        yield 'stale-publishes', body(dict(task['expected'],published='state.active'))
        yield 'forgets-restart-epoch', body(dict(task['expected'],epoch='state.epoch'))
    elif task['id']=='retry-budget':
        yield 'off-by-one-budget',ref.replace('state.retries < limit','state.retries <= limit')
        yield 'forgets-retry-count',body(dict(task['expected'],retries='state.retries'))
    else:
        yield 'wrong-last-index',ref.replace('newCount - 1n','newCount')
        yield 'changes-generation',body(dict(task['expected'],generation='0n'))
