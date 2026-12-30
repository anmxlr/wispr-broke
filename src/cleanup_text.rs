use anyhow::{Result, ensure};

// Keep one line per request: a blank line is a model stop sequence.
// Reserve room for the generated text in the server's 1536-token context.
pub const CHUNK_BYTES: usize = 768;
pub const RETRY_BYTES: usize = 240;

#[derive(Debug)]
pub struct Rejected(pub &'static str);

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Rejected {}

// Qwen emits a reasoning block before the answer, including blank lines.
// Hide the entire block even while the response is still streaming.
fn visible_text(reply: &str) -> Option<&str> {
    const OPEN: &str = "<think>";
    const CLOSE: &str = "</think>";
    let mut text = reply.trim_start();
    // ASCII folding preserves byte offsets, including for multilingual answers.
    let lower = text.to_ascii_lowercase();
    let mut remaining = lower.as_str();
    while let Some(body) = remaining.strip_prefix(OPEN) {
        let (reason, tail) = body.split_once(CLOSE)?;
        if reason.contains(OPEN) {
            return None;
        }
        remaining = tail.trim_start();
        text = &text[text.len() - remaining.len()..];
    }
    // Reject orphan tags and streaming fragments anywhere in the answer.
    if remaining.is_empty()
        || remaining.contains("<think")
        || remaining.contains("</think")
        || remaining.rfind('<').is_some_and(|i| {
            OPEN.starts_with(&remaining[i..]) || CLOSE.starts_with(&remaining[i..])
        })
    {
        return None;
    }
    Some(text)
}

#[cfg(windows)]
pub fn answer(reply: &str) -> Option<&str> {
    visible_text(reply).filter(|text| !"EMPTY".starts_with(text.trim_end()))
}

pub fn checked_answer<'a>(raw: &'a str, reply: &'a str) -> Option<&'a str> {
    let text = visible_text(reply)?.trim_end();
    // Short acknowledgements can be classified as filler. Never paste a
    // no-output marker over a user's words.
    if text == "EMPTY" {
        return Some(raw);
    }
    let original = raw.chars().count();
    let rewritten = text.chars().count();
    (rewritten > 0
        && rewritten * 5 >= original * 2
        && rewritten * 5 <= original * 11 + 200
        && !text.contains("<|"))
    .then_some(text)
}

fn next_piece(text: &str, retry: bool) -> &str {
    let limit = if retry { RETRY_BYTES } else { CHUNK_BYTES };
    let head = &text[..text.floor_char_boundary(limit.min(text.len()))];
    let line = head.split(['\r', '\n']).next().unwrap_or_default();
    if retry {
        // Similar sentences in lists can be collapsed into one by the model.
        if let Some((i, _)) = line.char_indices().find(|&(i, ch)| {
            ch.is_whitespace() && line[..i].ends_with(['.', '?', '!', ';', '\u{0964}'])
        }) {
            return &line[..i];
        }
    }
    if line.len() < head.len() || text.len() <= limit {
        return line.trim_end();
    }
    let end = line
        .char_indices()
        .rev()
        .filter(|(i, ch)| *i > 0 && ch.is_whitespace())
        .map(|(i, _)| i)
        .find(|&i| i >= limit / 3 && line[..i].ends_with(['.', '?', '!', ';', '\u{0964}']))
        .or_else(|| line.rfind(char::is_whitespace));
    // Don't cut a URL or identifier in half.
    let end = end
        .or_else(|| text.find(char::is_whitespace))
        .unwrap_or(text.len());
    text[..end].trim_end()
}

pub fn rewrite(
    raw: &str,
    mut preview: impl FnMut(&str),
    mut generate: impl FnMut(&str, bool, &mut dyn FnMut(&str)) -> Result<String>,
) -> Result<String> {
    let mut output = String::with_capacity(raw.len());
    let mut rest = raw;
    let mut retry_left: usize = 0;
    while !rest.is_empty() {
        let trimmed = rest.trim_start();
        let spaces = rest.len() - trimmed.len();
        output.push_str(&rest[..spaces]);
        rest = trimmed;
        retry_left = retry_left.saturating_sub(spaces);
        if rest.is_empty() {
            break;
        }
        let retry = retry_left > 0;
        let pending = if retry { &rest[..retry_left] } else { rest };
        let piece = next_piece(pending, retry);
        if piece.len() > CHUNK_BYTES || !piece.contains(char::is_alphanumeric) {
            output.push_str(piece);
        } else {
            let result = generate(piece, retry, &mut |partial| {
                if output.is_empty() {
                    preview(partial);
                } else {
                    preview(&format!("{output}{partial}"));
                }
            });
            match result {
                Ok(cleaned) => output.push_str(&cleaned),
                Err(err) if !retry && err.is::<Rejected>() => {
                    retry_left = piece.len();
                    continue;
                }
                Err(err) => return Err(err),
            }
        }
        rest = &rest[piece.len()..];
        retry_left = retry_left.saturating_sub(piece.len());
    }
    ensure!(!output.trim().is_empty(), "No text available");
    preview(&output);
    Ok(output)
}

// A bounded, recording-local memo for complete, validated cleanup pieces.
// Do not hold a lock during inference or reuse a partial prefix as final text.
#[derive(Default, Clone)]
pub struct Pieces(std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<(String, String)>>>);
impl Pieces {
    pub fn resolve(
        &self,
        text: &str,
        retry: bool,
        generate: impl FnOnce() -> Result<String>,
    ) -> Result<String> {
        if retry {
            return generate();
        }
        if let Ok(cache) = self.0.lock()
            && let Some((_, answer)) = cache.iter().find(|(source, _)| source == text)
        {
            return Ok(answer.clone());
        }
        let answer = generate()?;
        if let Ok(mut cache) = self.0.lock() {
            if cache.len() >= 32 {
                cache.pop_front();
            }
            cache.push_back((text.to_owned(), answer.clone()));
        }
        Ok(answer)
    }
}

#[cfg(test)]
mod piece_tests {
    use super::*;
    #[test]
    fn incomplete_markers_are_never_accepted_even_for_short_input() {
        for text in [
            "<think>",
            "</think>",
            "Hi<think",
            "Hi </thi",
            "<think>x<think>y</think>Z",
            "<THINK>unfinished",
            "Hi<think>x</think>",
            "<think>\n\n</think>",
        ] {
            assert!(checked_answer("hi", text).is_none());
        }
        assert_eq!(
            checked_answer("hi", " <THINK>notes</THINK>\n<think></think>\nHi!"),
            Some("Hi!")
        );
        assert_eq!(checked_answer("x", "x < 4"), Some("x < 4"));
    }

    #[test]
    fn malformed_first_attempt_retries_without_publishing_the_block() {
        let mut seen = vec![];
        let mut flags = vec![];
        let output = rewrite(
            "hey",
            |s| seen.push(s.to_owned()),
            |source, retry, _| {
                flags.push(retry);
                let reply = if retry { "Hey!" } else { "<think>" };
                checked_answer(source, reply)
                    .map(str::to_owned)
                    .ok_or_else(|| Rejected("no answer").into())
            },
        )
        .unwrap();
        assert_eq!(flags, [false, true]);
        assert_eq!(output, "Hey!");
        assert_eq!(seen, ["Hey!"]);
    }

    #[test]
    fn changing_the_tail_only_rewrites_that_piece() {
        let memo = Pieces::default();
        let mut calls = vec![];
        for raw in ["hello\nwor", "hello\nworld"] {
            let out = rewrite(
                raw,
                |_| {},
                |part, retry, _| {
                    memo.resolve(part, retry, || {
                        calls.push(part.to_owned());
                        Ok(part.to_uppercase())
                    })
                },
            )
            .unwrap();
            assert_eq!(out, raw.to_uppercase());
        }
        assert_eq!(calls, ["hello", "wor", "world"]);
        assert!(
            memo.resolve("hello", true, || anyhow::bail!("must retry"))
                .is_err()
        );
        assert!(
            memo.resolve("Hello", false, || anyhow::bail!("case changed"))
                .is_err()
        );
    }
}
