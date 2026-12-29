//! FAKE-08 cart.cpp: each PNG pixel carries one byte, including alpha bits.
mod code;

use std::io::Cursor;

pub(crate) struct Cart {
    pub rom: Box<[u8]>,
    pub source: Vec<u8>,
    pub id: blake3::Hash,
}

impl Cart {
    pub fn load(bytes: &[u8]) -> Result<Self, &'static str> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_ignore_text_chunk(true);
        decoder.set_ignore_iccp_chunk(true);
        decoder.set_limits(png::Limits { bytes: 1 << 20 });
        decoder.set_transformations(
            png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
        );
        let mut reader = decoder.read_info().map_err(|_| "invalid PNG header")?;
        let info = reader.info();
        if (info.width, info.height) != (160, 205) || info.animation_control.is_some() {
            return Err("expected a static 160x205 cartridge PNG");
        }
        let mut rgba = vec![0; 160 * 205 * 4];
        let frame = reader
            .next_frame(&mut rgba)
            .map_err(|_| "invalid PNG pixels")?;
        if frame.color_type != png::ColorType::Rgba {
            return Err("expected RGBA cartridge pixels");
        }
        reader.finish().map_err(|_| "incomplete PNG")?;
        let mut data: Vec<_> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| (p[3] << 6) | ((p[0] & 3) << 4) | ((p[1] & 3) << 2) | (p[2] & 3))
            .collect();
        let id = blake3::hash(&data);
        let source = code::decode(&data[0x4300..0x8000])?;
        if source.is_empty() {
            return Err("empty cartridge program");
        }
        data.truncate(0x4300);
        Ok(Self {
            rom: data.into_boxed_slice(),
            source,
            id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Cart;
    use png::ColorType;

    fn image(width: u32, height: u32, color: ColorType, animated: bool) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(color);
        if animated {
            encoder.set_animated(1, 0).unwrap();
        }
        let pixels = vec![1; (width * height) as usize * color.samples()];
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
        bytes
    }

    #[test]
    fn only_static_cartridge_dimensions_are_accepted() {
        assert!(Cart::load(&image(160, 205, ColorType::Rgba, false)).is_ok());
        for (width, height, animated) in [(159, 205, false), (160, 206, false), (160, 205, true)] {
            let bytes = image(width, height, ColorType::Rgba, animated);
            assert_eq!(
                Cart::load(&bytes).err(),
                Some("expected a static 160x205 cartridge PNG")
            );
        }
    }

    #[test]
    fn grayscale_pixels_cannot_supply_independent_rgb_bits() {
        for color in [ColorType::Grayscale, ColorType::GrayscaleAlpha] {
            let bytes = image(160, 205, color, false);
            assert_eq!(
                Cart::load(&bytes).err(),
                Some("expected RGBA cartridge pixels")
            );
        }
    }
}
