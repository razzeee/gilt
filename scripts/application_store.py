"""Linux journal adapter for the native pending/chain kernel.

All filesystem code is trusted/tested, not Verus-verified. See
docs/durable-application.md for the storage and executable assumptions.
"""
from copy import deepcopy
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess

MAX = (1 << 128) - 1
STAGES = ('pending-created', 'partial-write', 'written', 'file-synced',
          'renamed', 'directory-synced')
MAX_RECORD = 16 << 20


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(',', ':'), allow_nan=False).encode()


def digest(value):
    return hashlib.sha256(canonical(value)).hexdigest()


def unsigned(value, maximum):
    if type(value) is not int or not 0 <= value <= maximum:
        raise ValueError('invalid unsigned integer')


def accounts_checked(accounts):
    if type(accounts) is not list:
        raise ValueError('accounts must be an array')
    for account in accounts:
        if type(account) is not list or len(account) != 3:
            raise ValueError('invalid account')
        for value, limit in zip(account, [(1 << 32)-1, MAX, MAX]):
            unsigned(value, limit)
        if account[1] > account[2]:
            raise ValueError('initial overdraft')


def events_checked(events):
    if type(events) is not list:
        raise ValueError('events must be an array')
    for event in events:
        if type(event) is not list or len(event) != 2 or type(event[1]) is not bool:
            raise ValueError('invalid event')
        request = event[0]
        if type(request) is not list or len(request) != 7:
            raise ValueError('invalid request')
        for value, limit in zip(request, [MAX, 255, MAX, (1 << 64)-1,
                                          (1 << 64)-1, (1 << 32)-1, MAX]):
            unsigned(value, limit)


def identity_checked(identity):
    if type(identity) is not str or not re.fullmatch(r'[A-Za-z0-9_-]{1,128}', identity):
        raise ValueError('invalid batch identity')


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError('duplicate JSON key')
        result[key] = value
    return result


class NativeEngine:
    """Replay only validated inputs from genesis through the compiled kernel."""
    def __init__(self, executable):
        self.executable = Path(executable).resolve()
        self.identity = hashlib.sha256(self.executable.read_bytes()).hexdigest()

    def replay(self, accounts, batches):
        accounts_checked(accounts)
        tokens = [len(accounts)] + [v for a in accounts for v in a] + [len(batches)]
        for events in batches:
            events_checked(events)
            tokens.append(len(events))
            for request, linked in events:
                tokens.extend(request)
                tokens.append(int(linked))
        result = subprocess.run([str(self.executable)], input=' '.join(map(str, tokens))+'\n',
                                text=True, capture_output=True, timeout=30, check=True)
        snapshots = [[int(v) for v in line.split()] for line in result.stdout.splitlines()]
        if len(snapshots) != len(batches):
            raise ValueError('kernel returned wrong snapshot count')
        return snapshots


class Store:
    """Lock-owning context manager. Reopen after any uncertain publication error."""
    def __init__(self, directory, engine):
        self.directory = Path(directory)
        self.engine = engine
        self.records = []
        self.closed = False
        self.poisoned = False
        self.lock = open(self.directory/'.lock', 'a+b')
        try:
            fcntl.flock(self.lock, fcntl.LOCK_EX)
            self._sync_directory()
            self._recover()
        except BaseException:
            self.close()
            raise

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def close(self):
        if not self.closed:
            self.lock.close()
            self.closed = True

    def _ready(self):
        if self.closed or self.poisoned:
            raise RuntimeError('store must be reopened after close or publication failure')

    def _sync_directory(self):
        fd = os.open(self.directory, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(fd)
        finally:
            os.close(fd)

    def _recover(self):
        names = sorted(p.name for p in self.directory.iterdir() if p.name not in ('.lock', '.pending'))
        previous = ''
        identities = set()
        batches = [[]]  # Empty batch obtains the native genesis snapshot.
        for index, name in enumerate(names):
            if name != f'{index:020}.json':
                raise ValueError('unexpected entry or journal sequence gap')
            with open(self.directory/name, 'rb') as stream:
                data = stream.read(MAX_RECORD+1)
            if len(data) > MAX_RECORD:
                raise ValueError('oversized journal record')
            record = json.loads(data, object_pairs_hook=unique_object)
            if type(record) is not dict or set(record) != {'payload', 'digest'}:
                raise ValueError('invalid record envelope')
            p = record['payload']
            fields = {'version', 'sequence', 'previous', 'engine', 'accounts', 'batch_id', 'events', 'snapshot'}
            if type(p) is not dict or set(p) != fields:
                raise ValueError('invalid payload schema')
            if (type(p['version']) is not int or p['version'] != 1
                    or type(p['sequence']) is not int or p['sequence'] != index
                    or p['previous'] != previous or p['engine'] != self.engine.identity
                    or digest(p) != record['digest']):
                raise ValueError('invalid digest, predecessor, sequence, version or engine')
            if type(p['snapshot']) is not list or any(type(v) is not int or v < 0 for v in p['snapshot']):
                raise ValueError('invalid snapshot encoding')
            if index == 0:
                accounts_checked(p['accounts'])
                if p['batch_id'] is not None or p['events'] != []:
                    raise ValueError('invalid genesis')
            else:
                identity_checked(p['batch_id'])
                events_checked(p['events'])
                if p['accounts'] is not None or p['batch_id'] in identities:
                    raise ValueError('duplicate batch or unexpected accounts')
                identities.add(p['batch_id'])
                batches.append(p['events'])
            self.records.append(record)
            previous = record['digest']
        if self.records:
            actual = self.engine.replay(self.records[0]['payload']['accounts'], batches)
            if actual != [r['payload']['snapshot'] for r in self.records]:
                raise ValueError('journal differs from native transition replay')

    def _publish(self, payload, fault):
        record = dict(payload=payload, digest=digest(payload))
        data = canonical(record)
        if len(data) > MAX_RECORD:
            raise ValueError('record exceeds journal size limit')
        destination = self.directory/f"{payload['sequence']:020}.json"
        try:
            if destination.exists():
                raise ValueError('committed destination already exists')
            with open(self.directory/'.pending', 'wb') as stream:
                fault('pending-created')
                split = len(data)//2
                stream.write(data[:split])
                stream.flush()
                fault('partial-write')
                stream.write(data[split:])
                stream.flush()
                fault('written')
                os.fsync(stream.fileno())
                fault('file-synced')
            os.replace(self.directory/'.pending', destination)
            fault('renamed')
            self._sync_directory()
            fault('directory-synced')
            self.records.append(record)
        except BaseException:
            self.poisoned = True
            raise
        return deepcopy(payload['snapshot'])

    def _payload(self, accounts, identity, events, snapshot):
        return dict(version=1, sequence=len(self.records),
                    previous=self.records[-1]['digest'] if self.records else '',
                    engine=self.engine.identity, accounts=accounts, batch_id=identity,
                    events=events, snapshot=snapshot)

    def initialize(self, accounts, fault=lambda _: None):
        self._ready()
        if self.records:
            raise ValueError('already initialized')
        accounts = deepcopy(accounts)
        snapshot = self.engine.replay(accounts, [[]])[0]
        return self._publish(self._payload(accounts, None, [], snapshot), fault)

    def snapshot(self):
        self._ready()
        if not self.records:
            raise ValueError('not initialized')
        return deepcopy(self.records[-1]['payload']['snapshot'])

    def submit(self, identity, events, fault=lambda _: None):
        self._ready()
        if not self.records:
            raise ValueError('not initialized')
        identity_checked(identity)
        events = deepcopy(events)
        events_checked(events)
        for record in self.records[1:]:
            p = record['payload']
            if p['batch_id'] == identity:
                if p['events'] != events:
                    raise ValueError('batch identity payload conflict')
                return deepcopy(p['snapshot'])
        batches = [r['payload']['events'] for r in self.records] + [events]
        snapshots = self.engine.replay(self.records[0]['payload']['accounts'], batches)
        if snapshots[:-1] != [r['payload']['snapshot'] for r in self.records]:
            raise ValueError('native replay changed committed history')
        return self._publish(self._payload(None, identity, events, snapshots[-1]), fault)
