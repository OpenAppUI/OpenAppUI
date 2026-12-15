#!/usr/bin/env python3
"""One validated command/blocking/world roster for staff, CI, hooks and audits."""
import json
import os
from pathlib import Path
import shlex
import sys
import tomllib

ROOT=Path(__file__).resolve().parent.parent

def load(root=ROOT):
    data=tomllib.loads((Path(root)/'scripts/legs.toml').read_text(encoding="utf-8"))
    if data.get('schema_version')!=1 or data.get('target_env')!='CARGO_TARGET_DIR':raise ValueError('invalid leg roster schema/target variable')
    rows=data.get('leg',[]);names=[]
    for row in rows:
        for field in ('name','command','world'):
            if not isinstance(row.get(field),str) or not row[field]:raise ValueError('leg requires '+field)
        if type(row.get('blocking')) is not bool or type(row.get('staff')) is not bool:raise ValueError('leg blocking/staff must be booleans')
        if not isinstance(row.get('ci_jobs'),list):raise ValueError('leg ci_jobs must be a list')
        names.append(row['name'])
    if not rows or len(names)!=len(set(names)):raise ValueError('empty or duplicate leg name')
    order=data.get('staff_order',[])
    if len(order)!=len(set(order)) or set(order)!={row['name'] for row in rows if row['staff']}:raise ValueError('staff_order must name every staff leg exactly once')
    return data

def table(root=ROOT):return {row['name']:row for row in load(root)['leg']}

def command(row,windows=False,python=None,target=None):
    python=python or ('python' if windows else 'python3')
    value=row['command'].replace('@PYTHON@',python)
    if '@TARGET@' in value:
        if target is None:raise ValueError('target required for this command')
        value=value.replace('@TARGET@',str(target))
    return value

def staff_rows(root=ROOT,include_final=True):
    data=load(root);by={row['name']:row for row in data['leg']}
    return [by[name] for name in data['staff_order'] if include_final or not by[name].get('staff_final')]

if __name__=='__main__':print(json.dumps(load(),indent=2))
