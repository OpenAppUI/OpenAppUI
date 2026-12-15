"""One known-red registry reader, nextest parser and fail-closed verdict.

Was: known_red_gate and devtools_gate carried separate parsers/verdicts,
and Linux/DevTools exceptions lived in separately maintained files.
"""
from collections import Counter
from dataclasses import dataclass
import json
from pathlib import Path
import re
import sys

REGISTRY = Path(__file__).resolve().parent / "known_red_tests.txt"
ANSI = re.compile(r"\x1b\[[0-9;?]*[ -/]*[@-~]")
RESULT_LINE = re.compile(r"^\s*(?P<status>[A-Z][A-Z0-9 _-]*?)\s+\[\s*[^\]]*\]\s+\(\s*\d+\s*/\s*\d+\s*\)\s+(?P<binary>\S+)\s+(?P<test>\S+)\s*$")
SUMMARY_LINE = re.compile(r"^\s*Summary\s+\[[^\]]*\]\s+(?P<total>\d+)\s+tests?\s+run:\s*(?P<passed>\d+)\s+passed(?:\s+\([^()\r\n]*\))?(?:\s*,\s*(?P<failed>\d+)\s+failed)?(?:\s*,\s*(?P<timed_out>\d+)\s+timed\s+out)?(?:\s*,\s*\d+\s+skipped)?\s*$")
# api-h1: the public-API heat cards (`api-h1`, …) close census reds too.
CARD = re.compile(r"\b(?:w\d+-\d+[a-z]?\d?|l(?:build|plat|svc|dev)-\d+[a-z]?|api-h\d+|api-residue)\b")

def host_sections(platform=None):
    """Default suite plus the existing Linux registry on a Linux host."""
    platform = sys.platform if platform is None else platform
    return ("default", "linux") if platform.startswith("linux") else ("default",)

def identity(value):
    words = value.split()
    if (len(words) != 2 or not re.fullmatch(r"[a-zA-Z0-9_-]+(?:::[a-zA-Z0-9_-]+)?", words[0])
            or any(character in value for character in "$*?[]")):
        raise ValueError(f"registry/report ID must be exact '<binary-id> <test>': {value!r}")
    return " ".join(words)

def registry(path=REGISTRY, sections=("default",)):
    worlds = {}; world = "default"; comments = []
    for number, raw in enumerate(Path(path).read_text(encoding="utf-8").splitlines(), 1):
        text = raw.strip()
        if not text:
            continue
        if text.startswith("#"):
            comments.append(text[1:].strip()); continue
        if text.startswith("["):
            if text not in ("[default]", "[linux]", "[devtools]"):
                raise ValueError(f"unsupported registry section at line {number}: {text}")
            world = text[1:-1]; comments = []; continue
        entry, _, inline = text.partition("#")
        key = identity(entry.strip())
        rows = worlds.setdefault(world, {})
        if key in rows:
            raise ValueError(f"duplicate registry ID in {world}: {key}")
        prose = "\n".join(comments + ([inline.strip()] if inline else []))
        cards = CARD.findall("\n".join(comments[-8:] + ([inline.strip()] if inline else [])))
        if not prose.strip() or not cards:
            raise ValueError(f"missing reason/card for registry ID: {key}")
        rows[key] = {"id": key, "reason": prose, "card": cards[-1] if cards else ""}
        # A contiguous block shares its preceding explanation and closer.
    result = {}
    for section in sections:
        for key, row in worlds.get(section, {}).items():
            if key in result:
                raise ValueError(f"registry ID repeated across selected worlds: {key}")
            result[key] = row
    return result

@dataclass(frozen=True)
class Report:
    results: dict
    failed: frozenset
    total: int
    complete_identities: bool

def _read_jsonl(path):
    suites = {}; started = set(); results = {}
    with Path(path).open(encoding="utf-8") as stream:
        for number, line in enumerate(stream, 1):
            event = json.loads(line)
            if not isinstance(event, dict):
                raise ValueError(f"report record is not an object on line {number}")
            kind, status = event.get("type"), event.get("event")
            if kind == "suite":
                meta = event["nextest"]
                binary = f'{meta["crate"]}::{meta["test_binary"]}'
                identity(f"{binary} fixture")
                if status == "started":
                    if binary in suites or type(event.get("test_count")) is not int or event["test_count"] < 0:
                        raise ValueError(f"duplicate/invalid suite start: {binary}")
                    suites[binary] = {"count": event["test_count"], "end": None,
                                      "canonical": meta["crate"] if meta.get("kind") in ("lib", "proc-macro") else binary}
                elif status in ("ok", "failed"):
                    if binary not in suites or suites[binary]["end"] is not None:
                        raise ValueError(f"unmatched/duplicate suite end: {binary}")
                    suites[binary]["end"] = event
                else:
                    raise ValueError(f"unsupported suite event on line {number}: {status}")
            elif kind == "test":
                raw = event["name"]
                if "$" not in raw:
                    raise ValueError(f"test lacks nextest binary identity: {raw}")
                binary, name = raw.split("$", 1)
                if binary not in suites or suites[binary]["end"] is not None:
                    raise ValueError(f"test outside an active suite: {binary} {name}")
                # Was: JSONL library target suffixes disagreed with human IDs.
                key = identity(f'{suites[binary]["canonical"]} {name}')
                if status == "started":
                    if key in started or key in results:
                        raise ValueError(f"duplicate test start/retry: {key}")
                    started.add(key)
                elif status in ("ok", "failed", "ignored"):
                    if key in results or (status != "ignored" and key not in started):
                        raise ValueError(f"unmatched/duplicate test result: {key}")
                    results[key] = status
                else:
                    raise ValueError(f"unsupported test event on line {number}: {status}")
            else:
                raise ValueError(f"unsupported report record on line {number}: {kind}")
    if not suites or not results:
        raise ValueError("empty test run")
    if started - results.keys():
        raise ValueError("report ends before all started tests finish")
    for binary, suite in suites.items():
        end = suite["end"]
        if end is None:
            raise ValueError(f"missing suite summary: {binary}")
        counts = {key: 0 for key in ("ok", "failed", "ignored")}
        for key, status in results.items():
            if key.split(" ", 1)[0] == suite["canonical"]:
                counts[status] += 1
        for field, status in (("passed", "ok"), ("failed", "failed"), ("ignored", "ignored")):
            if type(end.get(field)) is not int or end[field] != counts[status]:
                raise ValueError(f"summary/result mismatch for {binary}: {field}")
        if sum(counts.values()) != suite["count"]:
            raise ValueError(f"incomplete suite: {binary}")
        if (end["event"] == "failed") != bool(counts["failed"]):
            raise ValueError(f"inconsistent suite verdict: {binary}")
    return Report(results, frozenset(key for key, status in results.items() if status == "failed"), len(results), True)

def read_rostered_jsonl(path, roster):
    """Validate disjoint nextest suite parts against the independently frozen listing.

    Concurrent worker case lifetimes can span successive suite summaries;
    starts and terminals are therefore matched globally by frozen case identity.
    Enrollment proves identities and ignored state, never permission to fail.
    Every selected case still needs exactly one start and terminal verdict.
    """
    frozen=json.loads(Path(roster).read_text()) if isinstance(roster,(str,Path)) else roster
    for key in ('expected','allowed','ignored'):
        values=frozen[key]
        if not isinstance(values,list) or not all(isinstance(v,str)for v in values) or len(values)!=len(set(values)):
            raise ValueError('invalid/duplicate frozen roster identity')
    sets={key:set(frozen[key]) for key in ('expected','allowed','ignored')}
    expected,allowed,ignored=(sets[key] for key in ('expected','allowed','ignored'))
    if not expected or not expected<=allowed or not ignored<=allowed or expected&ignored:
        raise ValueError('invalid frozen roster partition')
    groups={};raw_started=set();raw_results={};canonical={};parts=[]
    def group_name(raw):
        if not isinstance(raw,str) or '$'not in raw:raise ValueError('test lacks nextest binary identity')
        binary,name=raw.split('$',1);identity(binary+' '+name);return binary,name
    raw_groups={raw:group_name(raw)[0]for raw in allowed}
    allowed_counts=Counter(raw_groups.values());ignored_counts=Counter(raw_groups[raw]for raw in ignored)
    allowed_groups=set(allowed_counts)
    def integer(row,key,default=None):
        value=row.get(key,default)
        if type(value)is not int or value<0:raise ValueError('invalid native suite counter: '+key)
        return value
    with Path(path).open(encoding='utf-8')as stream:
        for number,line in enumerate(stream,1):
            e=json.loads(line)
            if not isinstance(e,dict):raise ValueError('report record is not an object')
            kind,status=e.get('type'),e.get('event')
            if kind=='suite':
                meta=e['nextest'];binary=meta['crate']+'::'+meta['test_binary'];identity(binary+' fixture')
                if binary not in allowed_groups:raise ValueError('suite outside frozen roster: '+binary)
                g=groups.setdefault(binary,{'part':None,'kind':meta.get('kind'),'ends':[]})
                if g['kind']!=meta.get('kind'):raise ValueError('suite kind changed: '+binary)
                if status=='started':
                    if g['part']is not None:raise ValueError('duplicate overlapping suite start: '+binary)
                    count=integer(e,'test_count');limit=allowed_counts[binary]
                    if count>limit:raise ValueError('suite count exceeds frozen roster')
                    part={'binary':binary,'count':count,'ok':0,'failed':0};g['part']=part;parts.append(part)
                elif status in ('ok','failed'):
                    part=g['part']
                    if part is None:raise ValueError('unmatched/duplicate suite end: '+binary)
                    for field,event in [('passed','ok'),('failed','failed')]:
                        if integer(e,field)!=part[event]:raise ValueError('summary/result mismatch: '+binary+' '+field)
                    if part['ok']+part['failed']>part['count']:raise ValueError('native suite count underreports results')
                    nignored=ignored_counts[binary]
                    if integer(e,'ignored')!=nignored:raise ValueError('ignored summary differs from frozen roster')
                    if part['ok']+part['failed']+nignored>part['count']:raise ValueError('native suite count underreports results and ignored cases')
                    if integer(e,'measured',0)!=0 or integer(e,'filtered_out',0)>allowed_counts[binary]:raise ValueError('invalid measured/filtered native counters')
                    if (status=='failed')!=bool(part['failed']):raise ValueError('inconsistent suite verdict')
                    g['ends'].append(e);g['part']=None
                else:raise ValueError('unsupported suite event: '+str(status))
            elif kind=='test':
                raw=e['name'];binary,name=group_name(raw)
                if raw not in allowed:raise ValueError('test outside frozen roster: '+raw)
                g=groups.get(binary)
                if g is None or g['part']is None:raise ValueError('test outside an active suite: '+raw)
                prefix=binary
                if g['kind']in ('lib','proc-macro'):prefix=binary.split('::',1)[0]
                key=identity(prefix+' '+name)
                if key in canonical and canonical[key]!=raw:raise ValueError('canonical native identity collision')
                canonical[key]=raw
                if status=='started':
                    if raw in raw_started or raw in raw_results:raise ValueError('duplicate test start/retry: '+raw)
                    raw_started.add(raw)
                elif status in ('ok','failed','ignored'):
                    if raw in raw_results or(status!='ignored'and raw not in raw_started):raise ValueError('unmatched/duplicate test result: '+raw)
                    if status=='ignored'and raw not in ignored:raise ValueError('unexpected ignored test: '+raw)
                    if status!='ignored'and raw not in expected:raise ValueError('executed case outside selected frozen roster')
                    raw_results[raw]=status
                    if status!='ignored':g['part'][status]+=1
                elif status=='slow':
                    if raw not in raw_started or raw in raw_results:raise ValueError('unmatched slow test record')
                else:raise ValueError('unsupported test event: '+str(status))
            else:raise ValueError('unsupported report record on line '+str(number))
    if not groups or any(g['part']is not None or not g['ends']for g in groups.values()):raise ValueError('missing suite summary')
    completed={raw for raw,status in raw_results.items()if status in ('ok','failed')}
    if completed!=expected or raw_started-ignored!=expected:raise ValueError('executed identities differ from frozen selected roster')
    if raw_started-raw_results.keys()-ignored:raise ValueError('report ends before all started tests finish')
    # nextest may start a statically ignored case without a test terminal. Only
    # the independently frozen ignored identity authorizes this classification.
    for raw in raw_started-raw_results.keys():raw_results[raw]='ignored'
    results={key:raw_results[raw]for key,raw in canonical.items()if raw in raw_results}
    return Report(results,frozenset(key for key,status in results.items()if status=='failed'),len(completed),True)

def read_jsonl(path, roster=None):
    try:
        return _read_jsonl(path) if roster is None else read_rostered_jsonl(path, roster)
    except (KeyError, TypeError) as error:
        raise ValueError(f"malformed report structure: {error}") from error

def read_transcript(path):
    failed = set(); results = {}; summary = None
    for raw in Path(path).read_text(encoding="utf-8").splitlines():
        line = ANSI.sub("", raw)
        match = SUMMARY_LINE.match(line)
        if match:
            if summary is not None:
                raise ValueError("multiple run summaries: concatenated reports cannot be adjudicated")
            # A timed-out test is a failure: its TIMEOUT result line is counted in `failed` below.
            summary = (int(match["total"]), int(match["passed"]), int(match["failed"] or 0) + int(match["timed_out"] or 0)); continue
        match = RESULT_LINE.match(line)
        if not match:
            continue
        status = " ".join(match["status"].split())
        if status in ("SLOW", "START", "SKIP", "LEAK"):
            continue
        key = identity(f'{match["binary"]} {match["test"]}')
        if status == "PASS" or status.endswith(" PASS"):
            results[key] = "ok"
        else:
            failed.add(key); results[key] = "failed"
    if summary is None:
        raise ValueError("missing run summary")
    total, passed, count = summary
    if total == 0:
        raise ValueError("empty test run")
    if total != passed + count or count != len(failed):
        raise ValueError("summary/result mismatch: incomplete failure list")
    return Report(results, frozenset(failed), total, False)

def judge(report, exit_code, allowed, require_all=False):
    if exit_code not in (0, 100):
        raise ValueError(f"nextest exited {exit_code}: build/runner failure cannot be registered")
    if (exit_code == 100) != bool(report.failed):
        raise ValueError("nextest exit status disagrees with reported failures")
    unexpected = report.failed - allowed.keys()
    missing = allowed.keys() - report.results.keys() if require_all else set()
    skipped = {key for key in allowed if report.results.get(key) == "ignored"}
    if unexpected or missing or skipped:
        problems = ([f"UNEXPECTED RED {key}" for key in sorted(unexpected)]
                    + [f"REGISTRY TEST NOT RUN {key}" for key in sorted(missing | skipped)])
        raise ValueError("\n".join(problems))
    return sorted(allowed.keys() & report.results.keys() - report.failed - skipped)
