use crate::preview::Preview;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub phrase: String,
    pub replacement: String,
}

#[derive(Clone)]
pub struct Matcher(Vec<(Vec<String>, String)>);

pub(crate) fn word(s: &str) -> &str {
    s.trim_matches(|c: char| ".,!?;:\"()[]“”‘’".contains(c))
}

impl Matcher {
    pub fn new(entries: &[Snippet]) -> Self {
        let mut rules = Vec::new();
        for entry in entries {
            let words: Vec<_> = entry
                .phrase
                .split_whitespace()
                .map(|w| word(w).to_lowercase())
                .collect();
            if !words.is_empty()
                && !words.iter().any(String::is_empty)
                && !entry.replacement.trim().is_empty()
            {
                rules.push((words, entry.replacement.clone()));
            }
        }
        rules.sort_by_key(|(words, _)| std::cmp::Reverse(words.len()));
        Self(rules)
    }

    pub fn find(&self, words: &[String]) -> Option<(usize, &str)> {
        self.0
            .iter()
            .find(|(phrase, _)| words.starts_with(phrase))
            .map(|(phrase, value)| (phrase.len(), value.as_str()))
    }

    // Match the original tokens once so inserted text can never trigger another rule.
    pub fn expand(&self, source: &str, boundary: usize) -> (String, usize, Vec<&str>) {
        let mut used = Vec::new();
        if self.0.is_empty() {
            return (source.to_owned(), boundary, used);
        }
        let words: Vec<_> = source
            .split_whitespace()
            .map(|token| {
                let w = word(token);
                let start = w.as_ptr() as usize - source.as_ptr() as usize;
                (start, start + w.len(), w.to_lowercase())
            })
            .collect();
        let mut out = String::new();
        let (mut index, mut cursor, mut split) = (0, 0, boundary);
        while index < words.len() {
            let Some((phrase, value)) = self.0.iter().find(|(phrase, _)| {
                words[index..].len() >= phrase.len()
                    && phrase.iter().zip(&words[index..]).all(|(a, b)| a == &b.2)
            }) else {
                index += 1;
                continue;
            };
            // A standalone trigger inserts exactly its value, without ASR punctuation.
            if index == 0 && phrase.len() == words.len() {
                let split = if boundary >= words.last().unwrap().1 {
                    value.len()
                } else {
                    0
                };
                return (value.clone(), split, vec![value.as_str()]);
            }
            let start = words[index].0;
            index += phrase.len();
            let end = words[index - 1].1;
            out.push_str(&source[cursor..start]);
            if start < boundary && boundary < end {
                split = out.len();
            }
            out.push_str(value);
            if end <= boundary {
                split = out.len() + boundary - end;
            }
            used.push(value.as_str());
            cursor = end;
        }
        out.push_str(&source[cursor..]);
        (out, split, used)
    }

    pub fn preview(&self, mut p: Preview) -> Preview {
        if self.0.is_empty() {
            return p;
        }
        let boundary = p.settled.len();
        p.settled.push_str(&p.pending);
        let (mut settled, split, _) = self.expand(&p.settled, boundary);
        let pending = settled.split_off(split);
        Preview { settled, pending }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn matcher() -> Matcher {
        Matcher::new(
            &[
                ("my", "short"),
                ("my email", "me@example.org"),
                ("my site", "example.org"),
                ("signature", "My email\nThank you"),
            ]
            .map(|(phrase, replacement)| Snippet {
                phrase: phrase.into(),
                replacement: replacement.into(),
            }),
        )
    }
    #[test]
    fn longest_phrase_preserves_boundaries_and_never_recurses() {
        assert_eq!(
            matcher()
                .expand("Send MY   email, my site! Sammy signature", 0)
                .0,
            "Send me@example.org, example.org! Sammy My email\nThank you"
        );
    }
    #[test]
    fn footer_preserves_indentation_blank_lines_and_trailing_whitespace() {
        let footer = "\n  Regards,\n  Alex  Lee\n\n  Engineering  \n";
        let matcher = Matcher::new(&[Snippet {
            phrase: "email footer".into(),
            replacement: footer.into(),
        }]);
        assert_eq!(matcher.expand("Email footer.", 0).0, footer);
        let preview = matcher.preview(Preview {
            settled: "Thanks! email".into(),
            pending: " footer".into(),
        });
        assert_eq!(preview.settled, "Thanks! ");
        assert_eq!(preview.pending, footer);
        assert_eq!(
            matcher.expand("Thanks! email footer", 0).0,
            format!("Thanks! {footer}")
        );
    }

    #[test]
    fn standalone_email_is_literal() {
        assert_eq!(matcher().expand("My email.", 0).0, "me@example.org");
    }
    #[test]
    fn preview_handles_a_phrase_across_the_live_boundary() {
        let p = matcher().preview(Preview {
            settled: "Hi my".into(),
            pending: " email".into(),
        });
        assert_eq!(p.settled, "Hi ");
        assert_eq!(p.pending, "me@example.org");
    }
}
