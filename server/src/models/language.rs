//! Dictation language codes.

/// Sentinel for "detect per decode".
const AUTO: &str = "auto";

/// Language used when the client names none.
pub const DEFAULT: &str = "en";

/// The primary subtag of a code: `de-DE` → `de`.
pub fn primary_of(code: &str) -> &str {
    code.split(['-', '_']).next().unwrap_or(code)
}

/// Codes that name one language differently across models and benchmarks,
/// folded as @handy-computer/models folds them: Whisper's legacy codes.
const ALIASES: &[(&str, &str)] = &[("tl", "fil"), ("no", "nb"), ("iw", "he"), ("jw", "jv")];

/// The language a code names, to match codes across models: its primary
/// subtag, with an alias folded (`no` → `nb`). Never a code to send a model.
pub fn identity(code: &str) -> &str {
    let primary = primary_of(code);
    ALIASES
        .iter()
        .find(|(alias, _)| *alias == primary)
        .map_or(primary, |(_, to)| to)
}

/// The hint the engine should use; `None` is auto-detect. Codes pass through
/// unchanged — the engine validates them against the loaded model.
pub fn resolve(saved: Option<&str>) -> Option<&str> {
    match saved {
        None => Some(DEFAULT),
        Some(AUTO) => None,
        Some(code) => Some(code),
    }
}
