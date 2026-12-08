use super::RecordingBuffer;

#[test]
fn reads_across_block_boundaries_stay_in_order() {
    // At 1 Hz a block holds 30 samples, so 70 samples span three blocks.
    let mut buf = RecordingBuffer::default();
    buf.reset(1);
    buf.extend((0u16..70).map(f32::from));

    let tail: Vec<f32> = (25u16..70).map(f32::from).collect();
    assert_eq!(buf.copy_from(25), tail);
    assert_eq!(buf.copy_from(70), Vec::<f32>::new());

    let all: Vec<f32> = (0u16..70).map(f32::from).collect();
    assert_eq!(buf.take(), all);
    assert!(buf.is_empty());
}
