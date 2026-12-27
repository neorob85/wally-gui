//! H.264 decoder of the cameras: the hardware one of the tablet if there is one, otherwise the CPU (`ffmpeg`).

use crate::ffmpeg;
#[cfg(feature = "kms")]
use crate::mfc;
pub use crate::ffmpeg::Frame;

pub enum Decoder {
    #[cfg(feature = "kms")]
    Hardware(mfc::Decoder),
    Software(ffmpeg::Decoder),
}

impl Decoder {
    pub fn new() -> Result<Decoder, String> {
        // The fallback applies only if the hardware is missing: if it is there but fails, the error must be shown.
        #[cfg(feature = "kms")]
        if mfc::present() {
            return mfc::Decoder::new().map(Decoder::Hardware);
        }
        ffmpeg::Decoder::new().map(Decoder::Software)
    }

    pub fn send(&mut self, data: &[u8]) -> Result<(), String> {
        match self {
            #[cfg(feature = "kms")]
            Decoder::Hardware(d) => d.send(data),
            Decoder::Software(d) => d.send(data),
        }
    }

    pub fn receive(&mut self, wait_ms: i32, latest: bool) -> Result<Option<Frame>, String> {
        match self {
            #[cfg(feature = "kms")]
            Decoder::Hardware(d) => Ok(d.receive(wait_ms, latest)?.map(|f| Frame { width: f.width, height: f.height, rgba: f.rgba })),
            Decoder::Software(d) => d.receive(wait_ms, latest),
        }
    }
}
