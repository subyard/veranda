//! Texts of Subyard for users: without the names of settings and without commands. Both stand in
//! the interface only among the advanced details.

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

/// The first words of commands. The second list has words that also occur in ordinary sentences
/// after "yard", so they count only where a command is meant.
const COMMANDS: &[&str] = &[
    "config",
    "init",
    "keys",
    "migrate",
    "provision",
    "rpc",
    "update",
    "upgrade",
    "uninstall",
];
const SOMETIMES: &[&str] = &[
    "check", "doctor", "host", "logs", "network", "project", "projects", "restart", "shell",
    "start", "status", "stop", "sync", "teardown", "use",
];
/// Words that go on with the sentence after a command.
const PROSE: &[&str] = &[
    "after", "again", "and", "as", "before", "does", "first", "for", "if", "in", "is", "of", "on",
    "once", "or", "runs", "then", "to", "until", "when", "with",
];

/// The same text without setting names and commands. What Veranda has a button for is named after
/// the button.
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    let mut last = String::new();
    while let Some(c) = rest.chars().next() {
        let quoted = c == '`' && rest[1..].starts_with("yard ");
        let start = &rest[usize::from(quoted)..];
        let first = !out.ends_with(|c: char| c.is_alphanumeric() || "_-/.".contains(c));
        if first && start.starts_with("yard ") {
            let meant = quoted || matches!(&*last, "run" | "run:" | "Run" | "use" | "with");
            if let Some((taken, name)) = command(start, meant) {
                out.push_str(name);
                rest = &start[taken..];
                rest = rest.strip_prefix('`').filter(|_| quoted).unwrap_or(rest);
                continue;
            }
        }
        if first && c.is_ascii_uppercase() {
            let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
            let word = &rest[..end.unwrap_or(rest.len())];
            if is_setting(word) {
                out.push_str(&format!("‘{}’", setting(word)));
                rest = &rest[word.len()..];
                continue;
            }
        }
        // One whole word, or one character between words.
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        if first && !matches!(c, '`' | '(' | '"' | '\'' | '[' | '“' | '‘') && end > 0 {
            let stop = rest[..end]
                .find(|c| "`(\"'[“=".contains(c))
                .unwrap_or(end)
                .max(c.len_utf8());
            last = rest[..stop].to_owned();
            out.push_str(&rest[..stop]);
            rest = &rest[stop..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}
/// The length of the command that a text starts with, and what stands for it.
fn command(text: &str, meant: bool) -> Option<(usize, &'static str)> {
    // "yard -Y NAME VERB" addresses one yard.
    let named = text.starts_with("yard -Y ");
    let place = if named { 3 } else { 1 };
    let mut verb = "";
    let mut taken = 0;
    for (index, piece) in text.split(' ').enumerate() {
        let end = piece.find(|c| ";,)`—\n".contains(c));
        let end = end.unwrap_or(piece.len());
        let word = piece[..end].trim_end_matches(['.', ':', '\'', '"', '”']);
        if index == place {
            verb = word;
            if !(COMMANDS.contains(&verb) || (meant || named) && SOMETIMES.contains(&verb)) {
                return None;
            }
        } else if index > place
            && (PROSE.contains(&word) || verb == "init" && !word.starts_with('-'))
        {
            break;
        }
        if word.is_empty() {
            break;
        }
        taken += word.len() + usize::from(index > 0);
        if word.len() < piece.len() {
            break;
        }
    }
    let name = match verb {
        "" => return None,
        "init" => "‘Apply settings’",
        _ => "a Subyard command",
    };
    Some((taken, name))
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
    fn a_text_of_subyard_loses_names_and_commands_and_nothing_else() {
        for (text, plain_text) in [
            (
                "set SSH_PORT in persistent yard settings; SSH_PORT takes effect after yard init of default; until then",
                "set ‘SSH port’ in persistent yard settings; ‘SSH port’ takes effect after ‘Apply settings’ of default; until then",
            ),
            (
                "no source is registered; run yard config sync connect <git-url>",
                "no source is registered; run a Subyard command",
            ),
            (
                "host credential ledger is not initialized — run: yard init",
                "host credential ledger is not initialized — run: ‘Apply settings’",
            ),
            ("Run `yard status` for details.", "Run a Subyard command for details."),
            ("run yard keys sync --all, then retry.", "run a Subyard command, then retry."),
            ("The yard: (HOST_LINKS=/a) is \"YARD_IMAGE\".", "The yard: (‘host links’=/a) is \"‘yard image’\"."),
            ("yard init refuses the input", "‘Apply settings’ refuses the input"),
            ("run yard -Y web start.", "run a Subyard command."),
            // A name among other words, not a command.
            ("start yard instance", "start yard instance"),
            ("yard status is unknown", "yard status is unknown"),
            ("save yard profile selection — für “x”", "save yard profile selection — für “x”"),
            ("/srv/yard init/HOST_LINKS", "/srv/yard init/HOST_LINKS"),
            ("", ""),
            ("yard", "yard"),
        ] {
            assert_eq!(plain(text), plain_text);
        }
    }
}
