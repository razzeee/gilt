"""Sandboxed TypeScript/proof-web checking; expected outputs stay on the host."""
import json
from pathlib import Path
import tempfile
import time

from calibration_sandbox import run
import browser_value_tasks as tasks

NODE = ['/toolchain/bin/node','--disable-wasm-trap-handler','--max-old-space-size=256']


def write(path, value):
    path=Path(path)
    temporary=path.with_suffix(path.suffix+'.tmp')
    temporary.write_text(json.dumps(value,indent=2)+'\n')
    temporary.replace(path)

TS_CHECK = r'''
const ts = require('/verus/node_modules/typescript');
const fs = require('fs');
const text = fs.readFileSync('candidate.ts','utf8');
const ast = ts.createSourceFile('candidate.ts',text,ts.ScriptTarget.ES2022,true);
const expected = JSON.parse(fs.readFileSync('body.json','utf8'));
if (ast.parseDiagnostics.length || ast.statements.length !== 3 ||
    !ts.isTypeAliasDeclaration(ast.statements[0]) || !ts.isTypeAliasDeclaration(ast.statements[1]) ||
    !ts.isFunctionDeclaration(ast.statements[2]) ||
    ast.statements[2].body?.getText(ast) !== '{\n'+expected+'\n}') {
  console.error('proposal escaped the editable function body'); process.exit(1);
}
const options = {strict:true, target:ts.ScriptTarget.ES2022, module:ts.ModuleKind.ES2022,
                 outDir:'out', noEmitOnError:true, skipLibCheck:true};
const program = ts.createProgram(['candidate.ts'], options);
const diagnostics = ts.getPreEmitDiagnostics(program);
if (diagnostics.length) {
  for (const d of diagnostics) console.error(ts.flattenDiagnosticMessageText(d.messageText,'\n'));
  process.exit(1);
}
if (program.emit().emitSkipped) process.exit(1);
'''


def driver(task, arm):
    return '''import {candidate} from './out/candidate.js';
import fs from 'node:fs';
const meta = '''+json.dumps({k:task[k] for k in ('inputs','outputs','args')})+''';
const numberBytes = '''+json.dumps(arm == 'verified')+''';
function domain(v,t) {
  if (numberBytes && t==='u8') return Number.isInteger(v) && v>=0 && v<=255;
  return t==='boolean' ? typeof v==='boolean' : typeof v==='bigint' && v>=0n && v<=(t==='u8'?255n:18446744073709551615n);
}
function decode(raw,fields) {
  return Object.fromEntries(fields.map(([n,t])=>{
    const value = typeof raw[n]==='string' ? BigInt(raw[n]) : raw[n];
    if (numberBytes && t==='u8' && typeof value==='bigint' && value>=0n && value<=255n)
      return [n,Number(value)];
    return [n,value];
  }));
}
for (const raw of JSON.parse(fs.readFileSync(0,'utf8'))) {
  const c={state:decode(raw.state,meta.inputs),...decode(raw,meta.args)};
  if (!meta.inputs.every(([n,t])=>domain(c.state[n],t)) || !meta.args.every(([n,t])=>domain(c[n],t))) throw Error('bad fixture');
  const result=candidate(Object.freeze(c.state),...meta.args.map(([n])=>c[n]));
  if (!result || typeof result!=='object' || Object.keys(result).length!==meta.outputs.length || !meta.outputs.every(([n,t])=>domain(result[n],t))) throw Error('output domain/shape');
  console.log(JSON.stringify(Object.fromEntries(meta.outputs.map(([n,t])=>[n,t==='boolean'?result[n]:String(result[n])]))));
}
'''


def evaluate(config,task,arm,body,corpus,destination,baseline=None):
    destination=Path(destination); destination.mkdir(parents=True,exist_ok=False)
    start=time.monotonic()
    source=tasks.source(task,arm,body)
    extension='ts' if arm=='typescript' else 'vts'
    (destination/f'candidate.{extension}').write_text(source)
    with tempfile.TemporaryDirectory(prefix='browser-value-',dir='/tmp/opencode') as temporary:
        work=Path(temporary);(work/'out').mkdir()
        (work/'package.json').write_text('{"type":"module"}')
        (work/f'candidate.{extension}').write_text(source)
        (work/'body.json').write_text(json.dumps(body))
        (work/'compile.cjs').write_text(TS_CHECK)
        (work/'driver.mjs').write_text(driver(task,arm))
        if arm=='typescript':
            command=NODE+['compile.cjs']
        else:
            if baseline is None:raise ValueError('verified builds require protected baseline')
            (work/'baseline.json').write_text(baseline)
            command=['/usr/bin/env','GILT_Z3=/verus/z3','/proof-eval','build','candidate.vts','baseline.json','out/candidate.js']
        built=run(work,command,config.node,config.tools,proof_eval=config.compiler,timeout=45)
        write(destination/'build.json',built)
        compile_ms=(time.monotonic()-start)*1000
        if built['exit']:
            return dict(accepted=False,stage='compile-or-proof',compile_ms=compile_ms,
                        diagnostics=(built['stdout']+'\n'+built['stderr'])[-14000:])
        if arm=='verified':
            proof=json.loads(built['stdout'])
            if proof['status']!='passed':raise RuntimeError('successful compiler without proof marker')
        (destination/'candidate.js').write_bytes((work/'out/candidate.js').read_bytes())
        before=time.monotonic()
        executed=run(work,NODE+['driver.mjs'],config.node,config.tools,
                     stdin=json.dumps(tasks.encode(corpus)),timeout=10)
        execution_ms=(time.monotonic()-before)*1000
        write(destination/'execution.json',executed)
    expected=[tasks.encode(tasks.oracle(task,c)) for c in corpus]
    try:actual=[json.loads(line) for line in executed['stdout'].splitlines()]
    except ValueError:actual=[]
    accepted=executed['exit']==0 and actual==expected
    mismatch=next((i for i,(a,b) in enumerate(zip(actual,expected)) if a!=b),min(len(actual),len(expected)))
    return dict(accepted=accepted,stage='accepted' if accepted else 'behavior',compile_ms=compile_ms,
                execution_ms=execution_ms,cases=len(corpus),diagnostics='' if accepted else json.dumps(dict(
                    error=executed['stderr'][-3000:],case=corpus[mismatch] if mismatch<len(corpus) else None,
                    expected=expected[mismatch] if mismatch<len(expected) else None,
                    actual=actual[mismatch] if mismatch<len(actual) else None)))
