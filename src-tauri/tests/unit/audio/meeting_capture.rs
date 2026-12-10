use std::collections::VecDeque;

use super::{mix, samples_in, MAX_BACKLOG};

fn queue(samples: &[f32]) -> VecDeque<f32> {
    samples.iter().copied().collect()
}

#[test]
fn a_silent_source_is_padded_and_the_sum_is_kept_in_range() {
    // The mic has the whole window; the loopback delivered nothing, or less.
    let mut mic = queue(&[0.5, 0.25, 0.75, -0.75]);
    let mut system = queue(&[0.5, -0.5]);
    let mixed = mix([&mut mic, &mut system].into_iter(), 4);
    assert_eq!(mixed, [1.0, -0.25, 0.75, -0.75]);
    assert!(mic.is_empty() && system.is_empty());

    let mut idle = VecDeque::new();
    assert_eq!(mix([&mut idle].into_iter(), 3), [0.0; 3]);
}

#[test]
fn audio_beyond_the_window_waits_and_a_runaway_backlog_is_dropped() {
    let mut ahead = queue(&[0.1, 0.2, 0.3]);
    assert_eq!(mix([&mut ahead].into_iter(), 2), [0.1, 0.2]);
    assert_eq!(ahead, [0.3]);

    let cap = samples_in(MAX_BACKLOG);
    let mut fast = VecDeque::from(vec![0.0; cap + 10]);
    mix([&mut fast].into_iter(), 4);
    assert_eq!(fast.len(), cap);
}
