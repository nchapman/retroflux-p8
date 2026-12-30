# PICO-8

Use licensed desktop PICO-8 0.2.7 as the sole correctness oracle. Keep one
Rust machine behind the SDK and libretro export. See [PLAN.md](PLAN.md)
and the [acceptance criteria](ROADMAP.md#gameplay-acceptance).

## Commands

- Run `mise run check` without `PICO_FONT` for public, ROM-free checks.
- Follow [official capture](docs/official-capture.md) for private setup.
  Run `mise run doctor` to check the player, font and frozen inputs, then
  `mise run verify` for the baseline **and** [required library replays](suites/gameplay/README.md#required-library-replays).
  Replaying needs Lab, not a model. This is not the full 25-game audit.

## Conventions

- Check independent official captures for repeatability. Find the first
  difference, add a failing test with an original fixture, fix the shared
  machine and replay. Never special-case a title, weaken comparisons or
  change pins to turn a difference into a pass.
- Report player revision, input digest, matched/differing/blocked counts,
  first mismatch and replay command. Missing or unstable evidence is blocked.
  Check native/export parity, reset, state and save behavior separately.
- For new gameplay recordings use the approved model playtester only. Stop
  if unavailable. Watch and label a pilot before batching; never substitute
  scripted controls or the offline default for gameplay.

## Boundaries

- Observe only: no inspection of the official executable or process memory.
  Retain upstream attribution and file-specific licenses; don't copy code.
- Keep ROMs, saves, recordings, captures, fonts, binaries, private paths,
  endpoints and credentials out of Git. Only run trusted software and
  authorized carts.
