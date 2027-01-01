//! Telegram TinyASR worker mode: same wire protocol as the transcribe.cpp
//! worker, backed by the native Rust `tinyasr` crate (Apache-2.0) instead.
//! Started as `wispr-broke-stt-worker --tinyasr <pack.tzf.gz> <vad.onnx.gz>
//! <language>`; `--tinyasr-check` with the same arguments only loads the
//! pack, for the installer's smoke test.
//!
//! TinyASR recognizes exactly one language per session, chosen from the
//! pack's languages. The parent's language hint wins when the pack has it;
//! otherwise the language named on the command line (the catalog entry's
//! first language) is used.

use super::protocol::{read_message, write_message};
use serde_json::{Value, json};
use std::io::{self, BufReader, Read};
use std::path::Path;
use tinyasr::{Event, Files, Models, Options, Session, Word};

pub const FLAG: &str = "--tinyasr";
pub const CHECK_FLAG: &str = "--tinyasr-check";

fn gunzip(path: &Path) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path)
        .map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(BufReader::new(file))
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not unpack {}: {e}", path.display()))?;
    Ok(bytes)
}

fn load(pack: &Path, vad: &Path) -> Result<Models, String> {
    let asr = gunzip(pack)?;
    let vad = gunzip(vad)?;
    let mut models = Models::load(Files {
        asr: &asr,
        vad: &vad,
    })
    .map_err(|e| format!("Could not load the TinyASR model: {e}"))?;
    models.set_threads(4);
    Ok(models)
}

/// Install smoke test: load the pack and confirm the language exists.
pub fn check(pack: &Path, vad: &Path, language: &str) -> i32 {
    match load(pack, vad).and_then(|models| {
        Session::new(&models, language, Options::default()).map(|_| ())
    }) {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("tinyasr check failed: {message}");
            1
        }
    }
}

fn join_words(words: &[Word]) -> String {
    let mut text = String::new();
    for word in words {
        if !text.is_empty() && !word.join {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    text
}

struct State<'m> {
    models: &'m Models,
    language: String,
    session: Option<Session<'m>>,
    committed: String,
    tentative: String,
}

impl State<'_> {
    fn pick_language(&self, hint: Option<&str>) -> String {
        match hint {
            Some(hint)
                if self
                    .models
                    .langs()
                    .iter()
                    .any(|code| code.eq_ignore_ascii_case(hint)) =>
            {
                hint.to_owned()
            }
            _ => self.language.clone(),
        }
    }

    fn begin(&mut self, hint: Option<&str>, vocabulary: &[String]) -> Result<(), String> {
        let language = self.pick_language(hint);
        let mut session = Session::new(self.models, &language, Options::default())?;
        if !vocabulary.is_empty() {
            let phrases: Vec<&str> = vocabulary.iter().map(String::as_str).collect();
            session.set_context_phrases(&phrases, tinyasr::DEFAULT_CONTEXT_SCORE);
        }
        self.session = Some(session);
        self.committed.clear();
        self.tentative.clear();
        Ok(())
    }

    fn apply(&mut self, events: Vec<Event>) {
        for event in events {
            match event {
                Event::Commit(words) => {
                    let text = join_words(&words);
                    if !text.is_empty() {
                        if !self.committed.is_empty() {
                            self.committed.push(' ');
                        }
                        self.committed.push_str(&text);
                    }
                    self.tentative.clear();
                }
                Event::Replace(words) => {
                    self.committed = join_words(&words);
                    self.tentative.clear();
                }
                Event::Partial { open, tail } => {
                    let mut words = open;
                    words.extend(tail);
                    self.tentative = join_words(&words);
                }
                Event::Eou { .. } => {}
            }
        }
    }

    fn full_text(&self) -> String {
        match (self.committed.is_empty(), self.tentative.is_empty()) {
            (true, _) => self.tentative.clone(),
            (_, true) => self.committed.clone(),
            _ => format!("{} {}", self.committed, self.tentative),
        }
    }
}

fn hint_and_vocabulary(options: &Value) -> (Option<&str>, Vec<String>) {
    let vocabulary = options["vocabulary"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|word| word.as_str().map(str::to_owned))
        .collect();
    (options["language"].as_str(), vocabulary)
}

pub fn run(pack: &Path, vad: &Path, language: &str) -> i32 {
    // Keep the protocol pipe separate from any native logging, as the
    // transcribe.cpp worker does.
    let mut output = match super::worker::take_stdout_for_protocol() {
        Ok(file) => file,
        Err(e) => {
            eprintln!("tinyasr worker: failed to claim stdout: {e}");
            return 2;
        }
    };
    let mut input = BufReader::new(io::stdin().lock());
    // The session borrows the models and both live as long as this worker
    // process, which the parent kills to unload. Leaking the one loaded
    // model keeps that borrow simple; a second Load leaks the first.
    let mut state: Option<State<'static>> = None;
    loop {
        let (request, pcm) = match read_message::<Value>(&mut input) {
            Ok(Some(frame)) => frame,
            Ok(None) => return 0,
            Err(e) => {
                eprintln!("tinyasr worker: protocol read failed: {e}");
                return 1;
            }
        };
        let response = if request.get("Hello").is_some() {
            json!({"Hello": {}})
        } else if request.get("Load").is_some() {
            match load(pack, vad) {
                Ok(models) => {
                    let models: &'static Models = Box::leak(Box::new(models));
                    let languages: Vec<&str> = models.langs();
                    state = Some(State {
                        models,
                        language: language.to_owned(),
                        session: None,
                        committed: String::new(),
                        tentative: String::new(),
                    });
                    json!({"Loaded": {
                        "arch": "tinyasr",
                        "variant": language,
                        "backend": "Cpu",
                        "device": "CPU",
                        "on_gpu": false,
                        "capabilities": {
                            "supports_streaming": true,
                            "batch_only": false,
                            "languages": languages,
                        },
                    }})
                }
                Err(message) => json!({"Error": message}),
            }
        } else if let Some(state) = state.as_mut() {
            serve(state, &request, &pcm)
        } else {
            json!({"Error": "no model loaded"})
        };
        if write_message(&mut output, &response, None).is_err() {
            return 1;
        }
    }
}

fn serve(state: &mut State<'static>, request: &Value, pcm: &[f32]) -> Value {
    if let Some(run) = request.get("Run") {
        let (hint, vocabulary) = hint_and_vocabulary(&run["options"]);
        if let Err(message) = state.begin(hint, &vocabulary) {
            return json!({"Error": message});
        }
        let session = state.session.as_mut().expect("session begun");
        let events = session.push(pcm);
        state.apply(events);
        let session = state.session.as_mut().expect("session begun");
        let events = session.finish();
        state.apply(events);
        state.session = None;
        return json!({"Transcript": {"text": state.full_text()}});
    }
    if let Some(begin) = request.get("StreamBegin") {
        let (hint, vocabulary) = hint_and_vocabulary(&begin["run"]);
        return match state.begin(hint, &vocabulary) {
            Ok(()) => json!("Ok"),
            Err(message) => json!({"Error": message}),
        };
    }
    if request.as_str() == Some("Feed") {
        let Some(session) = state.session.as_mut() else {
            return json!({"Error": "no active stream"});
        };
        let events = session.push(pcm);
        state.apply(events);
        return json!({"Fed": {"text": {
            "committed": state.committed,
            "tentative": state.tentative,
        }}});
    }
    if request.get("Finalize").is_some() {
        let Some(session) = state.session.as_mut() else {
            return json!({"Error": "no active stream"});
        };
        let events = session.finish();
        state.apply(events);
        state.session = None;
        return json!({"Finalized": {
            "text": {"full": state.full_text()},
            "language": state.language,
        }});
    }
    if request.as_str() == Some("StreamReset") {
        state.session = None;
        state.committed.clear();
        state.tentative.clear();
        return json!("Ok");
    }
    json!({"Error": "unsupported TinyASR worker request"})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_words_respecting_join_flag() {
        let word = |text: &str, join: bool| Word {
            text: text.into(),
            start: 0.0,
            end: 0.0,
            join,
        };
        assert_eq!(
            join_words(&[word("Hello,", false), word("world.", false)]),
            "Hello, world."
        );
        assert_eq!(join_words(&[word("你", false), word("好", true)]), "你好");
        assert_eq!(join_words(&[]), "");
    }
}
