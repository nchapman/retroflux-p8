"""Validate the public input list without a player or game files."""
import hashlib
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]


def unstable_cases():
    """Official capture disagreements across standard and supplemental routes."""
    cases = json.loads((ROOT / 'suites/gameplay/unstable.json').read_text())
    if not isinstance(cases, dict) or any(
            not re.fullmatch('[a-z0-9-]+', name) or channel not in ('video', 'audio', 'both')
            for name, channel in cases.items()):
        raise ValueError('invalid official capture exclusions')
    return cases


def routes():
    return manifest_routes('suites/gameplay/inputs.json')


def library_routes():
    cases = manifest_routes('suites/gameplay/library.json')
    if cases.keys() & routes().keys():
        raise ValueError('library case shadows a standard route')
    for key, case in cases.items():
        frame, event = case.get('frame'), case.get('event')
        digest = case.get('trial_sha256')
        if (type(frame) is not int or not 1 <= frame <= 3600
                or not isinstance(event, str) or not event.strip()
                or not isinstance(digest, str) or not re.fullmatch('[0-9a-f]{64}', digest)):
            raise ValueError(f'invalid library review: {key}')
    return cases


def manifest_routes(name):
    manifest = ROOT / name
    data = manifest.read_bytes()
    pin = manifest.with_suffix('.sha256').read_text().split()
    if pin != [hashlib.sha256(data).hexdigest(), name]:
        raise ValueError('gameplay input manifest differs from its pin')
    cases = json.loads(data)
    if not isinstance(cases, dict) or not cases:
        raise ValueError('expected a nonempty gameplay input manifest')
    for key, case in cases.items():
        if not re.fullmatch('[a-z0-9-]+', key) or not isinstance(case, dict):
            raise ValueError(f'invalid route: {key}')
        cart = case.get('cart')
        checksum = case.get('checksum')
        if not isinstance(cart, str) or Path(cart).name != cart or not cart.endswith('.p8.png'):
            raise ValueError(f'invalid cartridge name: {key}')
        if not isinstance(checksum, str) or not re.fullmatch('[0-9a-f]{64}', checksum):
            raise ValueError(f'invalid recording checksum: {key}')
    return cases


if __name__ == '__main__':
    print(f'{len(routes())} standard and {len(library_routes())} library entries verified')
