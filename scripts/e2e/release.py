"""Validate one reviewed T15 claim against its separate, append-only attempts."""
import argparse
from datetime import date
import hashlib
import json
from pathlib import Path

from ..continuity import detector
from . import reference, sender
from .records import digest, fields, label, load, number, require

ROUTES = {
    'mirror': {'mirror.h264', 'mirror.aac-eld'},
    'extended': {'mirror.extended', 'mirror.h264', 'mirror.aac-eld'},
    'alac': {'music.alac'},
    'direct-mp4': {'direct.seek', 'direct.stop', 'direct.replace', 'direct.recover'},
    'direct-hls': {'direct.-hls', 'direct.seek', 'direct.stop', 'direct.replace', 'direct.recover'},
    'youtube': {'direct.youtube', 'direct.seek', 'direct.stop', 'direct.replace'},
}
FAULTS = ('jitter', 'loss-1pct', 'outage-2s')
CONTINUITY = ('control-healthy control-pause plant-repeat plant-gap plant-seek plant-silence '
              'journey delay drop missing-once stall-4s throttle slow slow-6s-segments run-dry '
              'seek-while-starved pause-while-starved stop-while-starved trickle-back trickle-seeks '
              'failed-replacement dead-origin').split()


def identity(claim):
    return hashlib.sha256(json.dumps(claim, sort_keys=True, separators=(',', ':')).encode()).hexdigest()


def journey(route):
    checks = ('authorized isolated idle safe_volume calibrated prior_working rollback_armed '
              'discovery cancel pair restart revoke denied_silent competing observed_route '
              'speaker stop reconnect recovered withdrawn restored prior_verified').split()
    if route == 'alac':
        return checks + ['standalone', 'track', 'missing_art', 'gain', 'mute', 'cleared']
    if route in ('mirror', 'extended'):
        return checks + ['screen', 'orientation', 'moving', 'desktop_cleanup']
    return checks + ['native_picker', 'receiver_confirmed_direct', 'screen', 'moving',
                     'pause_resume', 'forward', 'backward', 'replace']


def web_journey(route):
    require(route in ('direct-mp4', 'direct-hls'), 'not a direct web route')
    return journey(route) + ['safari_page', 'web_picker', 'blocked_source_refused',
                             'page_not_fetched', 'no_stale_playback']


def required(claim):
    keys = ('revision cli library platform arch os_version backend plugins features sender model sender_os '
            'route comparisons build reference_binary reference_build reference_sender')
    fields(claim, keys.split())
    require(all(label(claim[k]) for k in keys.split() if k not in ('features', 'comparisons'))
            and digest(claim['revision'], 40) and claim['revision'] != reference.PIN
            and all(digest(claim[k]) for k in ('cli', 'library', 'build', 'reference_binary', 'reference_build'))
            and len({claim['cli'], claim['library'], claim['reference_binary']}) == 3
            and claim['platform'] in reference.PLATFORMS
            and claim['sender'] in ('iphone', 'ipad', 'mac'), 'invalid claim')
    for key in ('features', 'comparisons'):
        values = claim[key]
        require(type(values) is list and all(map(label, values)) and len(set(values)) == len(values), 'bad list')
    route = claim['route']
    require(route in ROUTES and ROUTES[route] <= set(claim['comparisons']) <= reference.cases().keys(),
            'incomplete comparison plan')
    cells = {'cli/device'}
    if route in ('direct-mp4', 'direct-hls'):
        cells.add('cli/web-device')
    if route != 'alac':
        cells.add('cli/physical-sync')
    cells.update('cli/reference/' + name for name in claim['comparisons'])
    for entry in ('cli', 'library'):
        for case in ('contract', 'clear-smoke', 'offline', 'lifecycle', *FAULTS):
            cells.add(f'{entry}/{case}')
        if route != 'alac':
            cells.add(f'{entry}/sink-sync')
        if route.startswith('direct-') or route == 'youtube':
            formats = ['mp4', 'hls'] if route == 'youtube' else [route.removeprefix('direct-')]
            for fmt in formats:
                for name in CONTINUITY:
                    if fmt == 'mp4' and name == 'slow-6s-segments':
                        continue
                    runs = 5 if name in ('slow', 'run-dry', 'slow-6s-segments') else 2
                    cells.update(f'{entry}/{fmt}/{name}/{n+1}' for n in range(runs))
    return cells


def lifecycle(data):
    fields(data, ('rss_kib', 'queue_bytes', 'queue_packets', 'cycles'))
    rss = data['rss_kib']
    require(type(rss) is list and len(rss) == 10 and all(number(v, 1) for v in rss), 'missing RSS')
    require(rss[-1] <= rss[0], 'investigate RSS growth')
    require(number(data['queue_bytes'], 1) and number(data['queue_packets'], 1), 'queue configuration')
    require(type(data['cycles']) is list and len(data['cycles']) == 100, 'cycle count')
    for n, cycle in enumerate(data['cycles'], 1):
        fields(cycle, 'played stop_ms live peak_bytes peak_packets errors'.split())
        require(cycle['played'] is True and number(cycle['stop_ms'], 0, 2000)
                and number(cycle['live'], 0, 0) and number(cycle['errors'], 0, 0)
                and number(cycle['peak_bytes'], 1, data['queue_bytes'])
                and number(cycle['peak_packets'], 1, data['queue_packets']), f'cycle {n}')


def sync(data):
    fields(data, ('quiet', 'awake', 'calibrated', 'markers'))
    require(all(data[k] is True for k in ('quiet', 'awake', 'calibrated')), 'invalid timing')
    slots = data['markers']
    require(type(slots) is list and len(slots) == 1810, 'wrong observation window')
    skew = []
    for slot, pair in enumerate(slots[10:], 10):
        require(type(pair) is list and len(pair) == 2 and all(number(v) for v in pair)
                and all(abs(v - slot * 1000) < 500 for v in pair), f'marker {slot}')
        skew.append(abs(pair[0] - pair[1]))
    require(sorted(skew)[1709] <= 80, 'p95 over 80 ms')


def recovery(data):
    """Replay seek_while_starved: clip a, seek 60 at zero, then 90 during the same stall."""
    fields(data, ('last_seek_ms', 'held_ms', 'withheld_bytes', 'restored_ms', 'video', 'audio'))
    last, restored = data['last_seek_ms'], data['restored_ms']
    require(number(last, 2000, 15000) and number(restored, last+1000, 30000)
            and number(data['held_ms'], 0, last-1) and number(data['withheld_bytes'], 1),
            'unverified input outage')
    trace = detector.Trace()
    end = 0
    for track in ('video', 'audio'):
        rows = data[track]
        require(type(rows) is list and 1 <= len(rows) <= 4096, f'missing {track} trace')
        previous = -1
        for point in rows:
            require(type(point) is list and len(point) == 3, 'bad marker')
            at, clip, media = point
            require(number(at, previous+1, restored+15000) and clip in ('a', 'b')
                    and number(media, 0, 120000), 'invalid marker or ordering')
            previous = at
            if at < restored:
                require(abs(media-60000) > 1000 and abs(media-90000) > 1000, 'target not withheld')
                continue
            require(clip == 'a' and 89000 <= media <= 91000 + at - restored, f'stale {track}')
            trace.add(track, at/1000, clip, media/1000)
        points = getattr(trace, track)
        require(points and points[-1][0] - points[0][0] >= 5, f'short {track} progress')
        end = max(end, points[-1][0])
    try:
        detector.check_settled(trace, 'a', 90, restored/1000, end+.001, 120, within=5)
    except detector.Failure:
        raise ValueError('recovery detector rejected trace') from None


def validate_measurements(claim, row):
    data = row['measured']
    case = row['cell'].split('/', 1)[1]
    if case == 'contract':
        fields(data, ('passed', 'failed', 'skipped'))
        require(number(data['passed'], 1) and number(data['failed'], 0, 0)
                and number(data['skipped'], 0, 0), 'incomplete contracts')
    elif case == 'clear-smoke':
        fields(data, ('cases',))
        sender.validate_reports(data['cases'], row['cell'].split('/')[0], row['binary'])
    elif case == 'offline':
        fields(data, ('controls', 'samples', 'frames', 'stopped_ms', 'residual'))
        require(data['controls'] is True and number(data['samples'], 1)
                and (number(data['frames'], 0, 0) if claim['route'] == 'alac' else number(data['frames'], 1))
                and number(data['stopped_ms'], 0, 2000) and number(data['residual'], 0, 0), 'offline path')
    elif case in ('device', 'web-device'):
        fields(data, ('route', 'seconds', 'checks'))
        checks = (web_journey if case == 'web-device' else journey)(claim['route'])
        fields(data['checks'], checks)
        require(data['route'] == claim['route'] and number(data['seconds'], 60), 'wrong or short route')
        for key in checks:
            require(data['checks'][key] is True, key)
    elif case == 'lifecycle':
        lifecycle(data)
    elif case in ('physical-sync', 'sink-sync'):
        sync(data)
    elif case in FAULTS:
        fields(data, ('seed', 'observed', 'drops', 'recovered_ms', 'terminal'))
        require(number(data['seed']) and data['observed'] is True and number(data['drops'])
                and number(data['recovered_ms'], 0, 5000) and data['terminal'] == 'stopped', 'fault recovery')
    elif case.startswith('reference/'):
        fields(data, ('reference', 'candidate'))
        old, new = data['reference'], data['candidate']
        status, mismatch = reference.compare(old, new)
        require(status == 'match', f'{status}: {mismatch}')
        require(all(old[k] == claim['reference_' + k] for k in ('binary', 'build', 'sender')),
                'unplanned baseline or sender')
        require(new['case'] == case.split('/')[1] and new['binary'] == row['binary']
                and new['fixture'] == row['fixture'] and all(new[k] == claim[k] for k in
                    ('revision', 'platform', 'arch', 'os_version', 'backend', 'plugins', 'build')),
                'unrelated comparison')
    else:
        name = case.split('/')[1]
        required_fields = ['quiet', 'awake', 'observed', 'expected', 'actual', 'stop_ms', 'live']
        if name == 'seek-while-starved':
            required_fields.append('recovery')
        fields(data, required_fields)
        if name == 'seek-while-starved':
            recovery(data['recovery'])
        finding = {'plant-repeat': 'freeze', 'plant-gap': 'freeze', 'plant-seek': 'freeze',
                   'plant-silence': 'silence'}.get(name, 'pass')
        require(all(data[k] is True for k in ('quiet', 'awake', 'observed'))
                and data['expected'] == data['actual'] == finding
                and number(data['stop_ms'], 0, 2000) and number(data['live'], 0, 0), 'continuity control')


def check_artifact(folder, row):
    sha = row['artifact']
    path = folder / sha
    require(not path.is_symlink() and path.is_file(), 'missing artifact')
    with path.open('rb') as stream:
        data = stream.read(8 * 1024 * 1024 + 1)
    require(0 < len(data) <= 8 * 1024 * 1024 and hashlib.sha256(data).hexdigest() == sha,
            'invalid artifact')
    # The first line binds the separately retained report to this exact attempt.
    header, _, report = data.partition(b'\n')
    expected = identity({k: v for k, v in row.items() if k != 'artifact'})
    require(header == expected.encode() and report.strip(), 'unrelated report')


def evaluate(claim, rows, artifacts=None):
    cells = required(claim)
    claim_id = identity(claim)
    require(type(rows) is list and len(rows) <= 4096, 'invalid attempts')
    attempts, seen, failures, seeds = {}, set(), [], {}
    for index, row in enumerate(rows, 1):
        where = f'row {index}'
        try:
            fields(row, 'claim binary cell date issue reviewer repeat result first_failure fixture artifact measured'.split())
            cell = row['cell']
            require(cell in cells, 'unexpected cell')
            where += f' {cell}'
            require(row['claim'] == claim_id and row['binary'] == claim[cell.split('/')[0]], 'wrong build')
            require(number(row['repeat'], 1) and row['repeat'] == attempts.get(cell, 0) + 1, 'attempt order')
            attempts[cell] = row['repeat']
            require(row['result'] in ('pass', 'fail', 'blocked', 'invalid', 'different', 'not run'), 'bad status')
            require(row['result'] == 'pass' and row['first_failure'] is None, row['result'])
            require(label(row['reviewer']) and number(row['issue'], 1) and digest(row['fixture'])
                    and digest(row['artifact']) and row['artifact'] not in seen, 'unreviewed or reused artifact')
            try:
                recorded = date.fromisoformat(row['date'])
            except ValueError:
                raise ValueError('invalid date') from None
            require(recorded.isoformat() == row['date'], 'invalid date')
            seen.add(row['artifact'])
            if artifacts is not None:
                check_artifact(artifacts, row)
            validate_measurements(claim, row)
            case = cell.split('/', 1)[1]
            if case in FAULTS:
                seed = row['measured']['seed']
                require(seeds.setdefault(case, seed) == seed, 'unmatched seed')
        except (TypeError, KeyError, OSError, OverflowError):
            failures.append(f'{where}: invalid record')
        except ValueError as error:
            failures.append(f'{where}: {error}')
    return failures + [f'{cell}: not run' for cell in sorted(cells - attempts.keys())]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('claim')
    parser.add_argument('--attempts')
    parser.add_argument('--artifacts', type=Path)
    args = parser.parse_args()
    if bool(args.attempts) != bool(args.artifacts):
        parser.error('supply attempts and artifacts together')
    try:
        reference.coverage()
        claim = load(args.claim)
        if not args.attempts:
            plan = dict(claim=identity(claim), required=sorted(required(claim)),
                        manual_checks=journey(claim['route']))
            if 'cli/web-device' in plan['required']:
                plan['web_checks'] = web_journey(claim['route'])
            print(json.dumps(plan))
            return 0
        failures = evaluate(claim, load(args.attempts), args.artifacts)
        print(json.dumps(dict(claim=identity(claim), failures=failures)))
        return int(bool(failures))
    except (OSError, ValueError, TypeError, RecursionError):
        parser.error('invalid claim, inventory or evidence')


if __name__ == '__main__':
    raise SystemExit(main())
