//! Recording and delivery: capture while the user speaks, then decode, clean
//! up, save and paste the transcript.

pub mod events;
mod finalize;
pub mod recorder;
mod workers;

pub use recorder::{RecordError, Recorder};
