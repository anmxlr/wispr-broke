#[derive(Clone, Default, PartialEq, Eq)]
pub struct Preview {
    pub settled: String,
    pub pending: String,
}

impl Preview {
    pub fn is_empty(&self) -> bool {
        self.settled.is_empty() && self.pending.is_empty()
    }

    pub fn cleanup(raw: &str, cleaned: &str) -> Self {
        let cleaned = cleaned.trim_start();
        let settled = cleaned.trim_end();
        let Some(last) = settled.split_whitespace().next_back() else {
            return Self {
                settled: String::new(),
                pending: raw.to_owned(),
            };
        };
        let count = settled.split_whitespace().count();
        let words: Vec<&str> = raw.split_whitespace().collect();
        let expected = count.saturating_sub(1);
        let normalized = normalized_word(last);
        let complete = cleaned.ends_with(char::is_whitespace)
            || last.ends_with(|ch: char| !ch.is_alphanumeric() && ch.is_ascii());
        let nearest = words
            .iter()
            .enumerate()
            .skip(expected.saturating_sub(3))
            .take(7)
            .filter_map(|(index, word)| {
                let word = normalized_word(word);
                let exact = word == normalized;
                let prefix = !complete && word.starts_with(&normalized);
                (!normalized.is_empty() && (exact || prefix)).then_some((
                    !exact,
                    index.abs_diff(expected),
                    index,
                    exact,
                ))
            })
            .min();
        let tail = match nearest {
            Some((_, _, index, false)) => {
                let word = words[index];
                let count = normalized.chars().count();
                let rest = word
                    .char_indices()
                    .filter(|(_, ch)| ch.is_alphanumeric() || matches!(ch, '\'' | '’'))
                    .nth(count)
                    .map_or("", |(offset, _)| &word[offset..]);
                let following = words[index + 1..].join(" ");
                match (rest.is_empty(), following.is_empty()) {
                    (false, false) => format!("{rest} {following}"),
                    (false, true) => rest.to_owned(),
                    (true, false) => format!(" {following}"),
                    (true, true) => String::new(),
                }
            }
            matched => {
                let skip = matched.map_or(count, |(_, _, index, _)| index + 1);
                if skip >= words.len() {
                    String::new()
                } else {
                    format!(" {}", words[skip..].join(" "))
                }
            }
        };
        Self {
            settled: settled.to_owned(),
            pending: tail,
        }
    }
}

fn normalized_word(word: &str) -> String {
    word.chars()
        .filter(|&ch| ch.is_alphanumeric() || matches!(ch, '\'' | '’'))
        .flat_map(|ch| {
            if ch == '’' {
                '\''.to_lowercase()
            } else {
                ch.to_lowercase()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_keeps_unprocessed_words_without_repeating_completed_words() {
        let raw = "please send send the notes by friday";
        assert_eq!(Preview::cleanup(raw, "").pending, raw);
        let preview = Preview::cleanup(raw, "Please send the");
        assert_eq!(preview.settled, "Please send the");
        assert_eq!(preview.pending, " notes by friday");
    }

    #[test]
    fn cleanup_keeps_the_unwritten_suffix_of_a_partial_word() {
        let preview = Preview::cleanup("bring the café notes", "Bring the ca");
        assert_eq!(preview.pending, "fé notes");
    }
}
