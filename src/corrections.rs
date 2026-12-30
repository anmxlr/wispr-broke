//! Local phrase pairs only. The clipboard and full documents never enter the store.
use crate::snippets::Snippet;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::Path};

#[cfg(windows)]
#[path = "corrections/observer.rs"]
pub mod observer;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Pair {
    from: String,
    to: String,
    count: u16,
    state: State,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum State {
    Pending,
    Approved,
    Ignored,
}

fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.split(' ').count() <= 3
        && s.split(' ').all(|w| {
            !w.is_empty()
                && w.chars().any(char::is_alphabetic)
                && w.chars()
                    .all(|c| c.is_alphabetic() || matches!(c, '-' | '\'' | '’'))
        })
}

fn key(s: &str) -> String {
    s.to_lowercase()
}
fn compact(s: &str) -> String {
    key(s).chars().filter(|c| c.is_alphabetic()).collect()
}

// Only spelling-like edits can qualify for automatic use. Meaning changes need approval.
fn similar(a: &str, b: &str) -> bool {
    let (a, b) = (compact(a), compact(b));
    if a == b {
        return a.chars().count() >= 3;
    }
    let (a, b) = (a.chars().collect::<Vec<_>>(), b.chars().collect::<Vec<_>>());
    if a.len().min(b.len()) < 5 || a.first() != b.first() || a.len().abs_diff(b.len()) > 2 {
        return false;
    }
    let mut row: Vec<_> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (row[j] + 1)
                .min(row[j + 1] + 1)
                .min(prev + usize::from(x != y));
            prev = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()] <= a.len().min(b.len()) / 5
}

#[cfg(any(windows, test))]
fn change(before: &str, after: &str) -> Option<(String, String)> {
    if after.starts_with(before)
        || after.ends_with(before)
        || before == after
        || before.trim().is_empty()
        || after.trim().is_empty()
    {
        return None;
    }
    let a: Vec<_> = before.split_whitespace().collect();
    let b: Vec<_> = after.split_whitespace().collect();
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..]
        .iter()
        .rev()
        .zip(b[start..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let extract = |v: &[&str]| {
        let part = &v[start..v.len() - end];
        if !(1..=3).contains(&part.len()) {
            return None;
        }
        let text = part.join(" ");
        let s = crate::snippets::word(&text);
        valid(s).then(|| s.to_owned())
    };
    let (from, to) = (extract(&a)?, extract(&b)?);
    if from == to
        || compact(&from).chars().count() < 3
        || compact(&to).chars().count() < 2
        || (!similar(&from, &to)
            && (from.split_whitespace().count() > 1
                || to.split_whitespace().count() > 1
                || !from.to_lowercase().starts_with(key(&to).chars().next()?)))
    {
        return None;
    }
    // Keep a preceding name with a corrected surname. Avoid teaching Road -> Raj globally.
    if start > 0
        && from.chars().next()?.is_uppercase()
        && to.chars().next()?.is_uppercase()
        && !from.contains(' ')
        && !to.contains(' ')
        && a[start - 1].chars().next()?.is_uppercase()
    {
        let left = format!("{} {from}", a[start - 1]);
        let right = format!("{} {to}", a[start - 1]);
        if valid(&left) && valid(&right) {
            return Some((left, right));
        }
    }
    Some((from, to))
}

fn activation(all: &[Pair], auto: bool) -> impl Fn(&Pair) -> bool {
    let mut counts = std::collections::HashMap::new();
    if auto {
        for p in all.iter().filter(|p| p.state != State::Ignored) {
            *counts.entry(key(&p.from)).or_insert(0usize) += 1;
        }
    }
    move |p| {
        p.state == State::Approved
            || (auto
                && p.state == State::Pending
                && p.count >= 3
                && counts.get(&key(&p.from)) == Some(&1)
                && similar(&p.from, &p.to))
    }
}

fn load(root: &Path) -> Result<Vec<Pair>> {
    match fs::read(root.join("corrections.json")) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}

pub fn rules(root: &Path, auto: bool) -> Vec<Snippet> {
    let all = load(root).unwrap_or_default();
    let active = activation(&all, auto);
    all.iter()
        .filter(|p| active(p))
        .map(|p| Snippet {
            phrase: p.from.clone(),
            replacement: p.to.clone(),
        })
        .collect()
}

fn modify(root: &Path, f: impl FnOnce(&mut Vec<Pair>) -> Result<()>) -> Result<()> {
    fs::create_dir_all(root)?;
    let lock = fs::File::create(root.join("corrections.lock"))?;
    lock.lock()?;
    let mut pairs = load(root)?;
    f(&mut pairs)?;
    ensure!(
        pairs.len() <= 500,
        "Remove unused corrections before adding more."
    );
    let tmp = root.join("corrections.tmp");
    fs::write(&tmp, serde_json::to_vec(&pairs)?)?;
    fs::rename(tmp, root.join("corrections.json"))?;
    Ok(())
}

#[cfg(any(windows, test))]
fn record(all: &mut Vec<Pair>, from: String, to: String) {
    if all
        .iter()
        .any(|p| p.state == State::Ignored && key(&p.from) == key(&from) && p.to == to)
    {
        return;
    }
    // Reversing a replacement retires it instead of creating a loop.
    if let Some(p) = all
        .iter_mut()
        .find(|p| p.to == from && key(&p.from) == key(&to) && p.state != State::Ignored)
    {
        p.state = State::Ignored;
        return;
    }
    if let Some(p) = all
        .iter_mut()
        .find(|p| key(&p.from) == key(&from) && p.to == to)
    {
        p.count = p.count.saturating_add(1);
    } else if all.len() < 500 {
        all.insert(
            0,
            Pair {
                from,
                to,
                count: 1,
                state: State::Pending,
            },
        );
    }
}

pub fn request(root: &Path, payload: &Value) -> Result<Value> {
    let op = payload["op"].as_str().unwrap_or("list");
    if op != "list" {
        modify(root, |all| {
            if op == "clear" {
                all.clear();
                return Ok(());
            }
            let from = payload["from"].as_str().unwrap_or("").trim();
            let to = payload["to"].as_str().unwrap_or("").trim();
            ensure!(
                valid(from) && valid(to) && from != to,
                "Use one to three words on each side, with letters, hyphens or apostrophes."
            );
            let index = all.iter().position(|p| p.from == from && p.to == to);
            if op == "add" {
                ensure!(
                    !all.iter().any(|p| key(&p.from) == key(from) && p.to == to),
                    "This correction already exists."
                );
                all.insert(
                    0,
                    Pair {
                        from: from.into(),
                        to: to.into(),
                        count: 0,
                        state: State::Approved,
                    },
                );
            } else {
                let i = index.ok_or_else(|| anyhow::anyhow!("Refresh the list and try again."))?;
                match op {
                    "approve" => all[i].state = State::Approved,
                    "ignore" => all[i].state = State::Ignored,
                    "delete" => {
                        all.remove(i);
                    }
                    _ => anyhow::bail!("Unknown correction action."),
                }
            }
            if matches!(op, "approve" | "add") {
                for p in all
                    .iter_mut()
                    .filter(|p| key(&p.from) == key(from) && p.to != to)
                {
                    p.state = State::Ignored;
                }
            }
            Ok(())
        })?;
    }
    let all = load(root)?;
    let eligible = activation(&all, true);
    Ok(Value::Array(
        all.iter()
            .map(|p| {
                json!({"from":p.from,"to":p.to,"count":p.count,"state":p.state,
            "eligible":eligible(p)})
            })
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extracts_only_local_replacements() {
        assert_eq!(
            change("Open get hub, please.", "Open GitHub, please."),
            Some(("get hub".into(), "GitHub".into()))
        );
        assert_eq!(
            change("Ask Anmol Road tomorrow.", "Ask Anmol Raj tomorrow."),
            Some(("Anmol Road".into(), "Anmol Raj".into()))
        );
        for (a, b) in [
            ("hello", "hello again"),
            ("a test", "a"),
            ("hello", "hello!"),
            ("hello", "hellos"),
            ("old words", "something completely different"),
            ("hello", "h@example.com"),
            ("hello", "hello42"),
            ("hey hi", "hey hi 321"),
            ("test!", "test?"),
        ] {
            assert_eq!(change(a, b), None);
        }
    }
    #[test]
    fn confidence_conflicts_and_reversals() {
        let mut pairs = vec![];
        for i in 1..=3 {
            record(&mut pairs, "get hub".into(), "GitHub".into());
            assert_eq!(activation(&pairs, true)(&pairs[0]), i == 3);
            assert!(!activation(&pairs, false)(&pairs[0]));
        }
        record(&mut pairs, "get hub".into(), "GetHub".into());
        assert!(!pairs.iter().any(activation(&pairs, true)));
        record(&mut pairs, "GitHub".into(), "get hub".into());
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[1].state, State::Ignored);
    }
    #[test]
    fn store_and_formatter_respect_preferences() {
        use crate::{preferences::Preferences, preview::Preview, voice_commands::Formatter};
        let root = std::env::temp_dir().join(format!(
            "wb-pairs-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let action =
            |op: &str| request(&root, &json!({"op":op,"from":"get hub","to":"GitHub"})).unwrap();
        action("add");
        let mut prefs = Preferences::default();
        assert_eq!(
            Formatter::for_dictation(&prefs, &root)
                .finish("get hub")
                .text,
            "get hub"
        );
        prefs.learn_corrections = true;
        let fmt = Formatter::for_dictation(&prefs, &root);
        let preview = fmt.preview(Preview {
            settled: "Open get ".into(),
            pending: "hub".into(),
        });
        assert_eq!(
            format!("{}{}", preview.settled, preview.pending),
            "Open GitHub"
        );
        assert_eq!(fmt.finish("Open get hub.").text, "Open GitHub.");
        assert!(!fmt.finish("Open get hub.").accepts("Open get hub."));
        prefs.snippets.push(Snippet {
            phrase: "get hub".into(),
            replacement: "my snippet".into(),
        });
        assert_eq!(
            Formatter::for_dictation(&prefs, &root)
                .finish("get hub")
                .text,
            "my snippet"
        );
        action("ignore");
        assert!(rules(&root, true).is_empty());
        action("approve");
        assert_eq!(rules(&root, false).len(), 1);
        action("delete");
        assert_eq!(action("list"), json!([]));
        action("add");
        assert_eq!(action("clear"), json!([]));
        std::fs::remove_dir_all(root).unwrap();
    }
}
