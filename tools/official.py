"""Run the official PICO-8 desktop baseline and reviewed library routes."""
import argparse
from collections import Counter
import hashlib
import os
from pathlib import Path
import shlex
import subprocess
import sys

from audio_probe import CASES
from game_audio import route
from game_inputs import library_routes, routes
from game_video import load_trial
from pico8_capture import DEFAULT, PLAYER, PRIVATE, ROOT

LIBRARY = PRIVATE / 'gameplay/library'
OUTCOMES = ('matched', 'differing', 'blocked')

PILOT = 'pico-frogger'
STEPS = 300


def doctor(binary):
    if sys.platform != 'darwin':
        raise ValueError('the paced desktop baseline requires macOS')
    actual = hashlib.sha256(binary.read_bytes()).hexdigest()
    if actual != PLAYER:
        raise ValueError(f'PICO-8 0.2.7: unexpected SHA-256 {actual}')
    print(f'PICO-8 0.2.7: {actual}', flush=True)
    font = Path(os.environ.get('PICO_FONT', ''))
    if not font.is_absolute() or not font.is_file() or font.stat().st_size != 2048:
        raise ValueError('set PICO_FONT to the absolute path of a matching 2048-byte font')
    print('Font:', hashlib.sha256(font.read_bytes()).hexdigest(), flush=True)
    cases = routes()
    for case_id, case in cases.items():
        route(case_id, case, STEPS if case_id == PILOT else 1)
    print(f'{len(cases)} frozen recordings and cartridge IDs verified', flush=True)


def run(binary, script, *options):
    command = [sys.executable, '-B', ROOT / 'tools' / script, '--binary', binary, *options]
    print('Replay:', shlex.join(map(str, command)), flush=True)
    try:
        result = subprocess.run(command, cwd=ROOT, timeout=1200)
    except (OSError, subprocess.TimeoutExpired) as error:
        print(f'{script} unavailable: {error}', file=sys.stderr)
        return 2
    return result.returncode if result.returncode in (0, 1) else 2


def baseline(binary):
    results = [run(binary, 'signal_run.py')]
    for case in CASES:
        results.append(run(binary, 'audio_probe.py', '--case', case))
    results.append(run(binary, 'game_audio.py', '--case', PILOT, '--steps', str(STEPS)))
    print(f'Official baseline: {OUTCOMES[max(results)]}', flush=True)
    return max(results)


def library(binary, *, check_only):
    video, audio = Counter(), Counter()
    for name, case in library_routes().items():
        folder = LIBRARY / name
        print(f"{name} at observation {case['frame']}: {case['event']}", flush=True)
        try:
            load_trial(folder, expected_case=name)
        except (OSError, EOFError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
            print(f'{name}: blocked ({error})', file=sys.stderr)
            video[2] += 1
            audio[2] += 1
            continue
        if check_only:
            continue
        v = run(binary, 'game_video.py', '--trial', folder, '--host-steps')
        a = run(binary, 'game_audio.py', '--trial', folder, '--case', name, '--full')
        video[v] += 1
        audio[a] += 1
        print(f'{name}: video {OUTCOMES[v]}, PCM {OUTCOMES[a]}', flush=True)
    if check_only:
        print(f'Library input checks: {video[2]} blocked')
        return 2 if video[2] else 0
    for label, counts in [('video', video), ('PCM', audio)]:
        print(f'Library {label}:', ', '.join(f'{counts[i]} {key}' for i, key in enumerate(OUTCOMES)))
    return max(video.keys() | audio.keys())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--doctor', action='store_true')
    parser.add_argument('--binary', type=Path, default=DEFAULT)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    doctor(binary)
    baseline_result = 0 if args.doctor else baseline(binary)
    return max(baseline_result, library(binary, check_only=args.doctor))


if __name__ == '__main__':
    try:
        sys.exit(main())
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(f'Official baseline unavailable: {error}', file=sys.stderr)
        sys.exit(2)
