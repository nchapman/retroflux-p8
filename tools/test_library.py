"""ROM-free tests of the required library gate with real Lab recordings."""
from contextlib import redirect_stdout
import hashlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image

import game_inputs
import official
import official_playtest as play


class LibraryTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.library = root / 'library'
        self.folder = self.library / 'jump'
        self.folder.mkdir(parents=True)
        self.enterContext(patch.object(game_inputs, 'ROOT', root))
        self.enterContext(patch.object(official, 'LIBRARY', self.library))
        self.output = self.enterContext(redirect_stdout(io.StringIO()))
        self.manifest('inputs', {'standard': dict(cart='other.p8.png', checksum='0' * 64)})
        cart = self.folder / 'jump.p8.png'
        cart.write_bytes(b'test cartridge')
        checksum = play.save_inputs(self.folder, cart.read_bytes(), bytes([4, 4]))
        image = self.folder / 'review.tiff'
        Image.new('RGB', (128, 128)).save(image)
        trial = dict(case='jump', model=play.MODEL, player_sha256=play.PLAYER,
                     capture='screens', choices=['up', 'idle'], moves=['up'], hold=2,
                     recording_checksum=checksum, steps_per_update=2,
                     rgb_sha256=play.pico.frame_hashes(image, 1))
        self.report = self.folder / 'trial.json'
        self.report.write_text(json.dumps(trial))
        self.case = dict(cart=cart.name, checksum=checksum, frame=1, event='Jump',
                         trial_sha256=hashlib.sha256(self.report.read_bytes()).hexdigest())
        self.manifest('library', {'jump': self.case})

    def manifest(self, name, cases):
        filename = f'suites/gameplay/{name}.json'
        path = game_inputs.ROOT / filename
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(cases))
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        path.with_suffix('.sha256').write_text(f'{digest}  {filename}\n')

    def test_doctor_checks_review_recording_and_full_screen_stack(self):
        def check():
            return official.library(Path('unused'), check_only=True)

        self.assertEqual(check(), 0)
        for change in [dict(frame=2), dict(checksum='1' * 64), dict(trial_sha256='2' * 64)]:
            with self.subTest(change=change):
                self.manifest('library', {'jump': self.case | change})
                self.assertEqual(check(), 2)
        self.manifest('library', {'jump': self.case})
        Image.new('RGB', (128, 128), 'red').save(self.folder / 'review.tiff')
        self.assertEqual(check(), 2)

    def test_reject_shadowing_invalid_event_and_unpinned_manifest(self):
        for key, change in [('standard', {}), ('jump', dict(frame=True)), ('jump', dict(event=' '))]:
            self.manifest('library', {key: self.case | change})
            with self.assertRaises(ValueError):
                game_inputs.library_routes()
        self.manifest('library', {'jump': self.case})
        (game_inputs.ROOT / 'suites/gameplay/library.json').write_text('{}')
        with self.assertRaisesRegex(ValueError, 'pin'):
            game_inputs.library_routes()

    def test_run_both_channels_after_red_and_keep_blockers_separate(self):
        real_run = subprocess.run
        commands = []

        def capture(command, **kwargs):
            if command[0] == 'sh':
                return real_run(command, **kwargs)
            commands.append(command)
            return subprocess.CompletedProcess(command, int('--host-steps' in command))

        with patch.object(subprocess, 'run', side_effect=capture):
            binary = Path('alternate-player')
            self.assertEqual(official.library(binary, check_only=False), 1)
            self.assertEqual(len(commands), 2)
            self.assertIn('--host-steps', commands[0])
            self.assertIn('--full', commands[1])
            for command in commands:
                self.assertEqual(command[command.index('--binary') + 1], binary)
            self.manifest('library', {'missing': self.case, 'jump': self.case})
            self.assertEqual(official.library(binary, check_only=False), 2)
        self.assertIn('Library video: 0 matched, 1 differing, 1 blocked', self.output.getvalue())
        self.assertIn('Library PCM: 1 matched, 0 differing, 1 blocked', self.output.getvalue())
