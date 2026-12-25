use super::*;

#[test]
fn an_address_is_taken_the_way_people_type_it() {
    let at = |address| endpoint(address).map(String::from).ok();
    let lan = Some("http://192.168.1.20:7870/ws".to_string());

    assert_eq!(at("192.168.1.20:7870"), lan);
    assert_eq!(at(" http://192.168.1.20:7870/ "), lan);
    assert_eq!(
        at("https://voice.example.com/gpu"),
        Some("https://voice.example.com/gpu/ws".to_string())
    );
    assert_eq!(at("ftp://192.168.1.20"), None);
    assert_eq!(at(""), None);
}
