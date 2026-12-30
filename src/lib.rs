//! Repacks raw photos as DNG 1.7.1 with lossless JPEG XL, and brings the originals back.
//! Makes small copies with lossy JPEG XL.
//!
//! Everything works on files in memory. The program `rawshrink` in `main.rs` and `cli/` reads and writes them, and
//! uses only what is public here.
//!
//! Layers, each of which knows only the ones below it:
//!
//! - the commands: [`lossless`], [`lossy`], [`restore`], [`compare`], and [`read()`] for the checksum
//! - the parts of a shrunk file: `original`, `shrunk`, `output`, `tiles`, `preview`, `sealed`, `fixed`, `opcodes`
//! - `read`: from a file to its frame of samples
//! - `container`: where a file keeps its sensor data, metadata and previews; `camera`: what it doesn't say
//! - `codec`: coded bytes to samples, and samples back to the same bytes
//! - `layout`: how the sensor data is split into strips or tiles
//! - `tiff`: tag lists
//!
//! [`raw::Raw`] is what they have in common: one frame of samples as the file stores them.

mod camera;
mod codec;
pub mod compare;
mod container;
mod fixed;
mod layout;
pub mod lossless;
pub mod lossy;
mod opcodes;
mod original;
mod output;
mod preview;
pub mod raw;
mod read;
mod repack;
pub mod restore;
mod sealed;
mod shrunk;
mod tiff;
mod tiles;

pub use read::read;
pub use shrunk::{can_be_restored, changed_tags, is_shrunk};
pub use tiles::EncoderSettings;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn err<T>(msg: impl Into<String>) -> Result<T> {
    Err(msg.into().into())
}
