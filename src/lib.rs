//! Native SDK adapter for the PICO-8 cartridge machine.
#![forbid(unsafe_code)]

mod audio;
mod cart;
mod fixed;
mod machine;
#[cfg(feature = "profile")]
pub use runtime::profile;
mod runtime;
mod syntax;

use machine::{Machine, SIZE};
use retroflux_sdk::{
    AvInfo, Button, Control, CoreError, CoreInfo, CoreOption, Emulator, FrameContext, Geometry,
    LoadConfig, LoadContent, PixelFormat, Pixels, Step, Video,
};

/// Each joypad in guest bit order: left, right, up, down, O, X.
pub const BUTTONS: [Control; 6] = [
    Button::Left.control(),
    Button::Right.control(),
    Button::Up.control(),
    Button::Down.control(),
    Button::B.control(),
    Button::A.control(),
];

/// One cartridge, guest program and address space per session.
pub struct Core(Machine);

impl Core {
    fn run(
        &mut self,
        frame: &mut FrameContext<'_>,
        store: impl FnMut(usize, u8, u8),
    ) -> Result<Step, CoreError> {
        let buttons = std::array::from_fn(|port| {
            let mut mask = 0;
            for (i, button) in BUTTONS.into_iter().enumerate() {
                if frame.input(port as u32, button) != 0 {
                    mask |= 1 << i;
                }
            }
            mask
        });
        let audio = self.0.audio_due();
        let mut storage = [0; machine::SAVE_SIZE];
        frame.copy_save_ram_into(&mut storage)?;
        #[cfg(feature = "profile")]
        let store = {
            let mut store = store;
            move |address, before, after| {
                profile::Counter::Writes.add(1);
                store(address, before, after);
            }
        };
        if self.0.step(buttons, store, &mut storage)? {
            frame.copy_save_ram_from(&storage)?;
        }
        if self.0.paced {
            if self.0.paced_audio_due() {
                let mut buffer = [[0; 2]; 2196];
                self.0.paced_audio(&mut buffer);
                frame.write_audio_pairs(&buffer)?;
            }
        } else if audio {
            let mut buffer = [[0; 2]; 735];
            self.0.audio(&mut buffer);
            frame.write_audio_pairs(&buffer)?;
        }
        frame.present(Pixels::Rgb565(&self.0.pixels()))?;
        Ok(Step::Continue)
    }
}

impl Emulator for Core {
    const VIDEO: Video = Video::software(PixelFormat::Rgb565);
    const OPTIONS: &'static [CoreOption] = &[CoreOption::new(
        "pico_audio_clock",
        "Audio callback clock (restart required)",
        "standard",
        &["standard", "paced"],
    )
    .startup_only()];

    // Machine::restore validates into temporaries before replacing live state.
    const ATOMIC_RESTORE: bool = true;
    const STATE_BYTES: usize = machine::STATE_BYTES;
    const SAVE_RAM_BYTES: usize = machine::SAVE_SIZE;
    fn serialize(&self, bytes: &mut [u8]) -> Result<(), CoreError> {
        Ok(self.0.save(bytes)?)
    }
    fn unserialize(&mut self, bytes: &[u8]) -> Result<(), CoreError> {
        Ok(self.0.restore(bytes)?)
    }
    const INFO: CoreInfo = CoreInfo {
        name: env!("CARGO_PKG_NAME"),
        version: env!("CARGO_PKG_VERSION"),
        extensions: &["png"],
        supports_no_content: false,
    };
    fn load(content: LoadContent<'_>, config: LoadConfig<'_>) -> Result<Self, CoreError> {
        let LoadContent::Bytes(bytes) = content else {
            return Err("expected a .p8.png cartridge".into());
        };
        let mut machine = Machine::new(bytes)?;
        machine.paced = config.option("pico_audio_clock") == Some("paced");
        Ok(Self(machine))
    }
    fn av_info(&self) -> AvInfo {
        AvInfo {
            geometry: Geometry {
                width: SIZE as u32,
                height: SIZE as u32,
                aspect_ratio: Some(1.0),
            },
            frames_per_second: 60.,
            sample_rate_hz: 22050.,
        }
    }
    fn run_frame(&mut self, frame: &mut FrameContext<'_>) -> Result<Step, CoreError> {
        self.run(frame, |_, _, _| {})
    }
    fn reset(&mut self) -> Result<(), CoreError> {
        self.0.reset();
        Ok(())
    }
}

#[cfg(feature = "diagnostics")]
impl retroflux_sdk::ObservedEmulator<retroflux_trace::watch::Watch> for Core {
    fn run_observed(
        &mut self,
        frame: &mut FrameContext<'_>,
        watch: &mut retroflux_trace::watch::Watch,
    ) -> Result<Step, CoreError> {
        let target = watch.target();
        if target.region != "ram" || target.offset > 65535 {
            return Err("expected a RAM byte".into());
        }
        watch.begin_frame();
        self.run(frame, |addr, before, after| {
            if addr as u64 == target.offset {
                watch.store(target, target.offset, None, before, after);
            }
        })
    }
}
