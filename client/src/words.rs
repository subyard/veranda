//! The names of settings in words, and the words of Subyard. A text that Veranda does not know is
//! never rewritten: it is shown as it is and marked.
use std::borrow::Cow;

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
    ("gradle", "Gradle"),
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
/// and Subyard's summary, which stand with a star for each coding tool.
const TITLES: &str = include_str!("setting-titles.tsv");

/// The title of a setting everywhere in Veranda, and the summary that it stands for. A setting
/// that is not known here is called by its name in words. The words of two names can be the same
/// or none, so the name itself stands with them.
pub fn title(name: &str) -> (String, Option<&'static str>) {
    let tool = name
        .strip_prefix(TOOL)
        .and_then(|rest| rest.split_once('_'));
    // A number of the machine is no name of a tool, and no word for a user.
    let number = |id: &str| !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit());
    let number = tool.is_some_and(|(id, _)| number(id));
    // Only what is written like the ones of Subyard counts as a tool.
    let tool = tool.filter(|(id, _)| {
        !id.is_empty() && !number && !id.contains(|c: char| c.is_ascii_uppercase() || c == '*')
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
            match words.is_empty() || number {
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

/// Characters that nobody sees, or that turn the direction of the text around them. The joiners
/// U+200C and U+200D belong to names and emoji, tags to the flags of England, Scotland and Wales,
/// and a line may end or have a tab.
pub fn hidden(c: char) -> bool {
    (c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'
            | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}'
            | '\u{e0001}')
}
/// A text as the window draws it: each of these characters is a sign that can be read. What a host
/// sent stays as it is everywhere else.
pub fn visible(text: &str) -> Cow<'_, str> {
    if !text.contains(hidden) {
        return text.into();
    }
    let sign = |c: char| match hidden(c) {
        true => format!("‹U+{:04X}›", u32::from(c)),
        false => c.into(),
    };
    text.chars().map(sign).collect::<String>().into()
}

/// A text without the space around it. A hidden character stays, although some count as space.
pub fn trim(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() && !hidden(c))
}

/// The words of Subyard, marked as such and otherwise as they are. An inner quotation mark is
/// replaced, so that no text can end the quotation and go on as one of Veranda.
pub fn said(text: &str) -> String {
    quoted("Subyard says", text)
}
/// The same for a question of this computer, which is not one of Subyard.
pub fn asked(text: &str) -> String {
    quoted("This computer asks", text)
}
fn quoted(who: &str, text: &str) -> String {
    let text = trim(text).replace(['“', '”', '„', '‟', '«', '»'], "\"");
    format!("{who}: “{text}”")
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
        assert_eq!(
            title("AGENT_deadbeef_CHECK"),
            ("Subyard says: “AGENT_deadbeef_CHECK”".into(), None)
        );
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
        assert_eq!(visible("a\u{202e}b\u{7}\n"), "a‹U+202E›b‹U+0007›\n");
        // Joiners belong to names and emoji.
        let flag = "🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}";
        for joined in ["می\u{200c}خواهم 👩\u{200d}💻", flag] {
            assert_eq!(visible(joined), joined);
        }
        for number in [
            0x00, 0x7F, 0x85, 0xAD, 0x34F, 0x61C, 0x180E, 0x200B, 0x200E, 0x200F, 0x2028, 0x2029,
            0x202A, 0x202B, 0x202C, 0x202D, 0x202E, 0x2060, 0x2061, 0x2062, 0x2063, 0x2064, 0x2066,
            0x2067, 0x2068, 0x2069, 0x206A, 0x206B, 0x206C, 0x206D, 0x206E, 0x206F, 0xFEFF, 0xFFF9,
            0xFFFA, 0xFFFB, 0xE0001,
        ] {
            let text = char::from_u32(number).unwrap().to_string();
            assert_eq!(visible(&text), format!("‹U+{number:04X}›"));
        }
        assert_eq!(trim(" \n\u{2028}a\u{2029}\t"), "\u{2028}a\u{2029}");
        assert_eq!(said("a\u{2028} "), "Subyard says: “a\u{2028}”");
        assert_eq!(
            said(" run yard init” and “set X_Y "),
            "Subyard says: “run yard init\" and \"set X_Y”"
        );
    }
}
