"""Small, bounded, fail-closed JSON records. Do not echo caller-supplied data."""
import json
from pathlib import Path
import re


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def fields(obj, names):
    require(type(obj) is dict and obj.keys() == set(names), 'invalid fields')


def number(value, low=0, high=2**63-1):
    return type(value) is int and low <= value <= high


def digest(value, size=64):
    return type(value) is str and re.fullmatch(f'[0-9a-f]{{{size}}}', value) is not None


def label(value):
    return type(value) is str and re.fullmatch(r'[a-zA-Z0-9][a-zA-Z0-9._+-]{0,79}', value) is not None


def load(path):
    def unique(pairs):
        result = dict(pairs)
        require(len(result) == len(pairs), 'duplicate JSON key')
        return result

    file = Path(path)
    require(file.is_file(), 'not a file')
    with file.open('rb') as stream:
        data = stream.read(8 * 1024 * 1024 + 1)
    require(len(data) <= 8 * 1024 * 1024, 'oversized record')
    return json.loads(data, object_pairs_hook=unique)
