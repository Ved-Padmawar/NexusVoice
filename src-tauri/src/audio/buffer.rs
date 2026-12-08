//! The recording in progress, stored in fixed-size blocks.
//!
//! The capture callback appends under the buffer lock. A single growing `Vec`
//! copied the whole recording every time it outgrew its capacity, stalling the
//! callback ~4 ms at one minute and ~15 ms at four, past a WASAPI period.
//! Blocks never move, so a full one only costs allocating the next.

/// How much audio one block holds. Most dictations fit in the first.
const BLOCK_SECS: usize = 30;

#[derive(Default)]
pub struct RecordingBuffer {
    blocks: Vec<Vec<f32>>,
    /// Samples per block at the current rate.
    block_len: usize,
    len: usize,
}

impl RecordingBuffer {
    /// Empty the buffer for a recording at `rate` Hz, its first block allocated.
    pub fn reset(&mut self, rate: usize) {
        self.block_len = (rate * BLOCK_SECS).max(1);
        self.blocks = vec![Vec::with_capacity(self.block_len)];
        self.len = 0;
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn extend(&mut self, samples: impl IntoIterator<Item = f32>) {
        for sample in samples {
            match self.blocks.last_mut() {
                Some(block) if block.len() < self.block_len => block.push(sample),
                _ => {
                    let mut block = Vec::with_capacity(self.block_len.max(1));
                    block.push(sample);
                    self.blocks.push(block);
                }
            }
            self.len += 1;
        }
    }

    /// The samples from `start` on, as contiguous slices.
    pub fn slices_from(&self, start: usize) -> impl Iterator<Item = &[f32]> {
        let mut offset = 0;
        self.blocks.iter().filter_map(move |block| {
            let block_start = offset;
            offset += block.len();
            let skip = start.saturating_sub(block_start).min(block.len());
            (skip < block.len()).then(|| &block[skip..])
        })
    }

    /// A copy of the samples from `start` on.
    pub fn copy_from(&self, start: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.len.saturating_sub(start));
        for slice in self.slices_from(start) {
            out.extend_from_slice(slice);
        }
        out
    }

    /// The whole recording, leaving the buffer empty. Free for one block.
    pub fn take(&mut self) -> Vec<f32> {
        let all = if self.blocks.len() == 1 {
            self.blocks.pop().unwrap_or_default()
        } else {
            self.copy_from(0)
        };
        self.blocks.clear();
        self.len = 0;
        all
    }
}

#[cfg(test)]
#[path = "../../tests/unit/audio/buffer.rs"]
mod tests;
