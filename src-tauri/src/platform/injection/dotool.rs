//! Transcript bytes must never become dotool commands after a line break.
pub fn encode(text: &str) -> Result<String, String> {
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
    {
        return Err("transcript contains unsupported control characters".to_string());
    }
    let mut output = String::new();
    let mut data = String::new();
    let mut chars = text.chars().peekable();
    let flush = |output: &mut String, data: &mut String| {
        if !data.is_empty() {
            output.push_str("type ");
            output.push_str(data);
            output.push('\n');
            data.clear();
        }
    };
    while let Some(c) = chars.next() {
        let key = match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                Some("Return")
            }
            '\n' => Some("Return"),
            '\t' => Some("Tab"),
            _ => None,
        };
        if let Some(key) = key {
            flush(&mut output, &mut data);
            output.push_str("key ");
            output.push_str(key);
            output.push('\n');
        } else {
            data.push(c);
            // Stay below bufio.Scanner's 64 KiB limit without splitting UTF-8.
            if data.len() >= 4096 {
                flush(&mut output, &mut data);
            }
        }
    }
    flush(&mut output, &mut data);
    Ok(output)
}

#[cfg(test)]
#[path = "../../../tests/unit/platform/injection/dotool.rs"]
mod tests;
