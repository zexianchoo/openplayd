"""Output oracle calibration. A successful control reply is never a media test."""
from unittest import TestCase
from unittest.mock import Mock

from . import sender


class Observations(TestCase):
    def test_failed_child_keeps_observations(self):
        child, output, errors = Mock(), Mock(), Mock()
        child.wait.return_value = 1
        output.result.return_value = b'partial'
        errors.result.return_value = b'private'
        report = {}
        with self.assertRaises(ValueError):
            sender.finish((child, 0, output, errors), report)
        self.assertEqual((report['exit'], report['bytes'], report['rebound']), (1, 7, True))
        self.assertNotIn('private', str(report))

    def test_video_teardown_requires_reply_and_eof(self):
        packet = b'\0\0\0\1\x09\x10\0\0\1\x65\x80'
        link = Mock()
        session = b'Session: 0123456789abcdef\r\n'
        replies = [b'RTSP/1.0 200 OK\r\nCSeq: %04d\r\n' % seq + extra + b'Content-Length: 0\r\n\r\n'
                   for seq, extra in enumerate([b'', b'Transport: interleaved=0-1\r\n' + session,
                                                 session, session], 1)]
        for ending in ([b''], replies[-1:] + [b'extra']):
            link.recv.side_effect = replies[:-1] + ending
            with self.assertRaises(ValueError):
                sender.Publisher(link).video(packet, 1)
        link.recv.side_effect = replies + [b'']
        sender.Publisher(link).video(packet, 1)
        self.assertTrue(link.sendall.call_args.args[0].startswith(b'TEARDOWN '))

    def test_healthy_and_planted_video(self):
        clip = sender.pictures(range(8))
        self.assertEqual(sender.observe(clip, clip, sender.FRAME), dict(count=8, first=None))
        for ids in ([0, 1, 2, 2, 4, 5, 6, 7], [0, 1, 2, 4, 5, 6, 7], [0, 1, 2]):
            got = sender.observe(clip, sender.pictures(ids), sender.FRAME)
            self.assertEqual(got['first'], 3)
        self.assertEqual(sender.observe(clip, clip + clip, sender.FRAME)['first'], 8)

    def test_silent_swapped_truncated_and_empty(self):
        a, b = sender.audio(1), sender.audio(2)
        for payload in (bytes(len(a)), b, b''):
            self.assertEqual(sender.observe(a, payload, 4)['first'], 0)
        self.assertEqual(sender.observe(a, a[:-1], 4)['first'], len(a)//4 - 1)
        with self.assertRaises(ValueError):
            sender.observe(b'', b'', 4)

    def test_no_substitution_or_missed_plant(self):
        for actual in (dict(count=8, first=None), dict(count=8, first=4), dict(count=7, first=3)):
            with self.assertRaises(ValueError):
                sender.check(actual, 8, 3)

    def test_no_address_override(self):
        for line in (b'openplayd: RTSP on 0.0.0.0:134\n', b'openplayd: RTSP on 127.0.0.1:0\n',
                     b'openplayd: RTSP on 127.0.0.1:70000\n', b'unrelated\n'):
            with self.assertRaises(ValueError):
                sender.ready(line)
