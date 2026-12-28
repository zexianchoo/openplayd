"""Synthetic controls only. Never update the pin or start either service."""
from copy import deepcopy
import unittest

from . import reference as ref


def capture(case, revision, digest):
    return dict(case=case, revision=revision, binary=digest, build='d' * 64,
                platform='linux', arch='arm64', os_version='6.10', backend='memory',
                plugins='none', sender='synthetic-1', fixture='b' * 64, settings='c' * 64,
                clock='virtual', complete=True, observed={key: 1 for key in ref.cases()[case].fields})


class Differential(unittest.TestCase):
    def setUp(self):
        self.old = capture('mirror.h264', ref.PIN, '0' * 64)
        self.new = capture('mirror.h264', 'a' * 40, '1' * 64)

    def test_mapping_is_complete(self):
        ref.coverage()
        for missing in ('mirror.h264', 'startup.-rc', 'default.ports'):
            inventory = ref.cases()
            del inventory[missing]
            with self.assertRaisesRegex(ValueError, missing):
                ref.coverage(inventory)

    def test_rebaseline_requires_review(self):
        with self.assertRaises(ValueError):
            ref.coverage(roadmap=ref.ROADMAP.read_text().replace('`-rc`', '`-new`'))
        with self.assertRaises(ValueError):
            ref.coverage(roadmap=ref.ROADMAP.read_text().replace(ref.PIN, 'a' * 40))

    def test_platform_comparison_has_no_silent_gaps(self):
        pairs = []
        for name in ref.cases():
            if name not in ('platform.macos', 'platform.windows', 'platform.freebsd'):
                pairs.append(dict(reference=capture(name, ref.PIN, '0' * 64),
                                  candidate=capture(name, 'a' * 40, '1' * 64)))
        results = ref.matrix('linux', pairs)
        self.assertEqual(len(results), 76)
        self.assertEqual(set(results.values()), {('match', None)})
        missing = pairs.pop()['candidate']['case']
        self.assertEqual(ref.matrix('linux', pairs)[missing], ('not-run', None))
        pairs[0]['candidate']['observed']['exit'] = 2
        self.assertEqual(ref.matrix('linux', pairs)['startup.startup'], ('failed', 'exit'))
        pairs[1]['candidate']['binary'] = '9' * 64
        with self.assertRaises(ValueError):
            ref.matrix('linux', pairs)
        with self.assertRaises(ValueError):
            ref.matrix('linux', [pairs[0], pairs[0]])

    def test_first_difference_and_approved_difference(self):
        self.assertEqual(ref.compare(self.old, self.new), ('match', None))
        self.new['observed']['frames'] += 1
        self.assertEqual(ref.compare(self.old, self.new), ('failed', 'frames'))
        approval = dict(field='frames', issue=8, reviewer='review-2', rationale='b' * 64,
                        regression='frame-count', expected=1, actual=2)
        self.assertEqual(ref.compare(self.old, self.new, approval), ('different', 'frames'))
        self.new['observed']['frames'] += 1
        self.assertEqual(ref.compare(self.old, self.new, approval), ('failed', 'frames'))

    def test_incomparable_or_missing(self):
        for change in (dict(sender='other'), dict(platform='windows'), dict(complete=False),
                       dict(settings='f' * 64), dict(case='mirror.rotation')):
            with self.subTest(change=change):
                self.assertEqual(ref.compare(self.old, self.new | change)[0], 'blocked')
        self.assertEqual(ref.compare(self.old | dict(revision='e' * 40), self.new)[0], 'blocked')
        suspect = deepcopy(self.new)
        suspect['observed'].pop('frames')
        with self.assertRaises(ValueError):
            ref.compare(self.old, suspect)
