//! One release pass for Lab's profile capture. Never time a counter build.
mod support;
use native_retroflux_p8::{BUTTONS, Core};
use retroflux_sdk::{Content, CoreError, Step};
use retroflux_test_host::profile as worker;
use retroflux_test_host::{CountingHost, TestHost, bench, conformance::Frame};
use serde_json::{Value, json};
use std::io::{self, BufRead};

const LIMIT: usize = 3600;

fn input(mask: u8) -> Frame {
    // The recording wire format starts with P1's little-endian joypad bits.
    let mut pad = 0u16;
    for (bit, button) in BUTTONS.into_iter().enumerate() {
        pad |= u16::from((mask >> bit) & 1) << button.id;
    }
    let mut frame = Frame::default();
    frame.0[..2].copy_from_slice(&pad.to_le_bytes());
    frame
}

fn measure(content: Content<'_>, route: &[Frame], skip: usize) -> Result<Value, CoreError> {
    let mut player = TestHost::<Core>::load_counting(content)?;
    #[cfg(not(feature = "profile"))]
    let mut times = Vec::with_capacity(route.len() - skip);
    #[cfg(feature = "profile")]
    let mut counters = std::collections::BTreeMap::<_, Vec<_>>::new();

    for (i, mut frame) in route.iter().copied().enumerate() {
        let (session, services) = player.parts_with_input(&mut frame);
        let mut host = std::hint::black_box(services);
        #[cfg(feature = "profile")]
        if i == skip {
            native_retroflux_p8::profile::take(); // Exclude load and pre-roll.
        }
        #[cfg(not(feature = "profile"))]
        let start = std::time::Instant::now();
        let step = session.step(&mut host)?;
        #[cfg(not(feature = "profile"))]
        let elapsed = start.elapsed();
        if step != Step::Continue {
            return Err(format!("unexpected shutdown at step {}", i + 1).into());
        }
        if i < skip {
            continue;
        }
        #[cfg(not(feature = "profile"))]
        times.push(elapsed.as_nanos().max(1));
        #[cfg(feature = "profile")]
        for (name, count) in checked_counts(native_retroflux_p8::profile::take())? {
            let series = counters.entry(name).or_default();
            if series.len() != i - skip {
                return Err(format!("duplicate or missing counter {name}").into());
            }
            series.push(count);
        }
    }
    #[cfg(feature = "profile")]
    return Ok(json!({"counters": counters}));
    #[cfg(not(feature = "profile"))]
    Ok(json!({"ns": times}))
}

#[cfg(feature = "profile")]
fn checked_counts(counts: Vec<(&'static str, u64)>) -> Result<Vec<(&'static str, u64)>, CoreError> {
    for (counter, prefix) in [("cpu.dispatch", "dist.cpu.op."), ("api.calls", "dist.api.")] {
        let mut buckets = counts
            .iter()
            .filter(|(k, _)| k.starts_with(prefix))
            .map(|(_, n)| *n);
        let first = buckets.next().ok_or("missing distribution")?;
        if !counts.contains(&(counter, first + buckets.sum::<u64>())) {
            return Err(format!("{prefix} buckets must partition {counter}").into());
        }
    }
    Ok(counts)
}

#[derive(serde::Deserialize)]
struct Workload {
    project: String,
    cases: [Route; 1],
}

#[derive(serde::Deserialize)]
struct Route {
    suite: String,
    id: String,
    frames: usize,
    content_id: String,
    recording_checksum: String,
    content: Option<std::path::PathBuf>,
    masks: Option<Vec<u8>>,
}

impl Route {
    fn load(&self) -> Result<(Vec<u8>, Vec<Frame>), CoreError> {
        if !(1..=LIMIT).contains(&self.frames) {
            return Err("expected 1-3600 steps".into());
        }
        let (cart, route) = match (self.suite.as_str(), &self.content, &self.masks) {
            ("synthetic", None, None) if self.id == "draw" && self.frames >= 120 => (
                support::cart(b"function _draw() cls(1) pset(64,64,8) end"),
                vec![Frame::default(); self.frames],
            ),
            ("standard", Some(path), Some(masks))
                if masks.len() == self.frames && masks.iter().all(|&m| m < 64) =>
            {
                (
                    std::fs::read(path)?,
                    masks.iter().copied().map(input).collect(),
                )
            }
            _ => return Err("expected draw or a complete route of six-bit P1 masks".into()),
        };
        let id = blake3::Hasher::new().update(&[1]).update(&cart).finalize();
        if id.to_hex().as_str() != self.content_id {
            return Err("cartridge differs from verified route".into());
        }
        Ok((cart, route))
    }
}

// Lab uses positional windows for ordinary passes and a two-line handshake for sampling.
fn arguments(args: &[&str]) -> Result<(usize, Option<usize>, Option<usize>), CoreError> {
    worker::positional(args, cfg!(feature = "profile"))
}

#[test]
fn sample_arguments_match_lab_protocol() {
    let mut args = vec!["--mode", "sample", "--first", "2", "--repeat", "3"];
    if cfg!(feature = "profile") {
        assert!(arguments(&args).is_err());
    } else {
        assert_eq!(arguments(&args).unwrap(), (2, None, Some(3)));
        args.extend(["--frames", "4"]);
        assert_eq!(arguments(&args).unwrap(), (2, Some(4), Some(3)));
    }
    args[5] = "0";
    assert!(arguments(&args).is_err());
}

fn sample_step(player: &mut CountingHost<Core>, mut input: Frame) -> Result<(), CoreError> {
    let (session, services) = player.parts_with_input(&mut input);
    if session.step(&mut std::hint::black_box(services))? != Step::Continue {
        return Err("unexpected shutdown during sampling".into());
    }
    Ok(())
}

// Lab recognizes this non-generic symbol even without a Rust demangler.
#[inline(never)]
fn profile_window(player: &mut CountingHost<Core>, frames: &[Frame]) -> Result<(), CoreError> {
    for &frame in frames {
        sample_step(player, frame)?;
    }
    Ok(())
}

fn sample(
    stdin: &mut impl BufRead,
    content: Content<'_>,
    frames: &[Frame],
    skip: usize,
    repeat: usize,
) -> Result<(), CoreError> {
    worker::sample(stdin, io::stdout().lock(), repeat, frames.len(), |_| {
        let mut player = TestHost::<Core>::load_counting(content)?;
        for &frame in &frames[..skip] {
            sample_step(&mut player, frame)?;
        }
        profile_window(&mut player, &frames[skip..])
    })
}

fn main() -> Result<(), CoreError> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (first, frames, repeat) = arguments(&args.iter().map(String::as_str).collect::<Vec<_>>())?;
    let mut stdin = io::stdin().lock();
    let line = worker::workload_line(&mut stdin, (64 << 10) - 1)?;
    let Workload {
        project,
        cases: [case],
    } = serde_json::from_slice(&line)?;
    if project != env!("CARGO_PKG_NAME") {
        return Err("wrong workload project".into());
    }
    let (cart, route) = case.load()?;
    let std::ops::Range { start: skip, end } = worker::window(first, frames, route.len())?;
    let content = Content::Bytes(&cart);
    if let Some(repeat) = repeat {
        return sample(&mut stdin, content, &route[..end], skip, repeat);
    }
    let mut result = measure(content, &route[..end], skip)?;
    // Verify the whole route independently, including any steps after the window.
    result["digest"] = json!(bench::replay_digest::<Core>("profile", content, &route)?);
    result["name"] = json!(format!("{}/{}", case.suite, case.id));
    result["content_id"] = json!(case.content_id);
    result["recording_checksum"] = json!(case.recording_checksum);
    result["first"] = json!(first);
    println!("{result}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use retroflux_sdk::host::InputSource;

    #[cfg(feature = "profile")]
    #[test]
    fn counters_exclude_pre_roll_and_previous_passes() -> Result<(), CoreError> {
        let cart = support::cart(b"function _draw() cls(1) end");
        let route = [Frame::default(); 9];
        let content = Content::Bytes(&cart);
        let full = measure(content, &route, 0)?;
        let window = measure(content, &route, 3)?;
        for (name, series) in full["counters"].as_object().unwrap() {
            assert_eq!(
                window["counters"][name].as_array().unwrap(),
                &series.as_array().unwrap()[3..]
            );
        }
        Ok(())
    }

    #[cfg(feature = "profile")]
    #[test]
    fn one_draw_counts_fused_math_and_device_work_once() -> Result<(), CoreError> {
        let cart = support::cart(
            br#"
            poke(0x3200,225,14) poke(0x3241,8,0,1) sfx(0)
            function _draw()
                local x=-4
                cls(1) rectfill(0,0,abs(x),2,7) spr(1,8,8)
            end
        "#,
        );
        let capture = measure(Content::Bytes(&cart), &[Frame::default(); 3], 0)?;
        let rows = &capture["counters"];
        for (total, prefix) in [("cpu.dispatch", "dist.cpu.op."), ("api.calls", "dist.api.")] {
            for step in 0..3 {
                let sum: u64 = rows
                    .as_object()
                    .unwrap()
                    .iter()
                    .filter(|(key, _)| key.starts_with(prefix))
                    .map(|(_, series)| series[step].as_u64().unwrap())
                    .sum();
                assert_eq!(rows[total][step], sum);
            }
        }
        assert_eq!(rows["cpu.dispatch"][0], 0);
        assert_eq!(rows["audio.frames"], json!([735, 0, 735]));
        assert_eq!(rows["audio.sfx_samples"][2], 735);
        assert_eq!(rows["video.clear_pixels"][2], 128 * 128);
        assert_eq!(rows["video.paint_pixels"][2], 15);
        assert_eq!(rows["video.blit_pixels"][2], 64);
        assert_eq!(rows["vm.fused_math"][2], 1);
        for group in ["graphics", "shape", "sprite", "math"] {
            assert_eq!(rows[format!("dist.api.{group}")][2], 1);
        }
        assert_eq!(rows["api.calls"][2], 4);
        assert!(rows["bus.writes"][2].as_u64().unwrap() >= 8192);
        assert!(rows["cpu.cycles"][2].as_u64().unwrap() > 128);
        Ok(())
    }

    #[cfg(feature = "profile")]
    #[test]
    fn refuses_unpartitioned_counts() {
        assert!(checked_counts(vec![("cpu.dispatch", 2), ("dist.cpu.op.call", 1)]).is_err());
        assert!(
            checked_counts(vec![
                ("cpu.dispatch", 1),
                ("dist.cpu.op.call", 1),
                ("api.calls", 0)
            ])
            .is_err()
        );
    }

    #[test]
    fn standard_route_requires_matching_cart_and_complete_six_bit_masks() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), b"probe").unwrap();
        let mut route = Route {
            suite: "standard".into(),
            id: "probe".into(),
            frames: 2,
            content: Some(file.path().into()),
            masks: Some(vec![0, 63]),
            content_id: blake3::hash(b"\x01probe").to_string(),
            recording_checksum: "0".repeat(64),
        };
        assert_eq!(route.load().unwrap().1.len(), 2);
        for invalid in [vec![0], vec![0, 64]] {
            route.masks = Some(invalid);
            assert!(route.load().is_err());
        }
        route.masks = Some(vec![0, 1]);
        std::fs::write(file.path(), b"changed").unwrap();
        assert!(route.load().is_err());
    }

    #[test]
    fn frozen_masks_reach_the_sdk_buttons() {
        for mask in 0..64 {
            let frame = input(mask);
            for (bit, button) in BUTTONS.into_iter().enumerate() {
                assert_eq!(frame.state(0, button), i16::from((mask >> bit) & 1));
                assert_eq!(frame.state(1, button), 0);
            }
        }
    }
}
