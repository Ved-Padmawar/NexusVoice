use super::*;

fn with(provider: &str, base_url: &str, model: &str, enabled: bool) -> FormatConfig {
    FormatConfig {
        enabled,
        provider: provider.to_string(),
        base_url: base_url.to_string(),
        model: model.to_string(),
        api_key: String::new(),
    }
}

fn cfg(base_url: &str, model: &str, enabled: bool) -> FormatConfig {
    with("ollama", base_url, model, enabled)
}

#[test]
fn is_usable_requires_enabled_url_and_model() {
    assert!(!cfg("http://localhost:1234", "m", false).is_usable()); // disabled
    assert!(!cfg("", "m", true).is_usable()); // no url
    assert!(!cfg("http://localhost:1234", "  ", true).is_usable()); // blank model
    assert!(cfg("http://localhost:1234", "qwen2.5-3b-instruct", true).is_usable());
}

#[test]
fn a_base_url_must_be_http_or_https_with_a_host() {
    assert!(check_base_url(" http://localhost:11434 ").is_ok());
    assert!(check_base_url("https://api.openai.com/v1").is_ok());
    for bad in [
        "",
        "not a url at all",
        "localhost:11434",
        "ftp://host",
        "http://",
    ] {
        assert!(check_base_url(bad).is_err(), "{bad:?} should be rejected");
    }
}

#[test]
fn is_usable_anthropic_does_not_require_base_url() {
    assert!(with("anthropic", "", "claude-sonnet-5", true).is_usable());
}

#[test]
fn endpoint_inserts_v1_when_host_only() {
    // No path beyond host → insert the common /v1 prefix (LM Studio footgun).
    assert_eq!(
        cfg("http://127.0.0.1:1234", "m", true).endpoint(),
        "http://127.0.0.1:1234/v1/chat/completions"
    );
}

#[test]
fn endpoint_appends_when_path_present() {
    assert_eq!(
        cfg("http://localhost:11434/v1", "m", true).endpoint(),
        "http://localhost:11434/v1/chat/completions"
    );
}

#[test]
fn endpoint_uses_as_is_when_already_complete() {
    let url = "https://api.openai.com/v1/chat/completions";
    assert_eq!(cfg(url, "m", true).endpoint(), url);
}

#[test]
fn endpoint_tolerates_trailing_slash_and_whitespace() {
    assert_eq!(
        cfg("  http://localhost:1234/  ", "m", true).endpoint(),
        "http://localhost:1234/v1/chat/completions"
    );
}
