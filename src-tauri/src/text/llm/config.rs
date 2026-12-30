//! The formatter as one request sees it: provider, endpoint and key. Built by
//! `settings` from the saved endpoint of the active provider.

#[derive(Debug, Clone)]
pub struct FormatConfig {
    /// Whether the LLM formatting stage runs.
    pub enabled: bool,
    /// Preset id of the active provider (`"ollama"`, `"openai"`, …).
    pub provider: String,
    /// Base URL up to (not including) `/chat/completions`. Unused by
    /// `anthropic`, which pins its own endpoint.
    pub base_url: String,
    /// Model name/id, e.g. `qwen3:0.6b` or `gpt-4o-mini`.
    pub model: String,
    /// API key. Empty → no `Authorization` header sent (local Ollama default).
    pub api_key: String,
}

impl FormatConfig {
    /// Anthropic speaks its own Messages API; every other provider is
    /// OpenAI-compatible.
    pub fn is_anthropic(&self) -> bool {
        is_anthropic(&self.provider)
    }

    /// Whether the config has the minimum needed to make a request.
    ///
    /// `anthropic` pins its own endpoint (see `llm::anthropic`), so it doesn't
    /// need `base_url` — every other provider is OpenAI-compatible and needs
    /// a valid one (see [`check_base_url`]).
    pub fn is_usable(&self) -> bool {
        if !self.enabled || self.model.trim().is_empty() {
            return false;
        }
        self.is_anthropic() || check_base_url(&self.base_url).is_ok()
    }

    /// Full chat-completions endpoint URL.
    ///
    /// Tolerant of how the user typed `base_url`:
    /// - if it already ends in `/chat/completions`, use it as-is;
    /// - if it has no path beyond the host (e.g. `http://127.0.0.1:1234`),
    ///   insert `/v1` — the common `OpenAI`-compatible prefix that LM Studio,
    ///   Ollama, `OpenAI`, etc. all expect — so a missing `/v1` isn't a footgun;
    /// - otherwise append `/chat/completions` to whatever path was given.
    pub fn endpoint(&self) -> String {
        let base = self.base_url.trim().trim_end_matches('/');

        if base.ends_with("/chat/completions") {
            return base.to_string();
        }

        // Detect whether there's a path after the host. Strip the scheme, then
        // look for a '/' in the remainder.
        let after_scheme = base.split_once("://").map_or(base, |(_, rest)| rest);
        let has_path = after_scheme.contains('/');

        if has_path {
            format!("{base}/chat/completions")
        } else {
            format!("{base}/v1/chat/completions")
        }
    }
}

/// Whether the preset id names Anthropic, for callers that have only the id.
pub fn is_anthropic(provider: &str) -> bool {
    provider == "anthropic"
}

/// Whether `base_url` is an http(s) address with a host, or why not, in words
/// for the settings screen. Anything else fails every request the same way.
pub fn check_base_url(base_url: &str) -> Result<(), &'static str> {
    let base_url = base_url.trim();
    if base_url.is_empty() {
        return Err("Enter the server address, like http://localhost:11434.");
    }
    let usable = reqwest::Url::parse(base_url)
        .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some());
    if usable {
        Ok(())
    } else {
        Err("That base URL isn't valid. Use an address like http://localhost:11434.")
    }
}

/// Whether two base URLs reach the same server: only the path may differ.
pub fn same_server(a: &str, b: &str) -> bool {
    let origin = |url: &str| reqwest::Url::parse(url.trim()).ok().map(|url| url.origin());
    origin(a).is_some_and(|a| Some(a) == origin(b))
}

#[cfg(test)]
#[path = "../../../tests/unit/text/llm/config.rs"]
mod tests;
