use tauri::async_runtime::block_on;

use super::*;

#[test]
fn a_dictation_here_interrupts_another_device_and_the_job_even_once_it_is_over() {
    let turns = Turns::new();
    let device = block_on(turns.serve());
    let go = block_on(device.go());
    let job = turns.jobs().mark();
    assert!(!go.interrupted());

    drop(turns.dictate());

    assert!(go.interrupted());
    assert_ne!(turns.jobs().mark(), job);
    assert!(!block_on(device.go()).interrupted());
}

#[test]
fn jobs_wait_for_every_dictation() {
    let turns = Turns::new();
    let device = block_on(turns.serve());
    let here = turns.dictate();
    drop(device);
    assert!(!turns.is_free());
    drop(here);
    block_on(turns.until_free());

    let job = turns.jobs().mark();
    let _device = block_on(turns.serve());
    assert!(!turns.is_free());
    assert_ne!(turns.jobs().mark(), job);
}
