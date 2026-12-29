"""Select one P8 fixture or pinned standard route for Lab's native capture."""
import argparse
import json
import subprocess
import sys

from game_inputs import routes


# BLAKE3 content ID of the generated draw cart, rechecked by the native probe.
DRAW = '47bf8b8ce5c379f05511e8943f151fa0cb531831963fb10f5c100cf23a0279eb'


def select(case_id, first, frames):
    if case_id in (None, 'draw'):
        end = first - 1 + (120 if frames is None else frames)
        if not 1 <= first <= end <= 3600:
            raise ValueError('window must fit steps 1-3600')
        return dict(suite='synthetic', id='draw', frames=max(120, end),
                    content_id=DRAW, recording_checksum='0' * 64)
    case = routes().get(case_id)
    if case is None:
        raise ValueError('unknown gameplay case')
    # No oracle packages or private inputs are needed for the generated fixture.
    from game_audio import route
    from blake3 import blake3
    path, cart, inputs, checksum = route(case_id, case, None)
    masks = list(bytes.fromhex(inputs.decode('ascii')))
    return dict(suite='standard', id=case_id, frames=len(masks), content=str(path), masks=masks,
                content_id=blake3(b'\x01' + cart).hexdigest(), recording_checksum=checksum)


def main():
    parser = argparse.ArgumentParser(add_help=False, allow_abbrev=False)
    parser.add_argument('--case')
    parser.add_argument('--first', type=int, default=1)
    parser.add_argument('--frames', type=int)
    args, _ = parser.parse_known_args()
    if any(flag in sys.argv[1:] for flag in ('-h', '--help')):
        return
    case = select(args.case, args.first, args.frames)
    print(json.dumps(dict(project='retroflux-p8', cases=[case])))


if __name__ == '__main__':
    try:
        main()
    except (OSError, ValueError, KeyError, ImportError, subprocess.SubprocessError) as error:
        sys.exit(f'profile workload: {error}')
