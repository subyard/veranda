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

/// The tool that a setting belongs to, for settings that differ in nothing else.
pub fn tool(name: &str) -> Option<String> {
    let id = name.strip_prefix(TOOL)?.split('_').next()?;
    (!id.is_empty()).then(|| part(id))
}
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
/// that is not known here is called by its name in words.
pub fn title(name: &str) -> (String, Option<&'static str>) {
    let tool = tool(name);
    let listed = match name
        .strip_prefix(TOOL)
        .and_then(|rest| rest.split_once('_'))
    {
        Some((_, rest)) => format!("{TOOL}*_{rest}"),
        None => name.into(),
    };
    let row = TITLES.lines().find_map(|line| {
        let mut parts = line.split('\t');
        (parts.next()? == listed).then_some(())?;
        let summary = parts.next()?;
        Some((summary, parts.next().unwrap_or(summary)))
    });
    match (row, tool) {
        (Some((summary, title)), Some(tool)) => (format!("{title} ({tool})"), Some(summary)),
        (Some((summary, title)), None) => (title.into(), Some(summary)),
        (None, _) => (capital(&setting(name)), None),
    }
}

/// The words of Subyard, marked as such and otherwise as they are. An inner quotation mark is
/// replaced, so that no text can end the quotation and go on as one of Veranda.
pub fn said(text: &str) -> String {
    let text = text.trim().replace(['“', '”', '„', '‟', '«', '»'], "\"");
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
        assert_eq!(tool("AGENT_codex_CHECK").as_deref(), Some("Codex"));
        assert_eq!(tool("SSH_PORT"), None);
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
            "Command that checks the integration's installation (Codex)"
        );
        assert_eq!(title("A_LATER_PORT"), ("A later port".into(), None));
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
        assert_eq!(
            said(" run yard init” and “set X_Y "),
            "Subyard says: “run yard init\" and \"set X_Y”"
        );
    }
}
