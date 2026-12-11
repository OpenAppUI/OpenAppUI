#!/usr/bin/env python3
"""Run named operator mutants; preserve exact source bytes and fail closed."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import time
import tomllib
from gate_roster import code_view
from known_red import read_jsonl
import style_axes_gate as house

ROOT=Path(__file__).resolve().parent.parent

def pins(family=None):
    data=tomllib.loads((ROOT/'scripts/mutants.toml').read_text())['mutant']
    names=[pin['name'] for pin in data]
    if len(names)!=10 or len(set(names))!=10:raise ValueError('mutation roster must contain ten unique names')
    for pin in data:
        for field in ('family','package','target','source','test','anchor','old','new'):
            if not isinstance(pin[field],str) or not pin[field]:raise ValueError('invalid mutation '+field)
        if pin['anchor'].count(pin['old'])!=1:raise ValueError('mutation old expression must appear once in its anchor')
    return [pin for pin in data if family is None or pin['family']==family]

def replacement(source,pin):
    view=code_view(source.decode('utf-8'))
    if view.count(pin['anchor'])!=1:raise ValueError('source anchor is missing or ambiguous')
    character=view.index(pin['anchor']);at=len(view[:character].encode('utf-8'))
    anchor=pin['anchor'].encode('utf-8');end=at+len(anchor)
    if source[at:end]!=anchor:raise ValueError('source anchor byte alignment differs')
    changed=pin['anchor'].replace(pin['old'],pin['new'],1).encode('utf-8')
    return source[:at]+changed+source[end:]

def execute(root,pin,folder,phase):
    expected=pin['package']+'::'+pin['target']+' '+pin['test']
    command=house.executable(['cargo','nextest','run','-p',pin['package'],'--test',pin['target'],
        '-E','test(='+pin['test']+')','--no-fail-fast','--retries','0','--test-threads','1','--message-format','libtest-json-plus'])
    env=dict(os.environ,NEXTEST_EXPERIMENTAL_LIBTEST_JSON='1')
    report=folder/(phase+'.jsonl');log=folder/(phase+'.log')
    with report.open('w') as output,log.open('w') as error:
        run=subprocess.run(command,cwd=root,env=env,stdout=output,stderr=error)
    record={'command':command,'exit':run.returncode,'report':str(report),'log':str(log)}
    if run.returncode not in (0,100):return 'NOTRUN',dict(record,reason='build/runner exit '+str(run.returncode))
    try:
        parsed=read_jsonl(report)
        if set(parsed.results)!={expected}:raise ValueError('named witness did not execute exactly once')
        if run.returncode==0 and parsed.failed:raise ValueError('green exit disagrees with failed report')
        if run.returncode==100 and parsed.failed!={expected}:raise ValueError('failure is not the named witness')
    except (OSError,ValueError) as error:return 'NOTRUN',dict(record,reason=str(error))
    return ('GREEN' if run.returncode==0 else 'CAUGHT'),record

def main(argv=None):
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--family',choices=('text','i18n'))
    parser.add_argument('--name',action='append')
    parser.add_argument('--list',action='store_true')
    parser.add_argument('--report-dir',type=Path)
    args=parser.parse_args(argv)
    selected=[pin for pin in pins(args.family) if not args.name or pin['name'] in args.name]
    if not selected:raise ValueError('empty mutation selection')
    if args.name and set(args.name)!={pin['name'] for pin in selected}:raise ValueError('unknown or mismatched mutant name')
    if args.list:print(json.dumps(selected,indent=2));return 0
    folder=args.report_dir or Path(os.environ.get('CARGO_TARGET_DIR',ROOT/'target'))/'mutation-spotcheck'/str(time.time_ns())
    folder.mkdir(parents=True,exist_ok=False);rows=[];code=0
    for pin in selected:
        case=folder/pin['name'];case.mkdir();row={'name':pin['name'],'test':pin['package']+'::'+pin['target']+' '+pin['test']}
        status,baseline=execute(ROOT,pin,case,'baseline');row['baseline']=baseline
        if status!='GREEN':row.update(verdict='NOTRUN',reason='baseline '+status);code=1
        else:
            source=ROOT/pin['source'];original=source.read_bytes();(case/'source-before').write_bytes(original)
            row['source_before_sha256']=hashlib.sha256(original).hexdigest()
            try:
                changed=replacement(original,pin)
                if source.read_bytes()!=original:raise ValueError('source changed before mutation')
                source.write_bytes(changed)
                status,result=execute(ROOT,pin,case,'mutant');row['mutant']=result
                row['verdict']='SURVIVED' if status=='GREEN' else status
                if row['verdict']!='CAUGHT':code=1
            except (OSError,ValueError) as error:row.update(verdict='NOTRUN',reason=str(error));code=1
            finally:
                source.write_bytes(original)
                row['source_after_sha256']=hashlib.sha256(source.read_bytes()).hexdigest()
                if row['source_after_sha256']!=row['source_before_sha256']:raise ValueError('exact source restoration failed')
        rows.append(row);(folder/'receipts.json').write_text(json.dumps(rows,indent=2)+'\n')
        print(row['verdict'],pin['name'],row.get('reason',''),flush=True)
        if row['verdict']=='NOTRUN':break
    return code

if __name__=='__main__':
    def interrupted(signum,frame):raise KeyboardInterrupt('mutation interrupted '+str(signum))
    signal.signal(signal.SIGTERM,interrupted)
    try:raise SystemExit(main())
    except (OSError,ValueError,KeyboardInterrupt) as error:
        print('NOTRUN',error,file=sys.stderr);raise SystemExit(1)
