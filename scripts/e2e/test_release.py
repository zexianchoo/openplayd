"""Manufactured records to exercise gate logic. Not observations or device results."""
from copy import deepcopy
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from . import release as gate
from . import sender
from .records import load
from .test_reference import capture


CLAIM = dict(revision='a' * 40, cli='1' * 64, library='2' * 64, platform='linux',
             reference_binary='0' * 64, reference_build='4' * 64, reference_sender='synthetic-1',
             arch='arm64', os_version='6.10', backend='memory', plugins='none',
             features=['mirroring'], sender='iphone', model='test-model', sender_os='test-version',
             route='mirror', comparisons=['mirror.h264', 'mirror.aac-eld'], build='d' * 64)


def positive(claim, cell):
    entry, case = cell.split('/', 1)
    row = dict(claim=gate.identity(claim), binary=claim[entry], cell=cell,
               date='2026-12-28', issue=8, reviewer='role-2', repeat=1, result='pass',
               first_failure=None, fixture='b' * 64, artifact=hashlib.sha256(cell.encode()).hexdigest(),
               measured={})
    data = row['measured']
    if case.startswith('reference/'):
        name = case.split('/')[1]
        data.update(reference=capture(name, gate.reference.PIN, '0' * 64),
                    candidate=capture(name, claim['revision'], row['binary']))
        data['reference']['build'] = claim['reference_build']
    elif case == 'lifecycle':
        data.update(rss_kib=[50]*10, queue_bytes=10, queue_packets=5,
                    cycles=[dict(played=True, stop_ms=100, live=0, peak_bytes=4, peak_packets=1,
                                 errors=0) for _ in range(100)])
    elif case in ('sink-sync', 'physical-sync'):
        data.update(quiet=True, awake=True, calibrated=True,
                    markers=[[i*1000, i*1000+80] for i in range(1810)])
    elif case == 'device':
        data.update(route=claim['route'], seconds=60,
                    checks={k: True for k in gate.journey(claim['route'])})
    elif case in gate.FAULTS:
        data.update(seed=174, observed=True, drops=1, recovered_ms=200, terminal='stopped')
    elif case == 'clear-smoke':
        data['cases'] = []
        for name in sender.CASES:
            report = dict(entry=entry, binary=claim[entry], case=name, tier='clear-loopback',
                          elapsed_us=100, exit_rebind_us=10, rebound=True, result='pass',
                          exit=int(name == 'disabled'), bytes=0)
            if name == 'probe':
                report.update(restarted=True, denied=True)
            elif name == 'disabled':
                report.update(denied=True)
            else:
                source, unit = sender.stimulus(name)
                report.update(fixture=hashlib.sha256(source).hexdigest(),
                              bytes=8192 if unit == 4 else 2000,
                              count=len(source)//unit, unit='stereo-sample' if unit == 4 else 'picture',
                              first={'silence': 1024, 'repeat': 3, 'gap': 3}.get(name))
            data['cases'].append(report)
    elif case == 'offline':
        data.update(samples=40, frames=20, controls=True, stopped_ms=400, residual=0)
    elif case == 'contract':
        data.update(passed=4, failed=0, skipped=0)
    else:
        raise AssertionError(cell)
    return row


class Release(unittest.TestCase):
    def setUp(self):
        self.rows = {cell: positive(CLAIM, cell) for cell in gate.required(CLAIM)}

    def failures(self):
        return gate.evaluate(CLAIM, list(self.rows.values()))

    def test_synthetic_complete_then_missing(self):
        self.assertEqual(self.failures(), [])
        for key in list(self.rows):
            saved = self.rows.pop(key)
            self.assertTrue(self.failures(), key)
            self.rows[key] = saved

    def test_failure_survives_retry_and_cross_build(self):
        retry = deepcopy(self.rows['cli/offline'])
        retry['repeat'] = 2
        self.rows['retry'] = retry
        first = self.rows['cli/offline']
        first.update(result='fail', first_failure='late')
        self.assertTrue(self.failures())
        del self.rows['cli/offline']
        self.assertTrue(self.failures())
        retry.update(repeat=1, binary=CLAIM['library'])
        self.assertTrue(self.failures())
        retry.update(binary=CLAIM['cli'], claim=gate.identity(CLAIM | dict(backend='other')))
        self.assertTrue(self.failures())

    def test_rollback_and_no_device_substitution(self):
        data = self.rows['cli/device']['measured']
        for check in data['checks']:
            data['checks'][check] = False
            self.assertTrue(self.failures(), check)
            data['checks'][check] = True
        data['route'] = 'direct-hls'
        self.assertTrue(self.failures())

    def test_sender_reports_are_mandatory_and_cannot_substitute(self):
        data = self.rows['library/clear-smoke']['measured']
        saved = data['cases']
        for change in (dict(first=None), dict(binary=CLAIM['cli']), dict(entry='cli'),
                       dict(result='fail'), dict(fixture='a' * 64), dict(count=8),
                       dict(rebound=False), dict(denied=True)):
            data['cases'] = saved[:-1] + [saved[-1] | change]
            self.assertTrue(self.failures(), change)
        data['cases'] = saved[:-1]
        self.assertTrue(self.failures())

    def test_bad_observations(self):
        for cell, change in [('cli/sink-sync', dict(awake=False)),
                             ('cli/physical-sync', dict(quiet=False)),
                             ('cli/offline', dict(controls=False)),
                             ('library/offline', dict(residual=1)),
                             ('cli/contract', dict(failed=1)),
                             ('cli/loss-1pct', dict(observed=False)),
                             ('cli/lifecycle', dict(rss_kib=list(range(1, 11))))]:
            saved = self.rows[cell]['measured']
            self.rows[cell]['measured'] = saved | change
            self.assertTrue(self.failures(), cell)
            self.rows[cell]['measured'] = saved
        self.rows['cli/reference/mirror.h264']['measured']['candidate']['observed']['frames'] += 1
        self.assertTrue(self.failures())

    def test_different_reference_in_an_otherwise_matching_pair(self):
        pair = self.rows['cli/reference/mirror.h264']['measured']
        for field in ('binary', 'build'):
            saved = pair['reference'][field]
            pair['reference'][field] = '9' * 64
            self.assertTrue(self.failures(), field)
            pair['reference'][field] = saved
        pair['candidate']['sender'] = pair['reference']['sender'] = 'unplanned-2'
        self.assertTrue(self.failures())

    def test_missing_and_late_markers(self):
        samples = self.rows['cli/sink-sync']['measured']['markers']
        samples[10] = None
        self.assertTrue(self.failures())
        for i in range(10, 101):
            samples[i] = [i*1000, i*1000+81]
        self.assertTrue(self.failures())
        samples[10][1] -= 1  # nearest rank: at most 90 late pairs
        self.assertEqual(self.failures(), [])
        samples.pop()
        self.assertTrue(self.failures())

    def test_resource_limit_and_leak(self):
        data = self.rows['library/lifecycle']['measured']
        for change in (dict(played=False), dict(live=1), dict(stop_ms=2001), dict(peak_packets=6),
                       dict(peak_bytes=11), dict(errors=1)):
            saved = data['cycles'][42]
            data['cycles'][42] = saved | change
            self.assertTrue(self.failures())
            data['cycles'][42] = saved
        data['cycles'].pop()
        self.assertTrue(self.failures())

    def test_invalid_json_and_fields(self):
        with TemporaryDirectory() as folder:
            path = Path(folder) / 'input'
            path.write_text('{"repeat":1,"repeat":2}')
            with self.assertRaises(ValueError):
                load(path)
            path.write_text(json.dumps(list(self.rows.values())))
            self.assertEqual(gate.evaluate(CLAIM, load(path)), [])
        self.rows['cli/offline']['untrusted'] = 'secret'
        self.assertTrue(self.failures())
        self.assertNotIn('secret', str(self.failures()))

    def test_attached_reports(self):
        with TemporaryDirectory() as folder:
            for row in self.rows.values():
                del row['artifact']
                content = (gate.identity(row) + '\nsimulated report').encode()
                row['artifact'] = hashlib.sha256(content).hexdigest()
                path = Path(folder) / row['artifact']
                path.write_bytes(content)
            rows = list(self.rows.values())
            self.assertEqual(gate.evaluate(CLAIM, rows, Path(folder)), [])
            row['date'] = '2026-12-27'
            self.assertTrue(gate.evaluate(CLAIM, rows, Path(folder)))
            row['date'] = '2026-12-28'
            path.write_bytes(b'tampered')
            self.assertTrue(gate.evaluate(CLAIM, rows, Path(folder)))
            path.unlink()
            self.assertTrue(gate.evaluate(CLAIM, rows, Path(folder)))

    def test_direct_needs_separate_browser_origin_and_real_receiver(self):
        for route in ('direct-mp4', 'direct-hls'):
            claim = CLAIM | dict(route=route, comparisons=sorted(gate.ROUTES[route]))
            cells = gate.required(claim)
            self.assertIn('cli/device', cells)
            self.assertIn('cli/web-device', cells)
            row = positive(claim, 'cli/device')
            row['cell'] = 'cli/web-device'
            with self.assertRaises(ValueError):  # Native playback is not a web handoff.
                gate.validate_measurements(claim, row)
            data = row['measured']
            checks = data['checks']
            checks.update(safari_page=True, web_picker=True, blocked_source_refused=True,
                          page_not_fetched=True, no_stale_playback=True)
            gate.validate_measurements(claim, row)
            for key in ('receiver_confirmed_direct', 'web_picker', 'screen', 'speaker',
                        'pause_resume', 'blocked_source_refused', 'restored'):
                checks[key] = False
                with self.assertRaises(ValueError):
                    gate.validate_measurements(claim, row)
                checks[key] = True
            data['route'] = 'mirror'
            with self.assertRaises(ValueError):
                gate.validate_measurements(claim, row)
        self.assertNotIn('cli/web-device', gate.required(CLAIM))

    def test_direct_plan_and_audio_only(self):
        for route, count in [('direct-mp4', 48), ('direct-hls', 53), ('youtube', 101), ('alac', 0)]:
            claim = CLAIM | dict(route=route, comparisons=sorted(gate.ROUTES[route]))
            cells = gate.required(claim)
            for entry in ('cli', 'library'):
                cases = [c for c in cells if c.startswith((entry+'/mp4/', entry+'/hls/'))]
                self.assertEqual(len(cases), count)
            self.assertEqual('cli/physical-sync' in cells, route != 'alac')
        with self.assertRaises(ValueError):
            gate.required(CLAIM | dict(route='direct-mp4'))

    def test_final_seek_needs_verified_withholding_and_both_outputs(self):
        data = dict(quiet=True, awake=True, observed=True, expected='pass', actual='pass', stop_ms=50, live=0)
        row = dict(cell='cli/mp4/seek-while-starved/1', measured=data)
        with self.assertRaises(ValueError):
            gate.validate_measurements(CLAIM, row)
        markers = [[3200+t, 'a', 90000+t] for t in range(0, 6000, 40)]
        recovery = dict(last_seek_ms=2000, held_ms=150, withheld_bytes=2000, restored_ms=3000,
                        video=markers, audio=markers)
        data['recovery'] = recovery
        gate.validate_measurements(CLAIM, row)
        for change in (dict(withheld_bytes=0), dict(held_ms=2400), dict(audio=[]),
                       dict(restored_ms=4500), dict(audio=[[3100, 'a', 60200]]+markers),
                       dict(video=markers[:10]), dict(video=[[t, 'a', 90000] for t, _, _ in markers]),
                       dict(video=markers[:10]+[[3600, 'b', 90400]]+markers[11:])):
            data['recovery'] = recovery | change
            with self.assertRaises(ValueError):
                gate.validate_measurements(CLAIM, row)
