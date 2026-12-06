use super::keysym_for;

#[test]
fn latin1_maps_to_its_codepoint() {
    assert_eq!(keysym_for('A'), 0x41);
    assert_eq!(keysym_for(' '), 0x20);
}

#[test]
fn beyond_latin1_uses_the_unicode_offset() {
    assert_eq!(keysym_for('€'), 0x0100_20AC);
    assert_eq!(keysym_for('क'), 0x0100_0915);
}
