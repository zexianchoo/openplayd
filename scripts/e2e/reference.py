"""Check local v1.73.7 coverage and compare two independently recorded observations."""
import argparse
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import re

from .records import digest, fields, label, load, number, require

PIN = 'df67c212a433cf6dda3676dd40c097900d24e645'
MIGRATION = Path(__file__).resolve().parents[2] / 'openspec/changes/migrate-uxplay-to-rust'
ROADMAP = MIGRATION / 'parity.md'
PLATFORMS = ('linux', 'macos', 'windows', 'freebsd')

# Each operand gets its own differential, even when the task and reader are shared.
# Keep switches case-sensitive. Include non-switch journeys and the M0 defaults.
GROUPS = (
    ('startup', 'Startup, shutdown', 'startup shutdown -rc -h -v -d', '12.1 16.1', 'exit stdout_kind stderr_kind'),
    ('discovery', 'DNS-SD', 'dns-sd -n -nh -m -p -ble', '12.2 12.3', 'advertised ports withdrawal'),
    ('access', '', '-pin -reg -key -pw -restrict -allow -block', '11.1 12.4', 'decision reconnect revoked'),
    ('mirror', 'H.264, AAC-ELD, extended display, rotation, reconnect',
     'h264 aac-eld extended rotation reconnect', '11.5 14.3 16.4', 'format frames samples geometry'),
    ('music', 'Audio-only ALAC', 'alac -ca -md', '11.2 11.3 15.4', 'samples track artwork'),
    ('audio', '', '-as -a -al -async -vsync -vol -db -taper', '11.4 13.1 13.2', 'sink samples gain delay'),
    ('video', '', '-s -fps -h265 -fs -o -f -r -FPSdata', '11.5 13.4', 'format geometry frames reports'),
    ('renderer', '', '-avdec -vp -vd -vc -vs -v4l2 -bt709 -srgb', '13.3 13.4', 'decoder sink frames color'),
    ('direct', '', '-hls -lang youtube seek stop replace recover', '14.1 16.2 16.4', 'track frames samples target'),
    ('session', '', '-reset -nohold -nofreeze -nc -scrsv', '14.2 14.3 14.4', 'owner retained inhibition'),
    ('record', '', '-mp4 -vdmp -admp', '15.1 15.2', 'streams duration finalized'),
    ('external', '', '-vrtp -artp -dacp', '15.3 15.4', 'packets destination private'),
    ('platform', 'Linux, macOS, Windows, FreeBSD and supported hardware backends',
     'linux macos windows freebsd hardware', '16.3 16.4 16.5', 'backend streams'),
)
DEFAULTS = {'options': ('12.1', 'precedence'), 'identity': ('12.2', 'advertised'),
            'ports': ('12.2', 'ports'), 'diagnostics': ('12.1', 'verbosity'),
            'receiver': ('16.1', 'access sinks codecs recording')}


@dataclass(frozen=True)
class Case:
    tasks: tuple[str, ...]
    fields: tuple[str, ...]


def cases():
    result = {}

    def add(name, tasks, measurements):
        require(name not in result, 'duplicate case')
        result[name] = Case(tuple(tasks.split()), tuple(f'events {measurements} cleanup'.split()))

    for group, _, controls, tasks, measurements in GROUPS:
        for control in controls.split():
            add(f'{group}.{control}', tasks, measurements)
    for name, (tasks, measurements) in DEFAULTS.items():
        add(f'default.{name}', tasks, measurements)
    return result


def table(text, heading):
    section = text.split(heading, 1)[-1].split('\n## ', 1)[0]
    return [[cell.strip() for cell in line.strip('|').split('|')]
            for line in section.splitlines() if line.startswith('|')][2:]


def coverage(inventory=None, roadmap=None):
    roadmap = ROADMAP.read_text(encoding='utf8') if roadmap is None else roadmap
    reference = (MIGRATION / 'reference.md').read_text(encoding='utf8')
    for doc in (roadmap, reference):
        require(set(re.findall(r'\b[a-f0-9]{40}\b', doc)) == {PIN}
                and 'v1.73.7' in doc, 'wrong pin')
    rows = table(roadmap, '## Baseline inventory')
    require(len(rows) == len(GROUPS), 'unreviewed inventory area')
    for (_, source, _, links), (group, implicit, controls, tasks, _) in zip(rows, GROUPS):
        switches = re.findall(r'`(-\w+)`', source)
        require(switches == [x for x in controls.split() if x.startswith('-')]
                and re.sub(r',? ?`-\w+`', '', source) == implicit
                and re.findall(r'\[(\d+\.\d+)\]', links) == tasks.split(), f'review {group}')
    defaults = table(reference, '## Startup defaults and deliberate differences')
    require([row[0].lower() for row in defaults] == list(DEFAULTS), 'unmapped default')
    # Freeze upstream semantics, not the evolving candidate policy column.
    text = '\n'.join(row[1] for row in defaults)
    require(hashlib.sha256(text.encode()).hexdigest() == 'c42e194e9cb55d783bc7e105325377c8450c8f5784685851ab5f3a64ca37e23b', 'changed upstream defaults')
    expected = cases()
    require(len(expected) == 79, 'review implicit cases')
    inventory = expected if inventory is None else inventory
    for name, case in expected.items():
        require(inventory.get(name) == case, f'missing or wrong mapping: {name}')
    require(len(inventory) == len(expected), 'unreviewed mapping')
    return inventory


CONDITIONS = 'case platform arch os_version backend plugins sender fixture settings clock'.split()


def compare(reference, candidate, approval=None):
    for record in (reference, candidate):
        fields(record, CONDITIONS + ['revision', 'binary', 'build', 'complete', 'observed'])
        require(all(label(record[k]) for k in CONDITIONS) and record['platform'] in PLATFORMS
                and all(digest(record[k]) for k in ('binary', 'build', 'fixture', 'settings'))
                and digest(record['revision'], 40), 'bad build or conditions')
    if not all(record['complete'] is True for record in (reference, candidate)):
        return 'blocked', 'incomplete'
    if reference['revision'] != PIN or candidate['revision'] == PIN or reference['binary'] == candidate['binary']:
        return 'blocked', 'pin'
    for key in CONDITIONS:
        if reference[key] != candidate[key]:
            return 'blocked', key
    name = candidate['case']
    case = cases().get(name)
    require(case is not None, 'unknown case')
    if name.startswith('platform.') and name != 'platform.hardware' and name != 'platform.' + candidate['platform']:
        return 'blocked', 'platform'
    old, new = reference['observed'], candidate['observed']
    for observed in (old, new):
        fields(observed, case.fields)
        require(all(number(v, -2**63) or digest(v) for v in observed.values()), 'bad observation')
    differences = [key for key in case.fields if old[key] != new[key]]
    if not differences:
        return 'match', None
    first = differences[0]
    if approval is not None:
        fields(approval, 'field issue reviewer rationale regression expected actual'.split())
        if (differences == [approval['field']] and number(approval['issue'], 1)
                and label(approval['reviewer']) and digest(approval['rationale'])
                and label(approval['regression']) and type(approval['expected']) is type(old[first])
                and type(approval['actual']) is type(new[first]) and approval['expected'] == old[first]
                and approval['actual'] == new[first]):
            return 'different', first
    return 'failed', first


def platforms(name):
    target = name.split('.')[1]
    return (target,) if target in PLATFORMS else PLATFORMS


def matrix(platform, pairs):
    """One offline inventory snapshot. Omitted cases stay visible and cannot pass."""
    require(platform in PLATFORMS and type(pairs) is list, 'invalid platform snapshot')
    results = {name: ('not-run', None) for name in cases() if platform in platforms(name)}
    require(len(pairs) <= len(results), 'too many results')
    builds = set()
    for pair in pairs:
        require(type(pair) is dict, 'invalid pair')
        fields(pair, ['reference', 'candidate'] + (['approval'] if 'approval' in pair else []))
        old, new = pair['reference'], pair['candidate']
        result = compare(old, new, pair.get('approval'))
        name = new['case']
        require(name in results and results[name][0] == 'not-run' and new['platform'] == platform,
                'duplicate or inapplicable result')
        builds.add(tuple(record[k] for record in (old, new)
                         for k in ('binary', 'build', 'revision', 'arch', 'os_version')))
        require(len(builds) == 1, 'mixed builds')
        results[name] = result
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--list', action='store_true', help='emit per-case mapping, not results')
    mode.add_argument('--compare', nargs=2, metavar=('REFERENCE', 'CANDIDATE'))
    mode.add_argument('--audit', nargs=2, metavar=('PLATFORM', 'PAIRS'), help='check archived pairs only')
    parser.add_argument('--approval')
    args = parser.parse_args()
    if args.approval and not args.compare:
        parser.error('--approval requires --compare')
    try:
        inventory = coverage()
    except ValueError as error:
        parser.error(f'inventory drift: {error}')
    try:
        if args.audit:
            platform, path = args.audit
            results = matrix(platform, load(path))
            for name, (status, first) in results.items():
                print(json.dumps(dict(case=name, status=status, first=first)))
            return int(any(status != 'match' for status, _ in results.values()))
        if args.compare:
            status, mismatch = compare(*map(load, args.compare), load(args.approval) if args.approval else None)
            print(json.dumps(dict(status=status, first=mismatch)))
            return int(status != 'match')
        if args.list:
            for name, case in inventory.items():
                print(json.dumps(dict(pin=PIN, case=name, platforms=platforms(name), **vars(case))))
        else:
            print(f'{len(inventory)} mapped cases at {PIN}, no comparisons run')
    except (OSError, ValueError, TypeError, RecursionError):
        parser.error('invalid comparison record')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
