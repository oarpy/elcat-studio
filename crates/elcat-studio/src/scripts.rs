//! The teleprompter script library: Markdown files in a folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    pub path: PathBuf,
    pub title: String,
    pub words: usize,
}

/// Words read aloud per minute, for reading-time estimates.
const WORDS_PER_MINUTE: usize = 150;

/// Words in a Markdown script, ignoring heading and list marks.
pub fn word_count(markdown: &str) -> usize {
    markdown.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count()
}

/// "412 words · 2 min 44 s", at 150 words a minute.
pub fn describe(words: usize) -> String {
    let seconds = words * 60 / WORDS_PER_MINUTE;
    let time = match (seconds / 60, seconds % 60) {
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s} s"),
    };
    format!("{words} word{} · {time}", if words == 1 { "" } else { "s" })
}

/// `$XDG_DATA_HOME/elcat-studio/scripts`.
pub fn default_dir() -> PathBuf {
    gtk4::glib::user_data_dir().join("elcat-studio").join("scripts")
}

/// The first non-empty line without Markdown heading marks, or `fallback`.
pub fn title(markdown: &str, fallback: &str) -> String {
    markdown
        .lines()
        .map(|l| l.trim().trim_start_matches('#').trim())
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(60).collect())
        .unwrap_or_else(|| fallback.to_string())
}

/// Scripts in `dir`, most recently modified first.
pub fn list(dir: &Path) -> Vec<Script> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut scripts: Vec<(SystemTime, Script)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .filter_map(|path| {
            let modified = fs::metadata(&path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            let text = fs::read_to_string(&path).ok()?;
            let stem = path.file_stem()?.to_string_lossy().into_owned();
            Some((modified, Script { title: title(&text, &stem), words: word_count(&text), path }))
        })
        .collect();
    scripts.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
    scripts.into_iter().map(|(_, s)| s).collect()
}

/// Creates `Script <stamp>.md` (with a numeric suffix if taken).
pub fn create(dir: &Path, stamp: &str, markdown: &str) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut path = dir.join(format!("Script {stamp}.md"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("Script {stamp} ({n}).md"));
        n += 1;
    }
    fs::write(&path, markdown).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Writes a script atomically.
pub fn save(path: &Path, markdown: &str) -> Result<(), String> {
    let temp = path.with_extension("md.tmp");
    fs::write(&temp, markdown).map_err(|e| format!("{}: {e}", temp.display()))?;
    fs::rename(&temp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The text of a new script.
pub const TEMPLATE: &str = "# New script\n\nWrite what you want to say here.\n";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_come_from_the_first_line() {
        assert_eq!(title("\n\n## Intro to the show\nText", "x"), "Intro to the show");
        assert_eq!(title("   \n", "Script 1"), "Script 1");
    }

    #[test]
    fn counts_words_and_reading_time() {
        assert_eq!(word_count("# Hola\n\n- uno, dos\n* --- tres"), 4);
        assert_eq!(describe(412), "412 words · 2 min 44 s");
        assert_eq!(describe(150), "150 words · 1 min");
        assert_eq!(describe(1), "1 word · 0 s");
    }

    #[test]
    fn creates_lists_and_saves() {
        let dir = tempfile::tempdir().unwrap();
        let a = create(dir.path(), "2026-12-09 10-00-00", "# First").unwrap();
        let b = create(dir.path(), "2026-12-09 10-00-00", "").unwrap();
        assert!(b.ends_with("Script 2026-12-09 10-00-00 (2).md"));
        save(&a, "# Renamed\nbody").unwrap();
        let scripts = list(dir.path());
        assert_eq!(scripts.len(), 2);
        assert_eq!(scripts[0].title, "Renamed"); // most recently modified
        assert_eq!(scripts[1].title, "Script 2026-12-09 10-00-00 (2)");
        assert!(list(&dir.path().join("missing")).is_empty());
    }
}
