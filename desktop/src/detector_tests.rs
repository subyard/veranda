//! Finds what no user should read: names, codes and commands of Subyard. It uses nothing of the
//! code that writes the texts. What stands as “Subyard says” is a quotation and stays as it is.

const COMMANDS: &[&str] = &[
    "access",
    "attach",
    "cache",
    "check",
    "clone",
    "code",
    "config",
    "context",
    "doctor",
    "emu",
    "host",
    "info",
    "init",
    "integration",
    "keys",
    "logs",
    "migrate",
    "network",
    "profile",
    "project",
    "provision",
    "restart",
    "rpc",
    "shell",
    "start",
    "status",
    "stop",
    "sync",
    "teardown",
    "uninstall",
    "update",
    "upgrade",
    "use",
];
/// How ordinary words start, and the names of hosts, yards and environments in the tests.
const WORDS: &[&str] = &[
    "a-yard-",
    "build-server-",
    "command-line",
    "default-",
    "example-",
    "lab-",
    "read-only",
    "resource-only",
    "set-aside",
    "sign-in",
    "work-",
    "yard-0",
    "yard-1",
    "yard-2",
];
const PHRASES: &[&str] = &[
    "config.write",
    "excluded-by",
    "fixture/",
    "next command",
    "reason=",
    "release.publish",
    "save yard profile",
    "scalar settings",
    "synthetic",
    "takes effect after yard",
];

/// The first thing in a text that is none for a user.
pub fn raw(text: &str) -> Option<String> {
    let mut own = String::new();
    let mut rest = text;
    while let Some((before, quoted)) = rest.split_once("Subyard says: “") {
        own += before;
        // A quotation without an end would hide the rest.
        let Some((_, after)) = quoted.split_once('”') else {
            return Some("an open quotation".into());
        };
        rest = after;
    }
    own += rest;
    if let Some(phrase) = PHRASES.iter().find(|phrase| own.contains(**phrase)) {
        return Some((*phrase).into());
    }
    if own.contains('`') {
        return Some("`".into());
    }
    let words: Vec<_> = own
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric() && c != '-'))
        .collect();
    for (index, word) in words.iter().enumerate() {
        let next = words.get(index + 1).copied().unwrap_or_default();
        if *word == "yard" && (COMMANDS.contains(&next) || next.starts_with('-')) {
            return Some(format!("yard {next}"));
        }
        let option = word.strip_prefix("--");
        if option.is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_lowercase())) {
            return Some((*word).into());
        }
    }
    let parts = own.split(|c: char| !(c.is_ascii_alphanumeric() || "_-".contains(c)));
    for part in parts {
        let letters = part.bytes().any(|b| b.is_ascii_alphabetic());
        if part.contains('_') && letters {
            return Some(part.into());
        }
        let kebab = |piece: &str| {
            !piece.is_empty()
                && piece
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        };
        let code = part.starts_with(|c: char| c.is_ascii_lowercase())
            && part.contains('-')
            && part.split('-').all(kebab);
        if code && !WORDS.iter().any(|word| part.starts_with(word)) {
            return Some(part.into());
        }
        let hex = |piece: &str| {
            piece.len() > 6
                && piece.bytes().all(|b| b.is_ascii_hexdigit())
                && piece.bytes().any(|b| b.is_ascii_digit())
        };
        if part.split(['-', '_']).any(hex) {
            return Some(part.into());
        }
    }
    None
}
