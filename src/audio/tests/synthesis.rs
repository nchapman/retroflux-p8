use super::{Audio, SONG, SOUND, square};
use crate::audio::{RATE, channel::Controls, synth::Voice};

fn wave(instrument: u8, filters: u8, phase: f32) -> f32 {
    let mut voice = Voice::default();
    voice.instrument = instrument;
    voice.filters = filters;
    voice.phase = phase;
    voice.key = 63; // Keep noise below clipping when comparing modulation depths.
    voice.volume = 1.0;
    voice.output(&mut Default::default(), 1.0)
}

#[test]
fn detune_adds_a_half_level_companion_at_the_selected_pitch() {
    // Bit 1 keeps the reference oscillator on the filtered path without detune.
    for (instrument, detune, ratio) in [
        (0, 8, 3.0 / 4.0),
        (0, 16, 3.0 / 2.0),
        (7, 8, 0.98),
        (1, 8, 200.0 / 199.0),
        (2, 16, 400.0 / 199.0),
    ] {
        for phase in [0.125, 0.625, 0.9375, 1.25] {
            let primary = wave(instrument, 2, phase);
            let companion = wave(instrument, 2, phase * ratio);
            assert_eq!(wave(instrument, detune, phase), primary + companion / 2.0);
        }
    }
}

#[test]
fn detuned_organ_has_a_second_organ_peak_unless_buzz_replaces_it() {
    let sample = |filters, secondary| {
        let mut voice = Voice::default();
        voice.instrument = 5;
        voice.filters = filters;
        voice.phase = 0.125; // Primary zero crossing.
        voice.secondary = secondary;
        voice.volume = 1.0;
        voice.output(&mut Default::default(), 1.0)
    };
    for detune in [8, 16] {
        assert!(sample(detune, 16384) > sample(detune, 49152));
        assert!(sample(detune, 49152) > 0.0);
        assert_eq!(sample(detune, 8192), 0.0);
        assert_eq!(sample(detune | 4, 0), sample(detune | 4, 32767));
        assert!(sample(detune | 4, 32767) < 0.0);
        assert!(sample(detune | 4, 32768) > 0.0);
    }
}

#[test]
fn buzz_changes_wave_shape_and_duty_cycle() {
    // The tilted peak moves later; the triangle picks up some of that tilt.
    assert!(wave(1, 2, 0.875) > wave(1, 2, 0.975));
    assert!(wave(1, 4, 0.875) < wave(1, 4, 0.975));
    assert!(wave(0, 4, 0.25) < wave(0, 2, 0.25));
    assert!(wave(0, 4, 0.75) > wave(0, 2, 0.75));
    assert!(wave(4, 2, 0.28) > 0.0);
    assert!(wave(4, 4, 0.28) < 0.0);
    // Buzz biases alternate saw cycles, but adds a half-cycle ripple to phaser.
    assert!(wave(2, 4, 0.25) > wave(2, 4, 1.25));
    assert_eq!(wave(2, 4, 0.25), wave(2, 4, 2.25));
    let ripple = |p| wave(7, 4, p) - wave(7, 2, p);
    assert!(ripple(0.0) > 0.0 && ripple(0.25) < 0.0 && ripple(0.5) > 0.0);
}

#[test]
fn filtered_noise_modulation_reverses_at_the_saw_edge() {
    for phase in [0.25, 0.75] {
        let dry = wave(6, 4, phase);
        assert_ne!(dry, 0.0);
        assert_eq!(
            wave(6, 6, phase),
            if phase < 0.5 { dry / 2.0 } else { -dry / 2.0 }
        );
    }
}

// Tap a single channel before the pair compressor changes its PCM levels.
fn samples(ram: &[u8], count: usize) -> Vec<i32> {
    let mut audio = Audio::default();
    let channel = &mut audio.channels[0];
    channel.launch(0, 0.0, 0.0, false);
    let controls = Controls::read(ram, 0);
    (0..count)
        .map(|_| channel.sample(ram, &controls, &audio.music, &mut audio.noise, false))
        .collect()
}

#[test]
fn distortion_quantizes_the_attack_and_only_high_bit_biases_negative_pcm() {
    let mut ram = square();
    let dry = samples(&ram, 128);
    assert!(dry.iter().any(|&x| x > 4096));
    assert!(dry.iter().any(|&x| (-4096..0).contains(&x)));
    for mask in [1, 16, 17] {
        ram[0x5f42] = mask;
        for (x, wet) in dry.iter().zip(samples(&ram, dry.len())) {
            let bin = x / 4096 - i32::from(mask == 16 && *x < 0);
            assert_eq!(wet, bin * (i32::from(i16::MAX) / 7));
        }
    }
}

// Estimate pitch from falling edges, away from attacks and note boundaries.
fn pitch(ram: &[u8], start: usize, len: usize) -> f64 {
    let pcm = samples(ram, start + len);
    let edges: Vec<_> = pcm[start..]
        .windows(2)
        .enumerate()
        .filter_map(|(i, pair)| (pair[0] > 0 && pair[1] < 0).then_some(i))
        .collect();
    assert!(edges.len() >= 2);
    RATE * (edges.len() - 1) as f64 / (edges.last().unwrap() - edges[0]) as f64
}

#[test]
fn filtered_pulse_slides_linearly_in_frequency_and_volume() {
    let mut ram = square();
    ram[SOUND..SOUND + 4].copy_from_slice(&[33, 3, 45, 0x1f]);
    ram[SOUND + 64] = 2;
    ram[SOUND + 67] = 2;
    let note = 8 * 183;
    let middle = note + note / 2;
    let pcm = samples(&ram, 2 * note);
    // A pulse has constant magnitude, so its envelope can be read directly.
    let level = |i: usize| pcm[i].abs();
    assert!(level(note) < level(middle) && level(middle) < level(2 * note - 1));
    assert!((level(middle) * 2 - level(note) - level(2 * note - 1)).abs() < 5);
    assert!((pitch(&ram, middle - 150, 300) - 660.0).abs() < 10.0);
}

#[test]
fn filtered_saw_pitch_tracks_vibrato_arpeggio_and_octave_down() {
    let mut ram = square();
    ram[SOUND..SOUND + 4].copy_from_slice(&[128 | 33, 14, 128 | 45, 14]);
    ram[SOUND + 64] = 2;
    ram[SOUND + 1] = 0x2e;
    assert!(pitch(&ram, 180, 350) > 442.0);
    assert!(pitch(&ram, 1100, 350) < 438.0);
    ram[SOUND + 1] = 0x6e;
    assert!((pitch(&ram, 550, 170) - 880.0).abs() < 10.0);
    ram[SOUND + 1] = 0x7e;
    assert!((pitch(&ram, 550, 170) - 440.0).abs() < 10.0);
    ram[0x5f40] = 16;
    assert!((pitch(&ram, 200, 500) - 220.0).abs() < 2.0);
}

#[test]
fn legacy_pending_music_wraps_at_song_time_and_discards_expired_tracks() {
    let mut ram = square();
    ram[SONG..SONG + 4].copy_from_slice(&[0, 64, 64, 64]);
    ram[SOUND + 2..SOUND + 4].copy_from_slice(&[33 | 192, 14]);
    ram[SOUND + 65..SOUND + 68].copy_from_slice(&[2, 1, 4]);
    ram[SOUND + 68 + 65] = 1;
    let mut audio = Audio::default();
    audio.call(&ram, "music", &[0]);
    audio.music.tick = 38.0; // Note 19 wraps to note 1; the faster track has ended.
    audio.channels[0].pending = Some(0);
    audio.channels[1].pending = Some(1);
    let mut old = serde_json::to_value(&audio).unwrap();
    old.as_object_mut().unwrap().remove("tracks");
    let mut restored: Audio = serde_json::from_value(old).unwrap();
    let mut pcm = [[0; 2]; 64];
    restored.render_into(&ram, &mut pcm);
    assert!(pcm.iter().any(|frame| frame[0] != 0));
    let track = &restored.tracks[0];
    assert!(track.music);
    assert_eq!(track.main.id, Some(0));
    assert_eq!(track.main.position.floor(), 1.0);
    assert_eq!(restored.tracks[1].main.id, None);
    assert!(restored.tracks.iter().all(|ch| ch.pending.is_none()));
}
