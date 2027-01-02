//! Finds what no user should read: names, codes and commands of Subyard. It uses nothing of the
//! code that writes the texts. What stands as “Subyard says” or “This computer asks” is a quotation
//! and stays as it is.

/// Words of the sentences of Veranda after "yard". Any other one is taken for a command, so a new
/// sentence is looked at once by whoever adds it.
const AFTER_YARD: &[&str] = &[
    "accepts", "already", "and", "answers", "any", "but", "by", "can", "cannot", "changed",
    "checks", "closes", "could", "did", "do", "does", "ends", "first", "for", "from", "gets",
    "has", "hides", "identity", "if", "in", "installs", "instead", "is", "issued", "itself",
    "keep", "keeps", "kind", "let", "lets", "lists", "may", "need", "needs", "network", "of", "on",
    "or", "reaches", "refused", "refuses", "returns", "running", "runs", "should", "state", "that",
    "to", "until", "uses", "what", "when", "with", "yet",
];
/// Whole names that tests give to hosts, yards, projects and environments, names of packages and
/// ordinary words.
const NAMES: &[&str] = &[
    "0-dev",
    "a-yard-with-quite-a-long-name",
    "agent-sessions",
    "atlas-web",
    "build",
    "build-server-of-the-team",
    "command-line",
    "default",
    "default-one",
    "default-two",
    "example-build",
    "example-owner",
    "example-spare",
    "here",
    "host-side",
    "lab",
    "lab-one",
    "lab-two",
    "my-phone",
    "old-laptop",
    "other",
    "qemu-system-x86",
    "read-only",
    "resource-only",
    "set-aside",
    "shop-2",
    "shop-3",
    "sign-in",
    "sign-ins",
    "ssh-ed25519",
    "web",
    "web-one",
    "web-two",
    "work",
    "work-laptop",
    "work-one",
    "work-two",
    "yard-00",
    "yard-01",
    "yard-02",
    "yard-03",
    "yard-04",
    "yard-05",
    "yard-06",
    "yard-07",
    "yard-08",
    "yard-09",
    "yard-10",
    "yard-11",
    "yard-12",
    "yard-13",
    "yard-14",
    "yard-15",
    "yard-16",
    "yard-17",
    "yard-18",
    "yard-18-one",
    "yard-18-two",
    "yard-19",
    "yard-20",
    "yard-21",
    "yard-22",
    "yard-23",
    "yard-24",
    "yard-25",
    "yard-26",
    "yard-27",
    "yard-28",
    "yard-29",
];
const PHRASES: &[&str] = &[
    "config.write",
    "excluded-by",
    "next command",
    "reason=",
    "release.publish",
    "save yard profile",
    "scalar settings",
    "synthetic",
    "takes effect after yard",
];

/// Users compare the fingerprint of a key, so it is shown as it is. Its letters can look like an ID.
fn without_fingerprints(text: &str) -> String {
    let mut pieces = text.split("SHA256:");
    let mut own = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        let print = |c: &char| c.is_ascii_alphanumeric() || "+/".contains(*c);
        let length = piece.chars().take_while(print).count();
        own += if length == 43 { &piece[43..] } else { piece };
    }
    own
}

/// The access of this computer is shown with its real name, which can look like an ID. Only the
/// whole name after "computer" is taken out, and the row and its button that have nothing else.
pub fn without_computer(text: &str, name: &str) -> String {
    if text.strip_prefix("Remove ").unwrap_or(text) == name {
        return String::new();
    }
    let named = format!("omputer {name}");
    let mut pieces = text.split(&named);
    let mut own = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        let longer = piece.starts_with(|c: char| c.is_ascii_alphanumeric() || "_-".contains(c));
        own += if longer { &named } else { "omputer" };
        own += piece;
    }
    own
}

/// The first thing in a text that is none for a user. `settings` are the names that the host has
/// for its settings.
pub fn raw(text: &str, settings: &[String]) -> Option<String> {
    let mut own = String::new();
    let mut rest = text;
    let quotation = |text: &str| {
        let starts = ["Subyard says: “", "This computer asks: “"];
        let found = starts.map(|start| Some((text.find(start)?, start.len())));
        found.into_iter().flatten().min()
    };
    while let Some((at, length)) = quotation(rest) {
        let (before, quoted) = (&rest[..at], &rest[at + length..]);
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
    for (at, _) in own.match_indices("yard ") {
        let starts = !own[..at].ends_with(|c: char| c.is_alphanumeric() || "-_/.".contains(c));
        let next = own[at + 5..].split_whitespace().next().unwrap_or_default();
        let next = next.trim_end_matches(|c: char| !c.is_alphanumeric());
        // A sign goes on with the sentence, and an option with the command.
        let word = next.starts_with(|c: char| c.is_alphanumeric()) || next.starts_with('-');
        if starts && word && !AFTER_YARD.contains(&next) && !NAMES.contains(&next) {
            return Some(format!("yard {next}"));
        }
    }
    let options = own.split_whitespace();
    let mut options = options.map(|word| word.trim_start_matches(|c| "(“\"'".contains(c)));
    if let Some(option) = options.find(|word| {
        let name = word.strip_prefix("--");
        name.is_some_and(|name| name.starts_with(|c: char| c.is_ascii_alphabetic()))
    }) {
        return Some(option.into());
    }
    let own = without_fingerprints(&own);
    let parts = own.split(|c: char| !(c.is_ascii_alphanumeric() || "_-".contains(c)));
    for part in parts.filter(|part| !NAMES.contains(part)) {
        let letters = part.bytes().any(|b| b.is_ascii_alphabetic());
        if part.contains('_') && letters || settings.iter().any(|name| name == part) {
            return Some(part.into());
        }
        let kebab = |piece: &str| {
            !piece.is_empty()
                && piece
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        };
        if letters && part.contains('-') && part.split('-').all(kebab) {
            return Some(part.into());
        }
        let hex = |piece: &str| piece.len() > 6 && piece.bytes().all(|b| b.is_ascii_hexdigit());
        if part.split(['-', '_']).any(hex) {
            return Some(part.into());
        }
    }
    None
}
