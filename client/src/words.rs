//! The names of settings in words, and the words of Subyard. A text that Veranda does not know is
//! never rewritten: it is shown as it is and marked.

/// Parts of a setting name that are not written as an ordinary word.
const PARTS: &[(&str, &str)] = &[
    ("adb", "ADB"),
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("config", "configuration"),
    ("cpu", "CPU"),
    ("dest", "destination"),
    ("dir", "folder"),
    ("e2e", "test"),
    ("git", "Git"),
    ("github", "GitHub"),
    ("gpu", "GPU"),
    ("gui", "GUI"),
    ("id", "ID"),
    ("incus", "Incus"),
    ("ip", "IP"),
    ("kvm", "KVM"),
    ("opencode", "OpenCode"),
    ("pi", "Pi"),
    ("ssh", "SSH"),
    ("uid", "UID"),
    ("url", "URL"),
    ("vm", "VM"),
];
/// What Subyard names a setting of a coding tool after.
const TOOL: &str = "AGENT_";

fn part(word: &str) -> String {
    let word = word.to_lowercase();
    let known = PARTS.iter().find(|(raw, _)| *raw == word);
    known.map_or(word, |(_, text)| (*text).into())
}
/// A setting name as words within a sentence: `SSH_PORT` is "SSH port".
pub fn setting(name: &str) -> String {
    let words = name.strip_prefix(TOOL).unwrap_or(name).split('_');
    let words: Vec<_> = words.filter(|word| !word.is_empty()).map(part).collect();
    words.join(" ")
}
pub fn capital(text: &str) -> String {
    let mut letters = text.chars();
    let first: String = letters
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .collect();
    first + letters.as_str()
}

/// Whether a word is the name of a setting: capitals joined by an underscore.
pub fn is_setting(word: &str) -> bool {
    let mut parts = word.split('_');
    let first = parts.next().unwrap_or_default();
    word.contains('_')
        && first.starts_with(|c: char| c.is_ascii_uppercase())
        && first
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !word.ends_with('_')
}

/// What Subyard says about its settings, and the title where it differs: the name of a setting
/// and the summary of Subyard 0.43.0, which stand with a star for each coding tool.
const TITLES: &str = include_str!("setting-titles.tsv");

/// The title of a setting everywhere in Veranda, and the summary that it stands for. A setting
/// that is not known here is called by its name in words. The words of two names can be the same
/// or none, so the name itself stands with them.
pub fn title(name: &str) -> (String, Option<&'static str>) {
    let tool = name
        .strip_prefix(TOOL)
        .and_then(|rest| rest.split_once('_'));
    // Only what is written like the ones of Subyard counts as a tool.
    let tool = tool.filter(|(id, _)| {
        !id.is_empty() && !id.contains(|c: char| c.is_ascii_uppercase() || c == '*')
    });
    let listed = match tool {
        Some((_, rest)) => format!("{TOOL}*_{rest}"),
        None if name.contains('*') => String::new(),
        None => name.into(),
    };
    let row = TITLES.lines().find_map(|line| {
        let mut parts = line.split('\t');
        (parts.next()? == listed).then_some(())?;
        let summary = parts.next()?;
        Some((summary, parts.next().unwrap_or(summary)))
    });
    match (row, tool) {
        (Some((summary, title)), Some((id, _))) => {
            (format!("{title} ({})", part_of_tool(id)), Some(summary))
        }
        (Some((summary, title)), None) => (title.into(), Some(summary)),
        (None, _) => {
            let (words, name) = (capital(&setting(name)), said(name));
            match words.is_empty() {
                true => (name, None),
                false => (format!("{words} ({name})"), None),
            }
        }
    }
}
fn part_of_tool(id: &str) -> String {
    match id {
        "claude" | "codex" | "opencode" | "pi" => part(id),
        _ => id.into(),
    }
}

/// Unicode format characters (general category Cf), such as bidirectional
/// overrides and zero-width characters, and separators of lines: they reorder or hide displayed text.
pub fn hidden(c: char) -> bool {
    matches!(c,
        '\u{ad}'
        | '\u{600}'..='\u{605}'
        | '\u{61c}'
        | '\u{6dd}'
        | '\u{70f}'
        | '\u{890}'..='\u{891}'
        | '\u{8e2}'
        | '\u{180e}'
        | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2028}'..='\u{2029}'
        | '\u{2060}'..='\u{2064}'
        | '\u{2066}'..='\u{206f}'
        | '\u{feff}'
        | '\u{fff9}'..='\u{fffb}'
        | '\u{110bd}'
        | '\u{110cd}'
        | '\u{13430}'..='\u{1343f}'
        | '\u{1bca0}'..='\u{1bca3}'
        | '\u{1d173}'..='\u{1d17a}'
        | '\u{e0001}'
        | '\u{e0020}'..='\u{e007f}')
}
/// A text of a host in which every such character stands as a sign that can be read.
pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match hidden(c) {
            true => out += &format!("‹U+{:04X}›", u32::from(c)),
            false => out.push(c),
        }
    }
    out
}
/// The same for an answer as a whole. Values that can be saved again and arguments that are
/// compared stay as they are, so whoever shows one calls `visible`.
pub fn show_hidden(answer: &mut serde_json::Value) {
    match answer {
        serde_json::Value::String(text) if text.contains(hidden) => *text = visible(text),
        serde_json::Value::Array(items) => items.iter_mut().for_each(show_hidden),
        serde_json::Value::Object(fields) => fields
            .iter_mut()
            .filter(|(name, _)| !matches!(&***name, "value" | "default" | "enum" | "arguments"))
            .for_each(|(_, field)| show_hidden(field)),
        _ => {}
    }
}

/// The words of Subyard, marked as such and otherwise as they are. An inner quotation mark is
/// replaced, so that no text can end the quotation and go on as one of Veranda.
pub fn said(text: &str) -> String {
    let text = visible(text.trim()).replace(['“', '”', '„', '‟', '«', '»'], "\"");
    format!("Subyard says: “{text}”")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_name_becomes_words() {
        for (name, words) in [
            ("SSH_PORT", "SSH port"),
            (
                "AGENT_claude_CONFIG_DEST",
                "Claude Code configuration destination",
            ),
            ("E2E_VM_MAX_CPU", "test VM max CPU"),
            ("HOST_LINKS", "host links"),
        ] {
            assert!(is_setting(name));
            assert_eq!(setting(name), words);
        }
        for word in ["SSH", "a_name", "Some_name", "", "_X", "NetworkManager"] {
            assert!(!is_setting(word), "{word}");
        }
        assert_eq!(capital("ssh"), "Ssh");
    }

    #[test]
    fn a_setting_has_one_title_and_a_quotation_cannot_be_left() {
        assert_eq!(
            title("SSH_PORT").0,
            "Host port for SSH connections to the yard"
        );
        assert_eq!(
            title("ENVIRONMENT_PROFILES_ADD").0,
            "Additional environments"
        );
        assert_eq!(
            title("AGENT_codex_CHECK").0,
            "Command that checks the installation of the coding tool (Codex)"
        );
        assert_eq!(
            title("A_LATER_PORT"),
            ("A later port (Subyard says: “A_LATER_PORT”)".into(), None)
        );
        // Nothing is without a title, and no two names share one.
        assert_eq!(title("_").0, "Subyard says: “_”");
        assert_eq!(title("AGENT_").0, "Subyard says: “AGENT_”");
        let mut titles = std::collections::HashSet::new();
        for name in [
            "AGENT_codex_CHECK",
            "AGENT_CODEX_CHECK",
            "AGENT_*_CHECK",
            "AGENT__CHECK",
            "ADDITIONAL_ENVIRONMENTS",
            "ENVIRONMENT_PROFILES_ADD",
            "E2E_X",
            "TEST_X",
            "A_B",
            "A__B",
        ] {
            assert!(titles.insert(title(name).0), "{name}");
        }
        let mut names = std::collections::HashSet::new();
        for line in TITLES.lines() {
            let parts: Vec<_> = line.split('\t').collect();
            assert!(
                matches!(parts.len(), 2 | 3) && names.insert(parts[0]),
                "{line}"
            );
            // A title says it without the name of a setting.
            let title = parts[parts.len() - 1];
            let mut words = title.split(|c: char| !(c.is_alphanumeric() || c == '_'));
            assert!(!words.any(is_setting), "{line}");
        }
        assert_eq!(said("\u{202e}KO"), "Subyard says: “‹U+202E›KO”");
        let mut answer = serde_json::json!({"a": ["x\u{200b}", {"text": "\u{2066}y"}],
            "value": "\u{202e}", "n": 1});
        show_hidden(&mut answer);
        assert_eq!(
            answer,
            serde_json::json!({"a": ["x‹U+200B›", {"text": "‹U+2066›y"}],
                "value": "\u{202e}", "n": 1})
        );
        assert_eq!(
            said(" run yard init” and “set X_Y "),
            "Subyard says: “run yard init\" and \"set X_Y”"
        );
    }
}
