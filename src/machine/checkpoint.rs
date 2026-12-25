//! Bound both sides of the large-heap fallback. Use one encoder regardless of
//! which compression backends the frontend enables in its other dependencies.
use miniz_oxide::{
    DataFormat, MZFlush, MZStatus,
    deflate::{CompressionLevel, core::CompressorOxide, stream::deflate},
};
use std::io::{self, BufWriter, Write};

pub(super) const MAX_JSON: usize = 16 * 1024 * 1024;

struct Encoder<'a> {
    compressor: CompressorOxide,
    output: &'a mut [u8],
    written: usize,
    remaining: usize,
}

impl Write for Encoder<'_> {
    fn write(&mut self, input: &[u8]) -> io::Result<usize> {
        if input.len() > self.remaining {
            return Err(io::Error::other("guest state exceeds capacity"));
        }
        let result = deflate(
            &mut self.compressor,
            input,
            &mut self.output[self.written..],
            MZFlush::None,
        );
        if result.status.is_err() || result.bytes_consumed != input.len() {
            return Err(io::Error::other("compressed state exceeds capacity"));
        }
        self.written += result.bytes_written;
        self.remaining -= input.len();
        Ok(input.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn compress(
    state: &impl serde::Serialize,
    output: &mut [u8],
) -> Result<usize, &'static str> {
    let mut encoder = Encoder {
        compressor: CompressorOxide::with_format_and_level(
            DataFormat::Zlib,
            CompressionLevel::BestSpeed,
        ),
        output,
        written: 0,
        remaining: MAX_JSON,
    };
    // Batch the serializer's tiny writes without materializing the expanded heap.
    let mut writer = BufWriter::new(&mut encoder);
    serde_json::to_writer(&mut writer, state).map_err(|_| "guest state exceeds capacity")?;
    writer
        .into_inner()
        .map_err(|_| "compressed state exceeds capacity")?;
    let result = deflate(
        &mut encoder.compressor,
        &[],
        &mut encoder.output[encoder.written..],
        MZFlush::Finish,
    );
    if result.status != Ok(MZStatus::StreamEnd) {
        return Err("compressed state exceeds capacity");
    }
    Ok(encoder.written + result.bytes_written)
}

#[cfg(test)]
mod tests {
    use super::super::{COMPRESSED, Machine, PLAYERS, RAM_END, SAVE_SIZE, STATE_BYTES, support};

    #[test]
    fn save_rejects_wrong_buffer_sizes_without_writing() {
        let machine = Machine::new(&support::cart(b"cls(8)")).unwrap();
        for size in [STATE_BYTES - 1, STATE_BYTES + 1] {
            let mut bytes = vec![0xa5; size];
            assert_eq!(machine.save(&mut bytes), Err("wrong state length"));
            assert!(bytes.iter().all(|&b| b == 0xa5));
        }
    }

    #[test]
    fn invalid_payloads_with_valid_checksums_leave_running_state_intact() {
        let cart = support::cart(b"cls(8) flip() cls(1) flip()");
        let mut machine = Machine::new(&cart).unwrap();
        let mut before = vec![0; STATE_BYTES];
        machine.save(&mut before).unwrap();
        let cold = serde_json::to_value(&machine.state).unwrap();
        let mut storage = [0; SAVE_SIZE];
        for _ in 0..2 {
            machine
                .step([0; PLAYERS], |_, _, _| {}, &mut storage)
                .unwrap();
        }
        let mut live = vec![0; STATE_BYTES];
        machine.save(&mut live).unwrap();
        // Use cold RAM and a different program phase so a partial restore is visible.
        let mut reject = |header: &[u8], data: &[u8], size: u32, error| {
            let (payload, checksum) = before.split_at_mut(STATE_BYTES - 32);
            payload[..4].copy_from_slice(header);
            payload[RAM_END..RAM_END + 4].copy_from_slice(&size.to_le_bytes());
            payload[RAM_END + 4..][..data.len()].copy_from_slice(data);
            checksum.copy_from_slice(blake3::hash(payload).as_bytes());
            assert_eq!(machine.restore(&before), Err(error));
            let mut after = vec![0; STATE_BYTES];
            machine.save(&mut after).unwrap();
            assert!(after == live, "partial restore after {error}");
        };
        reject(super::super::VERSION, &[], u32::MAX, "invalid state size");
        reject(COMPRESSED, b"bad", 3, "invalid compressed state");
        for (field, value, error) in [
            ("/frames", serde_json::json!(2), "invalid frame phase"),
            (
                "/audio/music/tick",
                serde_json::json!(f64::NAN.to_bits()),
                "invalid state data",
            ),
            (
                "/audio/channels/0/effects/delay",
                serde_json::json!([]),
                "invalid state data",
            ),
        ] {
            let mut state = cold.clone();
            *state.pointer_mut(field).unwrap() = value;
            let data = serde_json::to_vec(&state).unwrap();
            reject(super::super::VERSION, &data, data.len() as u32, error);
        }
        machine
            .step([0; PLAYERS], |_, _, _| {}, &mut storage)
            .unwrap();
        assert_eq!(machine.pixels()[0][0], 0x194a);
    }

    #[test]
    fn incomplete_stream_is_not_a_checkpoint() {
        let mut output = [0; 64];
        let used = super::compress(&42, &mut output).unwrap();
        assert!(super::compress(&42, &mut output[..used - 1]).is_err());
    }
}
