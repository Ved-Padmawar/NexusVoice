//! The two decode paths, picked only by the model's `supports_streaming`:
//!
//! - [`local_agreement`] — single-shot models. Re-decodes a growing window and
//!   confirms text with LocalAgreement-2, trimming at segment boundaries.
//! - [`streaming`] — models that own their session state. Audio is fed in as it
//!   arrives and the model reports what it has committed.
//!
//! Both decode while the user speaks, driven by [`decode_live`];
//! `live_transcript` only shows the words.
//!
//! Both decode in the engine's worker process, so a hung decode ends at its
//! deadline instead of holding up the recording.

mod finish;
mod live;
pub mod local_agreement;
pub mod streaming;

pub use finish::{finish, Outcome, AUDIO_FAILED};
pub use live::{decode_live, follow_16k, Live, LiveAudio, Next, Text};
pub use local_agreement::contains_speech;
pub use streaming::StreamSession;
