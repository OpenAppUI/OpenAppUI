#!/usr/bin/env python3
"""The unsafe census: which macOS `unsafe` sites a test executes (unsafe-tests PLAN).

Three steps, rerunnable against a DEDICATED coverage target (never the shared
`target/`; it grows to ~30 GB, so hold the disk floor and delete it after
`export`):

  scripts/unsafe_census.py run    --target-dir DIR [-p PKG ..] [--per-test] [--marked-only] [-- <extra nextest args>]
      `cargo llvm-cov show-env` instrumentation (workspace crates only), dev
      opt-level 0, `cargo nextest run --workspace --no-fail-fast`. A runner
      wrapper writes ONE online-merged profile per test binary
      (`DIR/profraw/<binary>-%1m.profraw`) and execs `scripts/test_runner.sh`;
      the nextest listing lands in `DIR/nextest-list.json`. `-p` limits the
      build to packages (default `--workspace`). `--per-test` writes one
      profile per TEST (`<binary>@<test>`) instead, so `report` can name the
      exact test fn; `--marked-only` runs just the tests the tree's
      TESTED-BY markers name (with `--per-test`: the marker proof, a few
      hundred processes instead of the whole suite). The gate-only native
      targets (`native_window_macos`, `native_lifecycle`) need a GUI session:
      pass `-- --ignore-default-filter` to include them.
  scripts/unsafe_census.py export --target-dir DIR --out COV
      One lcov per test binary, restricted to the files that hold sites, plus
      `COV/binaries.json` (binary file name -> nextest binary-id). Afterwards
      DIR can go.
  scripts/unsafe_census.py report --cov COV [--write CENSUS.md] [--check-markers]
      Join every site with the coverage; `--write` renders CENSUS.md.
      `--check-markers` is the coverage proof behind the marker gate
      (tests/misc_6/conf_unsafe_every_macos_site_names_its_test.rs): every
      `// TESTED-BY: <binary-id>::<test>` marker's binary — its very test,
      after a `--per-test` run — must execute its site; exit 1 with file:line
      otherwise. A site in an objc2 class-macro
      body has no coverage mapping (llvm-cov maps the body to the macro call)
      and is listed as unverifiable, not failed.

Sites are the marker gate's: every `unsafe { }`, non-empty `unsafe impl`
outside an objc2 class macro, and bodied `unsafe fn` in the `src/` of
`openapp` and its workspace dependency closure. "Not on macOS": a `#[cfg]` on
the statement, the enclosing items, the file or its `mod` / `#[path]`
declaration chain is false for macOS (features and `test` are unknown).
The public door per site is a static, name-based caller walk (six hops) — it
names the entry a test drives, not a proof that every path goes through it.
"""
import argparse
import bisect
import collections
import json
import os
import re
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TESTED_BY = 'TESTED-BY:'
UNTESTABLE = 'UNTESTABLE-ON-MACOS:'

# ── shipping crates ─────────────────────────────────────────────────────────


def deps(crate):
    """Workspace crates in a manifest's [dependencies] / [target.*.dependencies]."""
    out, on = set(), False
    for line in open(os.path.join(ROOT, 'crates', crate, 'Cargo.toml')):
        s = line.strip()
        if s.startswith('['):
            on = s == '[dependencies]' or (s.startswith('[target') and s.endswith('.dependencies]'))
            continue
        m = re.match(r'(openapp[a-z0-9-]*)\s*=', s)
        if on and m and os.path.isdir(os.path.join(ROOT, 'crates', m.group(1))):
            out.add(m.group(1))
    return out


def shipping_crates():
    done, todo = set(), ['openapp']
    while todo:
        c = todo.pop()
        if c not in done:
            done.add(c)
            todo += list(deps(c))
    return sorted(done)


def rs_files(base):
    out = []
    for d, _, fs in os.walk(base):
        out += [os.path.join(d, f) for f in sorted(fs) if f.endswith('.rs')]
    return sorted(out)

# ── lexing ──────────────────────────────────────────────────────────────────


def lex(src):
    """(code view with comments + literals blanked, literal-keeping view with
    comments blanked, [(start, end, text) of plain `//` comments])."""
    code, text = list(src), list(src)
    comments = []
    i, n = 0, len(src)

    def blank(view, a, z):
        for k in range(a, z):
            if view[k] != '\n':
                view[k] = ' '
    while i < n:
        if src.startswith('//', i):
            j = src.find('\n', i)
            j = n if j < 0 else j
            body = src[i + 2:j]
            if not body.startswith(('/', '!')) or body.startswith('//'):
                comments.append((i, j, body))
            blank(code, i, j)
            blank(text, i, j)
            i = j
        elif src.startswith('/*', i):
            d, j = 1, i + 2
            while j < n and d:
                if src.startswith('/*', j):
                    d += 1
                    j += 2
                elif src.startswith('*/', j):
                    d -= 1
                    j += 2
                else:
                    j += 1
            blank(code, i, j)
            blank(text, i, j)
            i = j
        elif re.match(r'[bc]?r(#*)"', src[i:i + 20]) and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == '_')):
            m = re.match(r'[bc]?r(#*)"', src[i:])
            h = m.group(1)
            end = src.find('"' + h, i + m.end())
            end = n if end < 0 else end + 1 + len(h)
            blank(code, i, end)
            i = end
        elif src[i] == '"':
            j = i + 1
            while j < n and src[j] != '"':
                j += 2 if src[j] == '\\' else 1
            blank(code, i, j + 1)
            i = j + 1
        elif src[i] == "'":
            m = re.match(r"'(\\.[^']*|[^'\\])'", src[i:])
            if m:
                blank(code, i, i + m.end())
                i += m.end()
            else:
                i += 1
        else:
            i += 1
    return ''.join(code), ''.join(text), comments


def closer(code, open_at):
    o = code[open_at]
    c = {'(': ')', '{': '}', '[': ']'}[o]
    d = 0
    for j in range(open_at, len(code)):
        if code[j] == o:
            d += 1
        elif code[j] == c:
            d -= 1
            if d == 0:
                return j
    return len(code) - 1


def is_ident(ch):
    return ch.isalnum() or ch == '_'


def class_spans(code):
    return [(m.start(), closer(code, m.end() - 1)) for m in re.finditer(r'\b(define_class|declare_class)!\s*([({\[])', code)]


def statement_start(code, at):
    """The SAFETY gate's statement rule (conf_unsafe_every_block_has_a_safety_note.rs)."""
    depth, opener = 0, None
    for i in range(at - 1, -1, -1):
        ch = code[i]
        if ch in ')]}':
            depth += 1
        elif ch in '([{':
            if depth:
                depth -= 1
            else:
                opener = i
                break
    if opener is not None and code[opener] in '([':
        return statement_start(code, opener)
    floor = 0 if opener is None else opener + 1
    depth, start = 0, floor
    for i in range(at - 1, floor - 1, -1):
        ch = code[i]
        if ch == '}' and depth == 0:
            start = i + 1
            break
        if ch in ')]}':
            depth += 1
        elif ch in '([{':
            depth -= 1
        elif ch in ';,' and depth == 0:
            start = i + 1
            break
    return start + len(code[start:at]) - len(code[start:at].lstrip())


def header_start(code, at):
    return max(code.rfind(';', 0, at), code.rfind('}', 0, at), code.rfind('{', 0, at)) + 1


def enclosing_braces(code, at):
    depth, out = 0, []
    for i in range(at - 1, -1, -1):
        ch = code[i]
        if ch in ')]}':
            depth += 1
        elif ch in '([{':
            if depth:
                depth -= 1
            elif ch == '{':
                out.append(i)
    return out


def cfgs_in(code, text, a, z, inner=False):
    """`#[cfg(..)]` (or `#![cfg(..)]`) predicates opening in code[a:z]."""
    opener = '#![' if inner else '#['
    out, frm = [], a
    while True:
        at = code.find(opener, frm, z)
        if at < 0:
            return out
        end = closer(code, at + len(opener) - 1)
        frm = at + len(opener)
        attr = text[at:end + 1]
        m = re.match(r'#!?\[\s*cfg\s*\((.*)\)\s*\]$', attr, re.S)
        if m:
            out.append(' '.join(m.group(1).split()))

# ── sites ───────────────────────────────────────────────────────────────────


def unsafe_fns(code):
    out = []
    for m in re.finditer(r'\bunsafe\b', code):
        rest_at = m.end() + len(code[m.end():]) - len(code[m.end():].lstrip())
        if not re.match(r'fn\b', code[rest_at:]):
            continue
        depth = 0
        for i in range(rest_at, len(code)):
            ch = code[i]
            if ch in '([':
                depth += 1
            elif ch in ')]':
                depth -= 1
            elif ch in '{;' and depth == 0:
                if ch == '{':
                    out.append(m.start())
                break
    return out


FN = re.compile(r'\bfn\s+([A-Za-z_][A-Za-z0-9_]*)')


def file_sites(path):
    src = open(path, encoding='utf-8').read()
    code, text, comments = lex(src)
    nl = [i for i, ch in enumerate(src) if ch == '\n']
    line_of = lambda p: bisect.bisect_left(nl, p)          # 0-based
    lines = code.split('\n')
    comment_lines = {line_of(a) for a, _, _ in comments}
    markers = []
    for a, _, body in comments:
        said = body.strip()
        if said.startswith(TESTED_BY):
            markers.append((a, line_of(a), 'tested', said[len(TESTED_BY):].strip()))
        elif said.startswith(UNTESTABLE):
            markers.append((a, line_of(a), 'untestable', said[len(UNTESTABLE):].strip()))
    file_cfgs = cfgs_in(code, text, 0, len(code), inner=True)
    spans = class_spans(code)
    found = []
    for m in re.finditer(r'\bunsafe\b', code):
        p = m.start()
        before = code[:p].rstrip()
        if before.endswith(('#[', '#![')):
            continue
        rest = code[m.end():].lstrip()
        rest_at = len(code) - len(rest)
        if rest.startswith('{'):
            found.append((p, 'block', (rest_at, closer(code, rest_at))))
        elif re.match(r'impl\b', rest):
            if any(a <= p < z for a, z in spans):
                continue
            o = code.find('{', rest_at)
            if o < 0 or code[o + 1:closer(code, o)].strip() == '':
                continue        # an empty `unsafe impl Send/Sync` declares
            found.append((p, 'impl', (o, closer(code, o))))
    for p in unsafe_fns(code):
        o = code.find('{', p)
        found.append((p, 'fn', (o, closer(code, o))))
    out = []
    for p, kind, body in sorted(found):
        start = statement_start(code, p)
        cfgs = list(file_cfgs)
        fn_name = None
        for o in reversed(enclosing_braces(code, p)):
            hs = header_start(code, o)
            cfgs += cfgs_in(code, text, hs, o)
            fm = FN.search(code[hs:o])
            if fm:
                fn_name = fm.group(1)
        cfgs += cfgs_in(code, text, start, p)
        if kind == 'fn':
            fm = FN.search(code[p:body[0]])
            fn_name = fm.group(1) if fm else fn_name
        above, line = set(), line_of(start)
        while line > 0:
            line -= 1
            t = lines[line].strip()
            if t == '' and line in comment_lines:
                above.add(line)
            elif not t.startswith('#['):
                break
        mine = [(ln + 1, k, v) for a, ln, k, v in markers if start <= a < p or ln in above]
        out.append({
            'line': line_of(p) + 1, 'kind': kind, 'span': [line_of(body[0]) + 1, line_of(body[1]) + 1],
            'fn': fn_name, 'cfgs': cfgs, 'markers': mine, 'at': p,
        })
    return out

# ── cfg chain through `mod` / `#[path]` declarations ────────────────────────


def mod_decl_cfgs(parent, name):
    code, text, _ = lex(open(parent, encoding='utf-8').read())
    for m in re.finditer(r'\bmod\s+' + re.escape(name) + r'\s*;', code):
        return cfgs_in(code, text, header_start(code, m.start()), m.end())
    return []


_path_decls = {}


def path_decls(src_dir):
    if src_dir not in _path_decls:
        out = []
        for f in rs_files(src_dir):
            code, text, _ = lex(open(f, encoding='utf-8').read())
            for m in re.finditer(r'#\[\s*path\b', code):
                end = closer(code, m.start() + 1)
                lit = re.search(r'"([^"]+)"', text[m.start():end])
                semi = code.find(';', end)
                if not lit or semi < 0:
                    continue
                d = os.path.dirname(f)
                stem = os.path.join(d, os.path.basename(f)[:-3])
                for cand in (os.path.join(d, lit.group(1)), os.path.join(stem, lit.group(1))):
                    if os.path.isfile(cand):
                        out.append((os.path.realpath(cand), f, cfgs_in(code, text, header_start(code, m.start()), semi)))
                        break
        _path_decls[src_dir] = out
    return _path_decls[src_dir]


_chain = {}


def module_cfgs(path):
    key = os.path.realpath(path)
    if key in _chain:
        return _chain[key]
    src_dir = key[:key.index('/src/') + 4]
    out = []
    hit = next((p for p in path_decls(src_dir) if p[0] == key), None)
    if hit:
        out = hit[2] + module_cfgs(hit[1])
    else:
        d, f = os.path.split(key)
        if not (f in ('lib.rs', 'main.rs') and d.endswith('/src')):
            name, pd = (os.path.basename(d), os.path.dirname(d)) if f == 'mod.rs' else (f[:-3], d)
            for parent in (os.path.join(pd, 'mod.rs'), pd + '.rs', os.path.join(pd, 'lib.rs'), os.path.join(pd, 'main.rs')):
                if os.path.isfile(parent):
                    out = mod_decl_cfgs(parent, name) + module_cfgs(parent)
                    break
    _chain[key] = out
    return out


def split_args(s):
    out, depth, cur = [], 0, ''
    for ch in s:
        if ch == ',' and depth == 0:
            out.append(cur.strip())
            cur = ''
            continue
        depth += ch == '('
        depth -= ch == ')'
        cur += ch
    if cur.strip():
        out.append(cur.strip())
    return out


def macos(pred):
    """Three-valued: True / False on macOS, None when it depends on features or `test`."""
    p = pred.strip()
    m = re.match(r'(all|any|not)\s*\((.*)\)$', p, re.S)
    if m:
        args = [macos(a) for a in split_args(m.group(2))]
        if m.group(1) == 'not':
            return None if args[0] is None else not args[0]
        if m.group(1) == 'all':
            return False if False in args else (None if None in args else True)
        return True if True in args else (None if None in args else False)
    m = re.match(r'(\w+)\s*=\s*"([^"]*)"$', p)
    if m:
        k, v = m.groups()
        return {'target_os': v == 'macos', 'target_family': v == 'unix', 'target_vendor': v == 'apple'}.get(k)
    return {'unix': True, 'windows': False}.get(p)


def sites():
    out = []
    for crate in shipping_crates():
        for f in rs_files(os.path.join(ROOT, 'crates', crate, 'src')):
            chain = module_cfgs(f)
            for s in file_sites(f):
                s['file'] = os.path.relpath(f, ROOT)
                s['crate'] = crate
                s['all_cfgs'] = s['cfgs'] + chain
                s['on_macos'] = False not in [macos(c) for c in s['all_cfgs']]
                out.append(s)
    return out

# ── public doors (static caller walk) ───────────────────────────────────────


_files = {}


def load(path):
    if path not in _files:
        src = open(path, encoding='utf-8').read()
        code, _, _ = lex(src)
        _files[path] = (src, code)
    return _files[path]


FN_DEF = re.compile(r'\b(pub(?:\([^)]*\))?\s+)?(?:const\s+|async\s+|unsafe\s+|extern\s+"?[^"\s]*"?\s+)*fn\s+([A-Za-z_]\w*)')
IMPL = re.compile(r'\bimpl\b(?:\s*<[^{]*?>)?\s+(?:(?P<trait>[\w:<>, ]+?)\s+for\s+)?(?P<ty>[\w:]+)')
COMMON = {'new', 'default', 'from', 'into', 'drop', 'get', 'set', 'len', 'clone', 'build', 'install', 'apply', 'run',
          'next', 'call', 'open', 'close', 'remove', 'insert', 'update', 'load', 'read', 'write', 'show', 'hide', 'init',
          'start', 'stop', 'handle', 'post', 'fmt', 'eq', 'hash', 'as_ref'}


def describe(path, at):
    """(fn name, is pub, impl type, trait) of the fn enclosing byte `at`."""
    _, code = load(path)
    name = pub = ty = trait = None
    for o in reversed(enclosing_braces(code, at)):
        header = code[header_start(code, o):o].strip()
        m = FN_DEF.search(header)
        if m:
            name, pub = m.group(2), bool(m.group(1)) and m.group(1).strip() == 'pub'
        im = IMPL.search(header)
        if im and header.startswith(('impl', 'unsafe impl')):
            ty, trait = im.group('ty').split('::')[-1], (im.group('trait') or '').strip() or None
    return name, pub, ty, trait


def callers(crate, name, ty=None):
    if ty and name in COMMON:
        pat = re.compile(r'(?<![\w])(?:' + re.escape(ty) + r'|Self)\s*::\s*' + re.escape(name) + r'\s*(?:::<[^>]*>)?\s*\(')
    else:
        pat = re.compile(r'(?<![\w])' + re.escape(name) + r'(?![\w])')
    out = []
    for f in rs_files(os.path.join(ROOT, 'crates', crate, 'src')):
        _, code = load(f)
        for m in pat.finditer(code):
            if re.search(r'fn\s*$', code[max(0, m.start() - 8):m.start()]):
                continue
            line_start = code.rfind('\n', 0, m.start()) + 1
            if code[line_start:m.start()].lstrip().startswith(('use ', 'pub use ', 'pub(crate) use ')):
                continue
            if ty:
                is_self = code[m.start():m.start() + 4] == 'Self'
                q = None if is_self else re.search(r'(\w+)\s*::\s*$', code[max(0, m.start() - 80):m.start()])
                qual = 'Self' if is_self else (q.group(1) if q else None)
                if qual == 'Self' and describe(f, m.start())[2] != ty:
                    continue
                if qual and qual != 'Self' and qual[0].isupper() and qual != ty:
                    continue
            out.append((f, m.start()))
    return out


def label(name, ty, trait):
    if trait:
        return f'{trait} for {ty}' + (f'::{name}' if name else '')
    if ty:
        return f'{ty}::{name}'
    return name or '(module level)'


def special(path, at):
    _, code = load(path)
    for a, z in class_spans(code):
        if a <= at <= z:
            cls = re.search(r'\bstruct\s+([A-Za-z_]\w*)', code[a:z])
            return f"objc callback {cls.group(1) if cls else '?'}::{describe(path, at)[0] or '(class body)'} (AppKit calls it)"
    src, _ = load(path)
    for o in enclosing_braces(code, at):
        hs = header_start(code, o)
        if re.search(r'\bmod\s+\w*tests?\b', code[hs:o]) or 'cfg(test)' in src[max(0, hs - 80):o]:
            return f'in-crate unit test {describe(path, at)[0]}'
    return None


def door(path, at, crate, hops=0, seen=frozenset()):
    sp = special(path, at)
    if sp:
        return sp if sp.startswith('objc') else sp + ' (private)'
    name, pub, ty, trait = describe(path, at)
    here = label(name, ty, trait)
    if name is None or pub or trait or hops >= 6:
        return here + ('' if (pub or trait) else (' (private)' if name else ''))
    if name in seen:
        return here + ' (private)'
    for f, p in callers(crate, name, ty)[:40]:
        if describe(f, p)[0] == name:
            continue
        up = door(f, p, crate, hops + 1, seen | {name})
        if '(private' not in up:
            return f'{up} → {here}'
    return here + ' (private, no in-crate pub caller found)'

# ── run / export ────────────────────────────────────────────────────────────


def host_triple():
    out = subprocess.run(['rustc', '-vV'], capture_output=True, text=True, check=True).stdout
    return next(l.split(': ', 1)[1] for l in out.splitlines() if l.startswith('host: '))


def llvm_tools():
    sysroot = subprocess.run(['rustc', '--print', 'sysroot'], capture_output=True, text=True, check=True).stdout.strip()
    return os.path.join(sysroot, 'lib', 'rustlib', host_triple(), 'bin')


def cmd_run(args):
    target = os.path.abspath(args.target_dir)
    if os.path.realpath(target).startswith(os.path.realpath(os.path.join(ROOT, 'target'))):
        sys.exit('unsafe_census: use a DEDICATED target dir, not the shared target/')
    os.makedirs(os.path.join(target, 'profraw'), exist_ok=True)
    # show-env reads the target dir from CARGO_TARGET_DIR (else .cargo/config's
    # shared one).
    env = dict(os.environ, CARGO_TARGET_DIR=target)
    shown = subprocess.run(['cargo', 'llvm-cov', 'show-env', '--sh'], cwd=ROOT, env=env, capture_output=True, text=True, check=True).stdout
    for line in shown.splitlines():
        m = re.match(r"export (\w+)=(?:'(.*)'|(.*))$", line)
        if m:
            env[m.group(1)] = m.group(2) if m.group(2) is not None else m.group(3)
    if os.path.realpath(env.get('CARGO_LLVM_COV_TARGET_DIR', '')) != os.path.realpath(target) or 'RUSTC_WRAPPER' not in env:
        sys.exit(f"unsafe_census: llvm-cov show-env did not adopt {target}")
    runner = os.path.join(target, 'census-runner.sh')
    # nextest runs `<binary> --exact <test name> ..` for each test: the first
    # argument after the binary that is no flag names the test.
    per = '@${test}' if args.per_test else ''
    with open(runner, 'w') as f:
        f.write('#!/bin/sh\n# One online-merged profile per test binary (or per test), then the house runner.\n'
                'test=; for a in "$@"; do case "$a" in "$1"|-*) ;; *) test=$(printf %s "$a" | tr "/" "_"); break ;; esac; done\n'
                'case " $* " in *" --list "*) test=__list ;; esac\n'
                f'LLVM_PROFILE_FILE="{target}/profraw/$(basename "$1"){per}-%1m.profraw"; export LLVM_PROFILE_FILE\n'
                f'exec "{ROOT}/scripts/test_runner.sh" "$@"\n')
    os.chmod(runner, 0o755)
    triple = host_triple().upper().replace('-', '_')
    env.update({'CARGO_TARGET_DIR': target, 'CARGO_PROFILE_DEV_OPT_LEVEL': '0', f'CARGO_TARGET_{triple}_RUNNER': runner})
    scope = [a for p in args.package for a in ('-p', p)] or ['--workspace']
    extra = list(args.extra)
    if args.marked_only:
        extra += ['-E', marked_filter()]
    listing = subprocess.run(['cargo', 'nextest', 'list'] + scope + ['--message-format', 'json'] + extra,
                             cwd=ROOT, env=env, capture_output=True, text=True)
    if listing.returncode:
        sys.exit(listing.stderr[-2000:])
    open(os.path.join(target, 'nextest-list.json'), 'w').write(listing.stdout)
    return subprocess.run(['cargo', 'nextest', 'run'] + scope + ['--no-fail-fast'] + extra, cwd=ROOT, env=env).returncode


def marked_filter():
    """A nextest filterset selecting every test a TESTED-BY marker names."""
    terms = set()
    for s in sites():
        for _, kind, value in s['markers']:
            if kind != 'tested' or not s['on_macos']:
                continue
            parts = value.split('::')
            name = parts[-1]
            terms.add(f'(package(={parts[0]}) & test(/(^|::){re.escape(name)}$/))')
    return ' | '.join(sorted(terms)) or 'none()'


def test_matches(spec, covered, binary_ids):
    """Whether a covered `<binary-id>::<test>` (per-test) or `<binary-id>` (per-binary) is the marker's."""
    want = marker_binary(spec, binary_ids)
    if covered == want:
        return True             # a per-binary profile: binary granularity
    if not covered.startswith(want + '::'):
        return False
    test = covered[len(want) + 2:].split('::')
    named = spec[len(want) + 2:].split('::')
    return test[-1] == named[-1] and (len(named) == 1 or test == named)


def cmd_export(args):
    target = os.path.abspath(args.target_dir)
    os.makedirs(args.out, exist_ok=True)
    tools = llvm_tools()
    files = sorted({os.path.join(ROOT, s['file']) for s in sites()})
    listing = json.load(open(os.path.join(target, 'nextest-list.json')))
    bins = {os.path.basename(b['binary-path']): (b['binary-id'], b['binary-path']) for b in listing['rust-suites'].values()}
    groups = collections.defaultdict(list)
    for f in os.listdir(os.path.join(target, 'profraw')):
        if f.endswith('.profraw'):
            groups[f.rsplit('-', 1)[0]].append(os.path.join(target, 'profraw', f))

    def one(item):
        name, raws = item
        binary, _, test = name.partition('@')
        if test == '__list':
            return None         # nextest listing the binary's tests: none ran
        if binary not in bins:
            return f'{name}: not a listed test binary ({len(raws)} profile file(s) skipped)'
        prof = os.path.join(args.out, name + '.profdata')
        r = subprocess.run([f'{tools}/llvm-profdata', 'merge', '-sparse', '-o', prof] + raws, capture_output=True, text=True)
        if r.returncode:
            return f'{name}: merge failed: {r.stderr.strip()[:200]}'
        with open(os.path.join(args.out, name + '.lcov'), 'w') as lcov:
            r = subprocess.run([f'{tools}/llvm-cov', 'export', '-format=lcov', f'-instr-profile={prof}', bins[binary][1]] + files,
                               stdout=lcov, stderr=subprocess.PIPE, text=True)
        os.remove(prof)
        return None if r.returncode == 0 else f'{name}: export failed: {r.stderr.strip()[:200]}'
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        problems = [p for p in pool.map(one, sorted(groups.items())) if p]
    # Merge: several `run`s (different packages / filters) can feed one COV dir.
    known_path = os.path.join(args.out, 'binaries.json')
    known = json.load(open(known_path)) if os.path.isfile(known_path) else {}
    known.update({k: v[0] for k, v in bins.items()})
    json.dump(known, open(known_path, 'w'), indent=0)
    for p in problems:
        print(p, file=sys.stderr)
    print(f'{len(groups)} binaries with profiles, {len(problems)} problem(s); {target} can be deleted now', file=sys.stderr)
    return 0

# ── report ──────────────────────────────────────────────────────────────────


def join(cov_dir):
    bins = json.load(open(os.path.join(cov_dir, 'binaries.json')))
    covered, mapped = collections.defaultdict(set), set()
    for f in os.listdir(cov_dir):
        if not f.endswith('.lcov'):
            continue
        binary, _, test = f[:-5].partition('@')
        bid, cur = bins.get(binary, binary), None
        if test:
            bid = f'{bid}::{test}'      # a --per-test profile
        for line in open(os.path.join(cov_dir, f)):
            if line.startswith('SF:'):
                cur = os.path.relpath(line[3:].strip(), ROOT)
            elif line.startswith('DA:') and cur:
                ln, cnt = line[3:].split(',')[:2]
                mapped.add((cur, int(ln)))
                if int(cnt) > 0:
                    covered[(cur, int(ln))].add(bid)
    out = sites()
    for s in out:
        lines = range(s['line'], s['span'][1] + 1)
        hit = set().union(*(covered.get((s['file'], l), set()) for l in lines))
        if not s['on_macos']:
            s['status'] = 'not on macOS'
        elif hit:
            s['status'] = 'executed'
        elif any((s['file'], l) in mapped for l in lines):
            s['status'] = 'not executed'
        else:
            s['status'] = 'unmeasured (objc class-macro body)'
        s['tests'] = sorted(hit)
        s['door'] = door(os.path.join(ROOT, s['file']), s['at'], s['crate'])
    return out, set(bins.values())


def marker_binary(spec, binary_ids):
    """The nextest binary-id a TESTED-BY names: `<package>::<target>` when that is a binary, else `<package>`."""
    parts = spec.split('::')
    return f'{parts[0]}::{parts[1]}' if len(parts) >= 3 and f'{parts[0]}::{parts[1]}' in binary_ids else parts[0]


def check_markers(rows, binary_ids):
    failures, unverifiable = [], []
    for s in rows:
        for line, kind, value in s['markers']:
            if kind != 'tested' or not s['on_macos']:
                continue
            want = marker_binary(value, binary_ids)
            where = f"{s['file']}:{line}"
            if s['status'].startswith('unmeasured'):
                unverifiable.append(f'{where}: `{value}` (class-macro body: no coverage mapping)')
            elif not any(test_matches(value, t, binary_ids) for t in s['tests']):
                ran = ', '.join(s['tests'][:3]) or 'no binary'
                failures.append(f"{where}: `{TESTED_BY} {value}` never executes the `unsafe` {s['kind']} at line {s['line']} (in `{want}`; {ran} does)")
    for u in unverifiable:
        print('unverifiable: ' + u)
    for f in failures:
        print(f)
    print(f'{len(failures)} TESTED-BY marker(s) whose binary does not execute the site', file=sys.stderr)
    return 1 if failures else 0


SUBSYSTEMS = [
    ('macos/notification', 'Notifications (UNUserNotificationCenter)'),
    ('macos/tray', 'Tray / status item'), ('src/tray.rs', 'Tray / status item'),
    ('menu_realize', 'Native menus (NSMenu)'), ('menu_action_helper', 'Native menus (NSMenu)'),
    ('macos/context_menu', 'Native menus (NSMenu)'),
    ('macos/print', 'Printing (NSPrintOperation)'),
    ('macos/clipboard', 'Clipboard (NSPasteboard)'),
    ('macos/dialog', 'File dialogs (NSOpenPanel / NSSavePanel)'),
    ('macos/filesystem', 'File system (NSWorkspace / NSURL)'), ('macos/volume_info', 'File system (NSWorkspace / NSURL)'),
    ('macos/mime', 'File system (NSWorkspace / NSURL)'),
    ('macos/hotkey_monitor', 'Global hotkeys (NSEvent monitors)'),
    ('macos/locale', 'Locale observer'),
    ('macos/power', 'Power / sleep observer'),
    ('single_instance', 'Single instance (distributed notifications)'),
    ('url_apple_event', 'URL / open-document Apple events'), ('open_documents_apple_event', 'URL / open-document Apple events'),
    ('macos/url', 'URL / open-document Apple events'),
    ('macos/accessibility', 'System accessibility & appearance observers'), ('macos/appearance', 'System accessibility & appearance observers'),
    ('spellcheck', 'Spellcheck (NSSpellChecker)'),
    ('openapp-platform/src/app.rs', 'Window & event loop (winit / AppKit)'), ('window_owner', 'Window & event loop (winit / AppKit)'),
    ('pointer', 'Window & event loop (winit / AppKit)'),
    ('metal', 'Metal / Skia GPU painter'), ('openapp-paint/src/skia', 'Metal / Skia GPU painter'), ('openapp-paint/src/vulkan', 'Vulkan device selection'),
    ('adapter_handle', 'AccessKit adapter'), ('openapp-widget/src/app.rs', 'AccessKit adapter'),
    ('gap_buffer', 'Text gap buffer'),
    ('test_env', 'Test environment helpers (trace)'),
]


def subsystem(f):
    for key, name in SUBSYSTEMS:
        if key in f:
            return name
    head, tail = f.split('/src/', 1)
    return head.replace('crates/', '') + ' · ' + tail


def render(rows, method):
    out = []
    p = out.append
    loc = lambda s: f"`{s['file'].replace('crates/', '')}:{s['line']}`"
    marker = lambda s: '; '.join(('TESTED-BY ' if k == 'tested' else 'UNTESTABLE: ') + v for _, k, v in s['markers']) or '—'
    counts = collections.Counter(s['status'] for s in rows)
    p('# Unsafe census — which macOS `unsafe` sites a test executes\n')
    p('Generated by `scripts/unsafe_census.py report --write` (see its docstring to rerun).\n')
    p('## How it was measured\n')
    out += [f'- {m}' for m in method]
    p('\n## Counts\n')
    p('| Status | Sites |\n|---|---:|')
    for k in ['executed', 'not executed', 'unmeasured (objc class-macro body)', 'not on macOS']:
        p(f'| {k} | {counts.get(k, 0)} |')
    p(f'| **total** | **{len(rows)}** |\n')
    by_crate = collections.defaultdict(collections.Counter)
    for s in rows:
        by_crate[s['crate']][s['status']] += 1
    p('| Crate | executed | not executed | unmeasured | not on macOS |\n|---|---:|---:|---:|---:|')
    for c in sorted(by_crate):
        k = by_crate[c]
        p(f"| {c} | {k['executed']} | {k['not executed']} | {k['unmeasured (objc class-macro body)']} | {k['not on macOS']} |")
    groups = collections.defaultdict(list)
    for s in rows:
        if s['status'].startswith(('not executed', 'unmeasured')):
            groups[subsystem(s['file'])].append(s)
    p('\n## Not executed on macOS, by subsystem\n')
    p('Not executed: compiled into the macOS test binaries (it has coverage regions) and no test reaches it. '
      'Unmeasured: inside an objc2 `define_class!` / `declare_class!` body, which llvm-cov maps to the macro call site — '
      'a test proves these by an observable effect, not by coverage.\n')
    if groups:
        p('| Subsystem | Not executed | Unmeasured |\n|---|---:|---:|')
        for g, rs in sorted(groups.items(), key=lambda kv: -len(kv[1])):
            p(f"| {g} | {sum(r['status'] == 'not executed' for r in rs)} | {sum(r['status'].startswith('unmeasured') for r in rs)} |")
        for g, rs in sorted(groups.items(), key=lambda kv: -len(kv[1])):
            p(f'\n### {g} ({len(rs)})\n')
            p('| Site | Kind | Public door | Marker |\n|---|---|---|---|')
            for r in sorted(rs, key=lambda r: (r['file'], r['line'])):
                p(f"| {loc(r)} | {r['kind']} | {r['door']} | {marker(r)} |")
    else:
        p('None.')
    p('\n## Every site\n')
    p('| Site | Crate | Kind | Status | Covering test binaries | Marker | Public door |\n|---|---|---|---|---|---|---|')
    for s in sorted(rows, key=lambda s: (s['file'], s['line'])):
        st = s['status']
        tests = ', '.join(f'`{t}`' for t in s['tests'][:3]) + (f" (+{len(s['tests']) - 3})" if len(s['tests']) > 3 else '') if s['tests'] else ('none' if st == 'not executed' else '—')
        if st == 'not on macOS':
            cfg = next((c for c in s['all_cfgs'] if macos(c) is False), None)
            st = f'not on macOS (`{cfg}`)' if cfg else st
        p(f"| {loc(s)} | {s['crate']} | {s['kind']} | {st} | {tests} | {marker(s)} | {s['door']} |")
    return '\n'.join(out) + '\n'


def cmd_report(args):
    rows, binary_ids = join(args.cov)
    if args.write:
        method = json.load(open(args.method))['method'] if args.method else []
        open(args.write, 'w').write(render(rows, method))
    counts = collections.Counter(s['status'] for s in rows)
    print(', '.join(f'{k} {v}' for k, v in sorted(counts.items())), file=sys.stderr)
    return check_markers(rows, binary_ids) if args.check_markers else 0


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest='cmd', required=True)
    r = sub.add_parser('run')
    r.add_argument('--target-dir', required=True)
    r.add_argument('-p', '--package', action='append', default=[])
    r.add_argument('--per-test', action='store_true')
    r.add_argument('--marked-only', action='store_true')
    r.add_argument('extra', nargs='*', help='extra `cargo nextest` arguments (after --)')
    e = sub.add_parser('export')
    e.add_argument('--target-dir', required=True)
    e.add_argument('--out', required=True)
    e.add_argument('--jobs', type=int, default=4)
    rep = sub.add_parser('report')
    rep.add_argument('--cov', required=True)
    rep.add_argument('--write')
    rep.add_argument('--method', help='JSON file {"method": [bullet, ..]} for the "How it was measured" section')
    rep.add_argument('--check-markers', action='store_true')
    args = ap.parse_args()
    if shutil.which('cargo') is None:
        sys.exit('unsafe_census: cargo not on PATH')
    return {'run': cmd_run, 'export': cmd_export, 'report': cmd_report}[args.cmd](args)


if __name__ == '__main__':
    sys.exit(main())
