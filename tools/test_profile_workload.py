"""ROM-free checks for the P8-specific Lab workload adapter."""
import unittest

from profile_workload import select


class ProfileWorkloadTests(unittest.TestCase):
    def test_draw_replays_at_least_120_steps_and_includes_pre_roll(self):
        self.assertEqual(select(None, 1, None)['frames'], 120)
        self.assertEqual(select('draw', 2, 3)['frames'], 120)
        self.assertEqual(select(None, 2, None)['frames'], 121)
        self.assertEqual(select(None, 3600, 1)['frames'], 3600)

    def test_invalid_window_or_missing_case_cannot_fall_back_to_draw(self):
        for first, frames in [(0, 3), (1, 0), (3600, 2)]:
            with self.assertRaises(ValueError):
                select(None, first, frames)
        with self.assertRaisesRegex(ValueError, 'unknown gameplay case'):
            select('missing-case', 1, 1)


if __name__ == '__main__':
    unittest.main()
