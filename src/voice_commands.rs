//! Pure, per-hypothesis dictation formatting. Commands never send keystrokes.
use crate::{
    preferences::Preferences,
    preview::Preview,
    snippets::{self, Snippet},
};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, ops::Range, sync::OnceLock};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    pub enabled: bool,
    pub strict: bool,
    pub punctuation: bool,
    pub formatting: bool,
    pub editing: bool,
    pub capitalize: bool,
    pub spacing: bool,
    pub preview: bool,
    pub disabled: Vec<String>,
    pub triggers: HashMap<String, String>,
    pub custom: Vec<Snippet>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: true,
            strict: false,
            punctuation: true,
            formatting: true,
            editing: true,
            capitalize: true,
            spacing: true,
            preview: true,
            disabled: vec![],
            triggers: HashMap::new(),
            custom: vec![],
        }
    }
}

#[derive(Deserialize)]
struct Definition {
    id: String,
    group: String,
    label: String,
    phrases: String,
}
#[derive(Clone)]
struct Rule {
    words: Vec<String>,
    command: &'static Definition,
}
#[derive(Clone)]
pub struct Formatter {
    options: Options,
    rules: HashMap<String, Vec<Rule>>,
    snippets: snippets::Matcher,
    custom: snippets::Matcher,
    // Shared only by the live and final formatters for one recording.
    prepared: std::sync::Arc<std::sync::Mutex<Option<(String, Formatted)>>>,
}

fn mention(prev: &str, next: &str, id: &str) -> bool {
    matches!(
        prev,
        "word" | "say" | "said" | "called" | "command" | "type" | "pronounce" | "spell"
    ) || (matches!(
        prev,
        "a" | "an" | "the" | "this" | "that" | "my" | "your" | "each" | "another"
    ) && !matches!(
        id,
        "quote" | "open" | "hash" | "capital" | "upper" | "lower" | "literal"
    )) || match id {
        "period" => {
            matches!(
                prev,
                "jurassic" | "time" | "trial" | "grace" | "menstrual" | "short" | "long"
            ) || next == "of"
        }
        "space" => {
            matches!(
                prev,
                "outer" | "disk" | "free" | "empty" | "more" | "storage" | "enough"
            ) || matches!(next, "station" | "bar" | "between" | "travel")
        }
        "dot" => matches!(prev, "red" | "blue" | "green" | "polka"),
        "undo" | "redo" => matches!(next, "it" | "that" | "the" | "my" | "your" | "this"),
        "quote" => {
            matches!(prev, "price" | "favorite" | "favourite")
                || matches!(next, "from" | "for" | "by" | "of")
        }
        "line" | "paragraph" => next == "of",
        _ => false,
    }
}

#[derive(Clone, Default)]
pub struct Formatted {
    pub text: String,
    split: usize,
    protected: Vec<Range<usize>>,
    pub commanded: bool,
}
impl Formatted {
    pub fn accepts(&self, cleaned: &str) -> bool {
        if self.commanded && self.text.matches('\n').count() != cleaned.matches('\n').count() {
            return false;
        }
        self.protected
            .iter()
            .try_fold(cleaned, |tail, r| {
                tail.split_once(&self.text[r.clone()]).map(|(_, rest)| rest)
            })
            .is_some()
    }
    pub fn literal_only(&self) -> bool {
        self.protected.first() == Some(&(0..self.text.len()))
    }
}

#[derive(Clone, Default)]
struct Buffer {
    result: Formatted,
    join: bool,
    caps: bool,
    case: &'static str,
    number: usize,
    literal: bool,
}
impl Buffer {
    fn cut(&mut self, end: usize) {
        self.result.text.truncate(end);
        self.result.split = self.result.split.min(end);
        self.result.protected.retain(|r| r.start < end);
        if let Some(last) = self.result.protected.last_mut() {
            last.end = last.end.min(end);
        }
    }
    fn push(&mut self, s: &str, protect: bool) {
        let start = self.result.text.len();
        self.result.text.push_str(s);
        if protect && !s.is_empty() {
            if let Some(last) = self.result.protected.last_mut()
                && last.end == start
            {
                last.end = self.result.text.len();
            } else {
                self.result.protected.push(start..self.result.text.len());
            }
        }
    }
    fn gap(&mut self, gap: &str) {
        if !self.join
            && !self.result.text.is_empty()
            && !self.result.text.ends_with(char::is_whitespace)
        {
            self.push(gap, false)
        }
        self.join = false;
    }
    fn word(&mut self, s: &str, gap: &str, auto: bool) {
        let joined = self.join;
        if joined {
            // Keep both sides of an explicitly joined token intact during cleanup.
            let text = &self.result.text;
            let left = text.split_whitespace().next_back().unwrap_or("");
            if !left.is_empty() && !text.ends_with(char::is_whitespace) {
                let start = text.len() - left.len();
                if let Some(last) = self.result.protected.last_mut()
                    && last.end >= start
                {
                    last.start = last.start.min(start);
                    last.end = text.len();
                } else {
                    self.result.protected.push(start..text.len());
                }
            }
        }
        self.gap(gap);
        let case = std::mem::take(&mut self.case);
        if self.literal || s.contains("://") || s.contains('@') || s.starts_with('\u{60}') {
            self.push(s, true);
            return;
        }
        let styled = match case {
            "lower" => s.to_lowercase(),
            "upper" => s.to_uppercase(),
            _ if self.caps => s.to_uppercase(),
            _ if case == "capital"
                || (auto && !joined && self.result.text.ends_with(['.', '!', '?', '।'])) =>
            {
                let mut chars = s.chars();
                chars
                    .next()
                    .into_iter()
                    .flat_map(char::to_uppercase)
                    .chain(chars)
                    .collect()
            }
            _ => {
                self.push(s, joined);
                return;
            }
        };
        self.push(&styled, true)
    }
    fn remove(&mut self, id: &str) {
        let body = self
            .result
            .text
            .trim_end()
            .trim_end_matches(['.', '!', '?', '।', ',', ';', ':']);
        let mark = |c: char| {
            matches!(c, '.' | '!' | '?' | '।' | '\n')
                || (id == "scratch" && matches!(c, ',' | ';' | ':'))
        };
        let last = body.rfind(char::is_whitespace).unwrap_or(0);
        let end = if id == "delete" {
            last
        } else {
            body.rmatch_indices(mark)
                .next()
                .map_or(if id == "sentence" { 0 } else { last }, |(i, c)| {
                    i + c.len()
                })
        };
        self.cut(body[..end].trim_end_matches([' ', '\t']).len());
        self.join = false;
        self.case = "";
    }

    fn command(&mut self, def: &'static Definition, gap: &str, opts: &Options) {
        let id = def.id.as_str();
        let cap = if opts.capitalize { "capital" } else { "" };
        match id {
            "line" | "paragraph" | "bullet" | "numbered" | "next" | "end" => {
                if id == "paragraph" {
                    self.push("\n\n", true)
                } else if id == "line"
                    || (!self.result.text.is_empty() && !self.result.text.ends_with('\n'))
                {
                    self.push("\n", true)
                }
                match id {
                    "bullet" => {
                        self.number = 0;
                        self.push("• ", true);
                    }
                    "next" | "numbered" => {
                        self.number = if id == "next" { self.number + 1 } else { 1 };
                        self.push(&format!("{}. ", self.number), true);
                    }
                    "end" | "paragraph" => self.number = 0,
                    _ => {}
                }
                self.join = true;
                self.case = cap;
            }
            "tab" | "space" => {
                self.push(if id == "tab" { "\t" } else { " " }, true);
                self.join = true;
            }
            "join" => self.join = true,
            "capital" | "upper" | "lower" => self.case = id,
            "caps" | "normal" => self.caps = id == "caps",
            "literalOn" | "literalOff" => self.literal = id == "literalOn",
            "delete" | "scratch" | "sentence" => self.remove(id),
            "clear" => *self = Self::default(),
            _ => {
                let left = matches!(id, "quote" | "open" | "hash" | "dash" | "and");
                let tight = matches!(
                    id,
                    "dot" | "hyphen" | "underscore" | "slash" | "backslash" | "at"
                );
                if opts.spacing && !left && !matches!(id, "close" | "unquote") {
                    let end = self
                        .result
                        .text
                        .trim_end_matches([',', '.', '!', '?', ':', ';', '।'])
                        .len();
                    if self.result.protected.last().is_none_or(|r| r.end <= end) {
                        self.cut(end);
                    }
                }
                if left || !opts.spacing {
                    self.gap(gap);
                }
                self.push(&def.label, true);
                self.join = opts.spacing && (tight || matches!(id, "open" | "quote" | "hash"));
                if matches!(id, "period" | "question" | "exclamation") {
                    self.case = cap;
                }
            }
        }
    }
}

impl Formatter {
    #[cfg(test)]
    pub fn new(p: &Preferences) -> Self {
        Self::from_options(p.voice_commands.clone(), &p.snippets)
    }
    pub fn for_dictation(p: &Preferences, root: &std::path::Path) -> Self {
        let mut f = Self::from_options(p.voice_commands.clone(), &p.snippets);
        if p.learn_corrections {
            let mut entries = p.snippets.clone();
            entries.extend(
                crate::corrections::rules(root, p.auto_corrections)
                    .into_iter()
                    .filter(|entry| {
                        let words: Vec<_> = entry
                            .phrase
                            .split_whitespace()
                            .map(str::to_lowercase)
                            .collect();
                        !(0..words.len()).any(|i| {
                            f.rules.contains_key(&words[i])
                                || f.snippets.find(&words[i..]).is_some()
                                || f.custom.find(&words[i..]).is_some()
                        })
                    }),
            );
            f.snippets = snippets::Matcher::new(&entries);
        }
        f
    }
    pub fn from_options(options: Options, snippets: &[Snippet]) -> Self {
        static CATALOG: OnceLock<Vec<Definition>> = OnceLock::new();
        let mut rules: HashMap<String, Vec<Rule>> = HashMap::new();
        if options.enabled {
            let defs = CATALOG.get_or_init(|| {
                serde_json::from_str(include_str!("../ui/src/voiceCommands.json"))
                    .expect("bundled commands")
            });
            for def in defs {
                let active = match def.group.as_str() {
                    "punctuation" => options.punctuation,
                    "formatting" => options.formatting,
                    "editing" => options.editing,
                    _ => true,
                };
                if !active || options.disabled.contains(&def.id) {
                    continue;
                }
                for phrase in options
                    .triggers
                    .get(&def.id)
                    .unwrap_or(&def.phrases)
                    .split('|')
                {
                    let words: Vec<_> = phrase
                        .split_whitespace()
                        .map(|w| snippets::word(w).to_lowercase())
                        .collect();
                    if !words.is_empty() && !words.iter().any(String::is_empty) {
                        rules.entry(words[0].clone()).or_default().push(Rule {
                            words,
                            command: def,
                        });
                    }
                }
            }
            for group in rules.values_mut() {
                group.sort_by_key(|r| std::cmp::Reverse(r.words.len()));
            }
        }
        Self {
            prepared: Default::default(),
            custom: snippets::Matcher::new(&options.custom),
            options,
            rules,
            snippets: snippets::Matcher::new(snippets),
        }
    }

    fn find(&self, words: &[String]) -> Option<&Rule> {
        self.rules
            .get(words.first()?)?
            .iter()
            .find(|r| words.starts_with(&r.words))
    }

    pub fn preview(&self, mut p: Preview) -> Preview {
        if self.options.enabled && !self.options.preview {
            return self.snippets.preview(p);
        }
        let boundary = p.settled.len();
        p.settled.push_str(&p.pending);
        let result = self.render(&p.settled, boundary);
        let preview = Preview {
            settled: result.text[..result.split].into(),
            pending: result.text[result.split..].into(),
        };
        if let Ok(mut prepared) = self.prepared.lock() {
            *prepared = Some((p.settled, result));
        }
        preview
    }

    pub fn finish(&self, text: &str) -> Formatted {
        if let Ok(mut slot) = self.prepared.lock()
            && let Some((source, formatted)) = slot.take()
            && source == text
        {
            return formatted;
        }
        self.render(text, text.len())
    }

    fn render(&self, source: &str, boundary: usize) -> Formatted {
        let plain = || {
            let (text, split, used) = self.snippets.expand(source, boundary);
            let mut cursor = 0;
            let mut protected = Vec::new();
            for value in used {
                if let Some(offset) = text[cursor..].find(value) {
                    let start = cursor + offset;
                    cursor = start + value.len();
                    protected.push(start..cursor);
                }
            }
            Formatted {
                text,
                split,
                protected,
                commanded: false,
            }
        };
        if !self.options.enabled {
            return plain();
        }
        let parts: Vec<_> = source.split_whitespace().collect();
        let words: Vec<_> = parts
            .iter()
            .map(|s| snippets::word(s).to_lowercase())
            .collect();
        if self.options.custom.is_empty() && !words.iter().any(|word| self.rules.contains_key(word))
        {
            return plain();
        }
        let offset = |s: &str| s.as_ptr() as usize - source.as_ptr() as usize;
        // No undo snapshots on the common path. Replay only the current
        // hypothesis, so revised partial words never apply edits twice.
        let history = words.iter().enumerate().any(|(i, _)| {
            self.find(&words[i..])
                .is_some_and(|r| matches!(r.command.id.as_str(), "undo" | "redo"))
        });
        let mut past = std::collections::VecDeque::new();
        let mut future = Vec::new();
        let mut buf = Buffer::default();
        let mut i = 0;
        let mut cursor = 0;
        let mut changed = false;
        let mut prev = "";
        while i < parts.len() {
            let start = offset(parts[i]);
            let gap = &source[cursor..start];
            let rule = self.find(&words[i..]).filter(|r| {
                let id = r.command.id.as_str();
                if buf.literal {
                    return id == "literalOff";
                }
                let next = words.get(i + r.words.len()).map_or("", String::as_str);
                self.options.strict || r.command.group == "literal" || !mention(prev, next, id)
            });
            let id = rule.map_or("", |r| r.command.id.as_str());
            let mut count = 1;
            let snippet = if buf.literal || matches!(id, "literal" | "literalOn" | "literalOff") {
                None
            } else {
                self.snippets
                    .find(&words[i..])
                    .or_else(|| self.custom.find(&words[i..]))
            };
            if history && (snippet.is_some() || !matches!(id, "undo" | "redo")) {
                if past.len() == 32 {
                    past.pop_front();
                }
                past.push_back(buf.clone());
                future.clear();
            }
            // Trigger words (notably "word" and "that") are not ordinary
            // prose and must not suppress a following command such as undo.
            prev = "";
            if let Some((n, value)) = snippet {
                count = n;
                buf.gap(gap);
                if i != 0 || n != parts.len() {
                    let core = snippets::word(parts[i]);
                    buf.push(&source[start..offset(core)], false);
                }
                buf.push(value, true);
                buf.case = "";
                if i != 0 || n != parts.len() {
                    let last = parts[i + n - 1];
                    let core = snippets::word(last);
                    let suffix = &source[offset(core) + core.len()..offset(last) + last.len()];
                    buf.push(suffix, false);
                }
                changed = true;
            } else if let Some(r) = rule {
                changed = true;
                count = r.words.len();
                match id {
                    "literal" => {
                        let next = i + count;
                        if next < parts.len() {
                            let n = self.find(&words[next..]).map_or(1, |r| r.words.len());
                            let last = parts[next + n - 1];
                            buf.gap(gap);
                            buf.push(
                                &source[offset(parts[next])..offset(last) + last.len()],
                                true,
                            );
                            count += n;
                        }
                    }
                    "undo" => {
                        if let Some(prev) = past.pop_back() {
                            future.push(std::mem::replace(&mut buf, prev));
                        }
                    }
                    "redo" => {
                        if let Some(next) = future.pop() {
                            past.push_back(std::mem::replace(&mut buf, next));
                        }
                    }
                    _ => buf.command(r.command, gap, &self.options),
                }
            } else {
                prev = &words[i];
                buf.word(parts[i], gap, self.options.capitalize);
            }
            i += count;
            cursor = offset(parts[i - 1]) + parts[i - 1].len();
            if cursor <= boundary {
                buf.result.split = buf.result.text.len();
            }
        }
        if !changed {
            return Formatted {
                text: source.into(),
                split: boundary,
                ..Default::default()
            };
        }
        buf.result.commanded = true;
        buf.result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(s: &str) -> String {
        Formatter::new(&Preferences::default()).finish(s).text
    }

    #[test]
    fn punctuation_spacing_and_formatting() {
        for (spoken, expected) in [
            ("Hello, comma world period", "Hello, world."),
            (
                "Hello comma world exclamation mark new line how are you question mark",
                "Hello, world!\nHow are you?",
            ),
            ("quote hello unquote", "“hello”"),
            (
                "open bracket test close bracket colon 50 percent sign",
                "(test): 50%",
            ),
            ("john at sign example dot com", "john@example.com"),
            ("one no space two hyphen three", "onetwo-three"),
            (
                "capitalize alex all caps usa lowercase HELLO caps on foo bar caps off okay",
                "Alex USA hello FOO BAR okay",
            ),
            (
                "Hey Alex comma new line can you send me the following colon new line bullet point project report next bullet financial statement next bullet meeting notes new paragraph thanks comma new line Anmol",
                "Hey Alex,\nCan you send me the following:\n• Project report\n• Financial statement\n• Meeting notes\n\nThanks,\nAnmol",
            ),
            (
                "numbered list red next item green next item blue end list done",
                "1. Red\n2. Green\n3. Blue\nDone",
            ),
            ("नमस्ते नई लाइन धन्यवाद", "नमस्ते\nधन्यवाद"),
        ] {
            assert_eq!(parse(spoken), expected, "{spoken}");
        }
    }

    #[test]
    fn escape_and_context() {
        for (spoken, expected) in [
            ("What is a comma", "What is a comma"),
            ("The Jurassic period", "The Jurassic period"),
            (
                "literal comma literal scratch that literal new line literal literal",
                "comma scratch that new line literal",
            ),
            (
                "literal mode on comma new line scratch that literal mode off period",
                "comma new line scratch that.",
            ),
            (
                "https://example.com/foo_bar comma hi",
                "https://example.com/foo_bar, hi",
            ),
        ] {
            assert_eq!(parse(spoken), expected, "{spoken}");
        }
    }
    #[test]
    fn edits_are_local_and_reversible() {
        for (spoken, expected) in [
            (
                "Let's meet on Monday scratch that Friday at three period",
                "Let's meet on Friday at three.",
            ),
            ("red green delete last word undo", "red green"),
            ("red green delete last word undo redo", "red"),
            ("one period two words delete last sentence", "one."),
            ("one clear dictation undo", "one"),
            ("clear dictation", ""),
            ("undo", ""),
            ("a b comma c d scratch that hello", "a b, hello"),
        ] {
            assert_eq!(parse(spoken), expected, "{spoken}");
        }
    }
    #[test]
    fn partial_commands_are_replayed_not_accumulated() {
        let f = Formatter::new(&Preferences::default());
        for (a, b, expected) in [
            ("Hello new", " line world", "Hello\nWorld"),
            ("Hello new", " car", "Hello new car"),
            ("one two scratch", " that", "one"),
            ("one two scratch", " that", "one"),
            ("one two scratch", " that undo", "one two"),
            ("😀 now", " comma hi", "😀 now, hi"),
        ] {
            let p = f.preview(Preview {
                settled: a.into(),
                pending: b.into(),
            });
            let text = p.settled + &p.pending;
            assert_eq!(text, expected);
            assert_eq!(text, f.finish(&format!("{a}{b}")).text);
        }
    }
    #[test]
    fn snippets_are_opaque_and_cleanup_cannot_erase_commands() {
        let snippets = [Snippet {
            phrase: "my signature".into(),
            replacement: "Anmol\n  literal comma".into(),
        }];
        let f = Formatter::from_options(Options::default(), &snippets);
        let out = f.finish("Thanks comma new line my signature");
        assert_eq!(out.text, "Thanks,\nAnmol\n  literal comma");
        assert!(out.accepts(&out.text));
        assert!(!out.accepts("Thanks, Anmol literal comma"));
        assert!(!f.finish("all caps nasa").accepts("Nasa."));
        assert!(!f.finish("literal comma").accepts(","));
        assert!(f.finish("my signature").literal_only());
    }
    #[test]
    fn formatting_survives_cleanup_and_literal_snippets_never_recurse() {
        let formatter = Formatter::new(&Preferences::default());
        let mail = formatter.finish("contact john at sign example dot com");
        assert!(mail.accepts("Contact john@example.com."));
        assert!(!mail.accepts("Contact john @ example. com"));
        let prefs = Options {
            punctuation: false,
            editing: false,
            ..Options::default()
        };
        let formatter = Formatter::from_options(prefs, &[]);
        assert_eq!(
            formatter.finish("hello comma scratch that").text,
            "hello comma scratch that"
        );
        assert_eq!(
            formatter.finish("hello new line world").text,
            "hello\nWorld"
        );
        let literal = Formatter::from_options(
            Options::default(),
            &[Snippet {
                phrase: "my code".into(),
                replacement: "undo new line".into(),
            }],
        );
        assert_eq!(
            literal.finish("Here is (my code) period").text,
            "Here is (undo new line)."
        );
    }

    #[test]
    fn settings_round_trip_and_toggle() {
        let mut prefs: Preferences = serde_json::from_str("{}").unwrap();
        prefs.voice_commands.enabled = false;
        prefs.snippets.push(Snippet {
            phrase: "my name".into(),
            replacement: "Alex".into(),
        });
        let loaded: Preferences =
            serde_json::from_value(serde_json::to_value(&prefs).unwrap()).unwrap();
        let f = Formatter::new(&loaded);
        assert_eq!(
            f.finish("my name comma new line").text,
            "Alex comma new line"
        );
        assert_eq!(
            f.preview(Preview {
                settled: "literal comma".into(),
                pending: "".into()
            })
            .settled,
            "literal comma"
        );
        let mut opts = Options {
            strict: true,
            preview: false,
            ..Options::default()
        };
        opts.disabled.push("line".into());
        opts.triggers
            .insert("comma".into(), "short pause|comma".into());
        opts.custom.push(Snippet {
            phrase: "star symbol".into(),
            replacement: "★".into(),
        });
        let f = Formatter::from_options(opts, &[]);
        assert_eq!(
            f.finish("hello short pause new line star symbol").text,
            "hello, new line ★"
        );
        assert_eq!(
            f.preview(Preview {
                settled: "hello comma".into(),
                pending: "".into()
            })
            .settled,
            "hello comma"
        );
        assert_eq!(f.finish("the Jurassic period").text, "the Jurassic.");
    }
}
