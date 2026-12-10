//! Meeting capture: the microphone and, on Windows, the computer's sound,
//! mixed into one 16 kHz mono stream delivered in chunks, so a recording of any
//! length never accumulates here.
//!
//! One thread owns both `!Send` cpal streams. Their callbacks only hand raw
//! samples over; this thread resamples them and, every [`MIX_TICK`], emits the
//! mix up to [`MIX_LATENCY`] behind the wall clock. Pinning the mix to the clock
//! is what keeps it from stalling: a loopback stream delivers nothing while
//! nothing plays, so its share of each chunk is silence.

use std::collections::VecDeque;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait};

use crate::audio::capture::{open_mono_stream, resolve_input_device};
use crate::audio::error::friendly_capture_error;
use crate::audio::StreamResampler;
use crate::sync::lock_recovering;

const SAMPLE_RATE: u32 = 16_000;
/// Supervisor tick: how often the mix is cut and sent on.
const MIX_TICK: Duration = Duration::from_millis(100);
/// How far the mix runs behind the wall clock. A source's callbacks arrive in
/// bursts, so this is what lets a chunk find the audio it needs; a source still
/// short of it by then is silent, and is padded.
const MIX_LATENCY: Duration = Duration::from_millis(300);
/// The most audio a source may hold ahead of the mix. Device clocks differ by a
/// few parts per million; without a cap a fast one would drift the mix out of
/// step over an hour.
const MAX_BACKLOG: Duration = Duration::from_secs(1);

/// Whether the computer's sound can be captured here: Windows only, through
/// WASAPI loopback.
pub const fn system_audio_supported() -> bool {
    cfg!(windows)
}

/// Where a piece of the mix comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioSource {
    Mic,
    System,
}

/// What a capture sends on its channel.
#[derive(Debug)]
pub enum CaptureEvent {
    /// The next stretch of the mix, 16 kHz mono.
    Audio(Vec<f32>),
    /// A source's stream died. Capture goes on, with silence for it.
    Failed {
        source: AudioSource,
        message: String,
    },
}

/// A running capture. Stopping, or dropping it, ends the streams and sends the
/// audio still held before returning.
pub struct MeetingCapture {
    /// Closing it tells the capture thread to finish.
    stop: Option<mpsc::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl MeetingCapture {
    /// Start capturing the microphone `mic` (a saved device id; `None` or a
    /// missing one is the OS default) and, with `system_audio`, the computer's
    /// sound. Fails if a stream will not open, or if system audio is asked for
    /// where [`system_audio_supported`] is false. Events go to `events`; the
    /// capture ends by itself if its receiver is dropped.
    pub fn start(
        mic: Option<&str>,
        system_audio: bool,
        events: mpsc::Sender<CaptureEvent>,
    ) -> Result<Self, String> {
        if system_audio && !system_audio_supported() {
            return Err("Capturing the computer's sound isn't supported on this system.".into());
        }
        let mic = mic.map(str::to_string);
        let (stop, stopped) = mpsc::channel();
        let (opened_tx, opened) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("meeting-capture".into())
            .spawn(move || match open_sources(mic.as_deref(), system_audio) {
                Ok(sources) => {
                    let _ = opened_tx.send(Ok(()));
                    run(sources, &stopped, &events);
                }
                Err(e) => {
                    let _ = opened_tx.send(Err(e));
                }
            })
            .map_err(|e| format!("failed to start the capture thread: {e}"))?;
        // Either the streams opened, or the thread said why they did not.
        let result = opened
            .recv()
            .unwrap_or_else(|_| Err("the capture thread stopped unexpectedly".to_string()));
        let capture = Self {
            stop: Some(stop),
            thread: Some(thread),
        };
        // A failed start still has its thread to join, which dropping does.
        result.map(|()| capture)
    }

    /// End the capture and wait for its last audio to be sent.
    pub fn stop(self) {
        drop(self);
    }
}

impl Drop for MeetingCapture {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            if thread.join().is_err() {
                log::error!("the meeting capture thread panicked");
            }
        }
    }
}

/// One open stream and the audio taken from it.
struct Source {
    kind: AudioSource,
    /// Raw samples at the device's rate, filled by the stream's callback.
    inbox: Arc<Mutex<Vec<f32>>>,
    /// Why the stream ended, set by its error callback.
    failure: Arc<Mutex<Option<String>>>,
    resampler: StreamResampler,
    /// 16 kHz samples not yet mixed.
    queue: VecDeque<f32>,
    /// A failure was sent on.
    reported: bool,
    /// Capturing stops when this drops.
    _stream: cpal::Stream,
}

fn open_sources(mic: Option<&str>, system_audio: bool) -> Result<Vec<Source>, String> {
    let host = cpal::default_host();
    let mut sources = Vec::new();

    let device = resolve_input_device(&host, mic).map_err(|e| friendly_capture_error(&e))?;
    let config = device
        .default_input_config()
        .map_err(|e| friendly_capture_error(&format!("failed to get input config: {e}")))?;
    sources.push(open_source(AudioSource::Mic, &device, config)?);

    if system_audio {
        let device = host
            .default_output_device()
            .ok_or("No speakers were found to capture the computer's sound from.")?;
        let config = device
            .default_output_config()
            .map_err(|e| format!("Couldn't read the speakers' audio format: {e}"))?;
        sources.push(open_source(AudioSource::System, &device, config)?);
    }
    Ok(sources)
}

fn open_source(
    kind: AudioSource,
    device: &cpal::Device,
    config: cpal::SupportedStreamConfig,
) -> Result<Source, String> {
    let resampler = StreamResampler::new(config.sample_rate(), SAMPLE_RATE)?;
    let inbox = Arc::new(Mutex::new(Vec::new()));
    let failure = Arc::new(Mutex::new(None));
    let (fill, fail) = (Arc::clone(&inbox), Arc::clone(&failure));
    let stream = open_mono_stream(
        device,
        config,
        move |mono| lock_recovering(&fill).extend_from_slice(mono),
        move |message| *lock_recovering(&fail) = Some(message),
    )
    .map_err(|e| match kind {
        AudioSource::Mic => friendly_capture_error(&e),
        AudioSource::System => format!("Couldn't capture the computer's sound: {e}"),
    })?;
    Ok(Source {
        kind,
        inbox,
        failure,
        resampler,
        queue: VecDeque::new(),
        reported: false,
        _stream: stream,
    })
}

impl Source {
    /// Move what the callback gathered into the 16 kHz queue.
    fn pull(&mut self) -> Result<(), String> {
        let raw = std::mem::take(&mut *lock_recovering(&self.inbox));
        self.queue.extend(self.resampler.push(&raw)?);
        Ok(())
    }

    /// The failure, once.
    fn take_failure(&mut self) -> Option<String> {
        if self.reported {
            return None;
        }
        let failure = lock_recovering(&self.failure).take()?;
        self.reported = true;
        Some(failure)
    }

    /// End the stream and queue what the resampler still holds.
    fn finish(&mut self) -> Result<(), String> {
        self.pull()?;
        self.queue.extend(self.resampler.finish()?);
        Ok(())
    }
}

/// Mix until `stopped` closes, then send the tail. Returns early if the
/// receiver of `events` is gone.
fn run(
    mut sources: Vec<Source>,
    stopped: &mpsc::Receiver<()>,
    events: &mpsc::Sender<CaptureEvent>,
) {
    let started = Instant::now();
    let mut mixed = 0;
    loop {
        let stopping = matches!(
            stopped.recv_timeout(MIX_TICK),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
        if stopping {
            for source in &mut sources {
                if let Err(e) = source.finish() {
                    log::warn!("the end of the {:?} audio was lost: {e}", source.kind);
                }
            }
        } else {
            for source in &mut sources {
                if let Err(e) = source.pull() {
                    *lock_recovering(&source.failure) = Some(e);
                }
            }
        }
        for source in &mut sources {
            if let Some(message) = source.take_failure() {
                let source = source.kind;
                if events
                    .send(CaptureEvent::Failed { source, message })
                    .is_err()
                {
                    return;
                }
            }
        }
        let due = if stopping {
            // Nothing more comes, so the tail is all that is held.
            sources.iter().map(|s| s.queue.len()).max().unwrap_or(0)
        } else {
            samples_in(started.elapsed().saturating_sub(MIX_LATENCY)).saturating_sub(mixed)
        };
        if due > 0 {
            mixed += due;
            let chunk = mix(sources.iter_mut().map(|s| &mut s.queue), due);
            if events.send(CaptureEvent::Audio(chunk)).is_err() {
                return;
            }
        }
        if stopping {
            return;
        }
    }
}

/// How many 16 kHz samples `elapsed` holds.
#[allow(clippy::cast_possible_truncation)] // an hours-long recording fits usize
fn samples_in(elapsed: Duration) -> usize {
    (elapsed.as_micros() * u128::from(SAMPLE_RATE) / 1_000_000) as usize
}

/// Take `count` samples from each queue, padding a short one with silence, and
/// sum them. A queue left holding more than [`MAX_BACKLOG`] loses its oldest.
fn mix<'a>(queues: impl Iterator<Item = &'a mut VecDeque<f32>>, count: usize) -> Vec<f32> {
    let mut mixed = vec![0.0; count];
    for queue in queues {
        let taken = count.min(queue.len());
        for (slot, sample) in mixed.iter_mut().zip(queue.drain(..taken)) {
            *slot += sample;
        }
        queue.drain(..queue.len().saturating_sub(samples_in(MAX_BACKLOG)));
    }
    for sample in &mut mixed {
        *sample = sample.clamp(-1.0, 1.0);
    }
    mixed
}

#[cfg(test)]
#[path = "../../tests/unit/audio/meeting_capture.rs"]
mod tests;
