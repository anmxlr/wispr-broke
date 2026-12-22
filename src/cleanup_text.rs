use anyhow::{Result, ensure};

// Keep one line per request: a blank line is a model stop sequence.
// Reserve room for the generated text in the server's 2048-token context.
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
