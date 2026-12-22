//! Input rules shared by server and client.
//!
//! The server is the authority: it runs these on every request. The desktop
//! core runs the same functions first so forms can show errors without a
//! round trip. Each function returns the normalised value to store.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    pub field: &'static str,
    pub message: String,
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ValidationError {}

fn err(field: &'static str, message: impl Into<String>) -> ValidationError {
    ValidationError {
        field,
        message: message.into(),
    }
}

pub const PASSWORD_MIN: usize = 8;
pub const PASSWORD_MAX: usize = 128;
pub const USERNAME_MIN: usize = 2;
pub const USERNAME_MAX: usize = 32;
pub const DISPLAY_NAME_MAX: usize = 32;
pub const STATUS_TEXT_MAX: usize = 128;
pub const MESSAGE_MAX: usize = 4000;
pub const BIO_MAX: usize = 190;
pub const BIO_MAX_LINES: usize = 6;

/// Trimmed and lowercased. Deliberately permissive: the only real check of
/// an address is mail arriving there.
pub fn email(input: &str, field: &'static str) -> Result<String, ValidationError> {
    let e = input.trim().to_lowercase();
    let Some((local, domain)) = e.split_once('@') else {
        return Err(err(field, "Enter an email address like name@example.com."));
    };
    let ok = !local.is_empty()
        && local.len() <= 64
        && e.len() <= 254
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@')
        && !e.chars().any(|c| c.is_whitespace() || c.is_control());
    if ok {
        Ok(e)
    } else {
        Err(err(field, "Enter an email address like name@example.com."))
    }
}

/// 2–32 of `a-z A-Z 0-9 _ .`, no leading/trailing/double dots. Case is
/// kept for display; uniqueness is case-insensitive (database index).
pub fn username(input: &str) -> Result<String, ValidationError> {
    let u = input.trim();
    let n = u.chars().count();
    if !(USERNAME_MIN..=USERNAME_MAX).contains(&n) {
        return Err(err(
            "username",
            format!("Usernames are {USERNAME_MIN} to {USERNAME_MAX} characters."),
        ));
    }
    if !u
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
    {
        return Err(err(
            "username",
            "Use only letters, numbers, underscores and dots.",
        ));
    }
    if u.starts_with('.') || u.ends_with('.') || u.contains("..") {
        return Err(err(
            "username",
            "Dots can't be at the start or end, or next to each other.",
        ));
    }
    Ok(u.to_string())
}

/// Length is counted in characters; everything printable is allowed.
pub fn password(input: &str, field: &'static str) -> Result<(), ValidationError> {
    let n = input.chars().count();
    if n < PASSWORD_MIN {
        return Err(err(
            field,
            format!("Use at least {PASSWORD_MIN} characters."),
        ));
    }
    if n > PASSWORD_MAX {
        return Err(err(
            field,
            format!("Use at most {PASSWORD_MAX} characters."),
        ));
    }
    if input.chars().any(|c| c.is_control()) {
        return Err(err(field, "Passwords can't contain control characters."));
    }
    Ok(())
}

/// Optional free text: trimmed, empty becomes `None`, length-capped.
pub fn optional_text(
    input: &str,
    field: &'static str,
    max: usize,
) -> Result<Option<String>, ValidationError> {
    let t = input.trim();
    if t.is_empty() {
        return Ok(None);
    }
    if t.chars().count() > max {
        return Err(err(field, format!("Keep it to {max} characters.")));
    }
    if t.chars().any(|c| c.is_control()) {
        return Err(err(
            field,
            "Line breaks and control characters aren't allowed here.",
        ));
    }
    Ok(Some(t.to_string()))
}

/// A status emoji is one short grapheme sequence or one community emoji
/// (`<:name:id>`), not arbitrary text.
pub fn status_emoji(input: &str) -> Result<Option<String>, ValidationError> {
    let t = input.trim();
    if t.is_empty() {
        return Ok(None);
    }
    if custom_emoji_ref(t).is_some() {
        return Ok(Some(t.to_string()));
    }
    let v = optional_text(t, "status_emoji", 16)?;
    if let Some(e) = &v {
        if !plain_emoji(e) {
            return Err(err("status_emoji", "Pick an emoji."));
        }
    }
    Ok(v)
}

/// A role's icon emoji: like a status emoji, one short emoji sequence. Empty means none.
pub fn role_icon_emoji(input: &str) -> Result<Option<String>, ValidationError> {
    let v = optional_text(input, "icon_emoji", 16)?;
    if let Some(e) = &v {
        if !plain_emoji(e) {
            return Err(err("icon_emoji", "Pick an emoji."));
        }
    }
    Ok(v)
}

/// A file name to show: just the name (no folders), no control or
/// direction-changing characters, a sensible length.
pub fn filename(input: &str) -> Result<String, ValidationError> {
    // Folders from either OS are dropped.
    let base = input.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .filter(|c| {
            !c.is_control()
                // Bidi overrides and isolates can make "photo\u{202E}gpj.exe" read as a picture.
                && !matches!(*c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}')
        })
        .collect();
    let t = cleaned.trim().trim_start_matches('.').trim();
    if t.is_empty() {
        return Err(err("filename", "That file needs a name."));
    }
    if t.len() > 120 {
        // Keep the end, where the extension is, and cut on a character boundary.
        let mut cut = t.len() - 120;
        while !t.is_char_boundary(cut) {
            cut += 1;
        }
        return Ok(t[cut..].trim_start().to_string());
    }
    Ok(t.to_string())
}

/// A reaction emoji: short, and made of symbols and pictographs, not letters,
/// digits, spaces or control characters, so it can't be used to smuggle text.
///
/// Also accepted: a community's own emoji, written `<:name:id>` (whether it
/// exists is for the caller to check).
pub fn emoji(input: &str) -> Result<String, ValidationError> {
    let e = input.trim();
    if custom_emoji_ref(e).is_some() {
        return Ok(e.to_string());
    }
    // Long enough for the longest sequences (a kiss between two people with skin tones is 35 bytes).
    let bad = e.is_empty() || e.len() > 64 || e.chars().any(|c| c.is_control() || c.is_whitespace()) || !plain_emoji(e);
    if bad {
        return Err(err("emoji", "That isn't an emoji."));
    }
    Ok(e.to_string())
}

/// No letters or digits, except the digit, `#` or `*` of a keycap (`1️⃣`).
fn plain_emoji(e: &str) -> bool {
    let keycap = e.contains('\u{20E3}');
    e.chars().all(|c| !c.is_ascii_alphanumeric() || (keycap && c.is_ascii_digit()))
        && (!e.contains('#') && !e.contains('*') || keycap)
}

/// `<:name:id>`: a community emoji used in text or as a reaction.
pub fn custom_emoji_ref(s: &str) -> Option<(&str, i64)> {
    let inner = s.strip_prefix("<:")?.strip_suffix('>')?;
    let (name, id) = inner.rsplit_once(':')?;
    if !expression_name_ok(name) || id.is_empty() || id.len() > 19 || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((name, id.parse().ok().filter(|n| *n > 0)?))
}

/// Every `<:name:id>` in `text`, as `(start, end, name, id)` byte ranges.
pub fn custom_emoji_tokens(text: &str) -> Vec<(usize, usize, &str, i64)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(off) = text[from..].find("<:") {
        let start = from + off;
        // A token is short: look only a little way for its closing `>`.
        let window_end = text[start..].char_indices().nth(64).map_or(text.len(), |(i, _)| start + i);
        match text[start..window_end].find('>') {
            Some(close) => {
                let end = start + close + 1;
                if let Some((name, id)) = custom_emoji_ref(&text[start..end]) {
                    out.push((start, end, name, id));
                    from = end;
                    continue;
                }
                from = start + 2;
            }
            None => from = start + 2,
        }
    }
    out
}

pub const EXPRESSION_NAME_MIN: usize = 2;
pub const EXPRESSION_NAME_MAX: usize = 32;
pub const STICKER_DESCRIPTION_MAX: usize = 100;

fn expression_name_ok(n: &str) -> bool {
    (EXPRESSION_NAME_MIN..=EXPRESSION_NAME_MAX).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The name of a community emoji or sticker: letters, digits and underscores,
/// so it can be typed as `:name:`.
pub fn expression_name(input: &str, field: &'static str) -> Result<String, ValidationError> {
    let n = input.trim();
    if !expression_name_ok(n) {
        return Err(err(
            field,
            format!("Names are {EXPRESSION_NAME_MIN} to {EXPRESSION_NAME_MAX} letters, digits or underscores."),
        ));
    }
    Ok(n.to_string())
}

/// A sticker's optional description (plain text, one line).
pub fn sticker_description(input: &str) -> Result<String, ValidationError> {
    let t: String = input.chars().filter(|c| !c.is_control()).collect();
    let t = t.trim();
    if t.chars().count() > STICKER_DESCRIPTION_MAX {
        return Err(err("description", format!("Descriptions can be up to {STICKER_DESCRIPTION_MAX} characters.")));
    }
    Ok(t.to_string())
}

/// Message text: surrounding blank lines trimmed, newlines and tabs kept,
/// other control characters rejected.
pub fn message_content(input: &str) -> Result<String, ValidationError> {
    let normalised = input.replace("\r\n", "\n");
    let t = normalised.trim();
    if t.is_empty() {
        return Err(err("content", "Messages can't be empty."));
    }
    if t.chars().count() > MESSAGE_MAX {
        return Err(err(
            "content",
            format!("Messages can be up to {MESSAGE_MAX} characters."),
        ));
    }
    if t.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err(err(
            "content",
            "That message contains characters that can't be sent.",
        ));
    }
    Ok(t.to_string())
}

/// "About me": up to [`BIO_MAX`] characters over at most [`BIO_MAX_LINES`]
/// lines. Empty clears it.
pub fn bio(input: &str) -> Result<Option<String>, ValidationError> {
    let normalised = input.replace("\r\n", "\n");
    let t = normalised.trim();
    if t.is_empty() {
        return Ok(None);
    }
    if t.chars().count() > BIO_MAX {
        return Err(err("bio", format!("Keep it to {BIO_MAX} characters.")));
    }
    if t.lines().count() > BIO_MAX_LINES {
        return Err(err("bio", format!("Keep it to {BIO_MAX_LINES} lines.")));
    }
    if t.chars().any(|c| c.is_control() && c != '\n') {
        return Err(err("bio", "That contains characters that can't be saved."));
    }
    Ok(Some(t.to_string()))
}

pub const GUILD_NAME_MAX: usize = 100;
pub const CHANNEL_NAME_MAX: usize = 100;
pub const ROLE_NAME_MAX: usize = 100;
pub const TOPIC_MAX: usize = 1024;
pub const NICKNAME_MAX: usize = 32;

fn required_line(input: &str, field: &'static str, min: usize, max: usize, what: &str) -> Result<String, ValidationError> {
    let t: String = input.split_whitespace().collect::<Vec<_>>().join(" ");
    let n = t.chars().count();
    if n < min {
        return Err(err(field, format!("Give the {what} a name.")));
    }
    if n > max {
        return Err(err(field, format!("Keep it to {max} characters.")));
    }
    if t.chars().any(char::is_control) {
        return Err(err(field, "That contains characters that can't be saved."));
    }
    Ok(t)
}

/// A community name: 2–100 characters, runs of spaces squashed.
pub fn guild_name(input: &str) -> Result<String, ValidationError> {
    let t = required_line(input, "name", 1, GUILD_NAME_MAX, "community")?;
    if t.chars().count() < 2 {
        return Err(err("name", "Use at least 2 characters."));
    }
    Ok(t)
}

pub const TAG_NAME_MAX: usize = 4;

/// A server tag's name: up to 4 letters or numbers, kept uppercase.
pub fn tag_name(input: &str) -> Result<String, ValidationError> {
    let t = input.trim();
    if t.is_empty() {
        return Err(err("name", "Give the tag a name."));
    }
    if t.chars().count() > TAG_NAME_MAX {
        return Err(err("name", format!("Keep it to {TAG_NAME_MAX} characters.")));
    }
    if !t.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(err("name", "Use letters and numbers only."));
    }
    Ok(t.to_ascii_uppercase())
}

/// A server tag's badge: one of the known ids, or none.
pub fn tag_badge(input: &str) -> Result<Option<String>, ValidationError> {
    let v = optional_text(input, "badge", 32)?;
    if let Some(b) = &v {
        if !crate::api::TAG_BADGES.contains(&b.as_str()) {
            return Err(err("badge", "Pick a badge."));
        }
    }
    Ok(v)
}

/// Text channel names look like `general-chat`: lowercase, spaces become
/// dashes, and only letters, numbers, `-` and `_` are kept. Voice channels
/// and categories keep what you typed (one line, up to 100 characters).
pub fn channel_name(input: &str, text: bool) -> Result<String, ValidationError> {
    if !text {
        return required_line(input, "name", 1, CHANNEL_NAME_MAX, "channel");
    }
    let mut out = String::new();
    for c in input.trim().chars().flat_map(char::to_lowercase) {
        if c.is_whitespace() || c == '-' {
            if !out.ends_with('-') && !out.is_empty() {
                out.push('-');
            }
        } else if c.is_alphanumeric() || c == '_' {
            out.push(c);
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        return Err(err("name", "Use letters or numbers in the channel name."));
    }
    if out.chars().count() > CHANNEL_NAME_MAX {
        return Err(err("name", format!("Keep it to {CHANNEL_NAME_MAX} characters.")));
    }
    Ok(out)
}

pub fn role_name(input: &str) -> Result<String, ValidationError> {
    let t = required_line(input, "name", 1, ROLE_NAME_MAX, "role")?;
    if t.eq_ignore_ascii_case("@everyone") {
        return Err(err("name", "That name is taken by the built-in role."));
    }
    Ok(t)
}

/// A channel topic: up to 1024 characters, line breaks allowed. Empty clears it.
pub fn topic(input: &str) -> Result<Option<String>, ValidationError> {
    let normalised = input.replace("\r\n", "\n");
    let t = normalised.trim();
    if t.is_empty() {
        return Ok(None);
    }
    if t.chars().count() > TOPIC_MAX {
        return Err(err("topic", format!("Keep it to {TOPIC_MAX} characters.")));
    }
    if t.chars().any(|c| c.is_control() && c != '\n') {
        return Err(err("topic", "That contains characters that can't be saved."));
    }
    Ok(Some(t.to_string()))
}

/// A nickname in one community. Empty clears it.
pub fn nickname(input: &str) -> Result<Option<String>, ValidationError> {
    optional_text(input, "nickname", NICKNAME_MAX)
}

/// Device descriptions are informational: trim and truncate rather than fail.
pub fn device_label(input: Option<&str>) -> Option<String> {
    let t: String = input?
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect();
    (!t.is_empty()).then_some(t)
}

/// Longest search the server accepts.
pub const SEARCH_QUERY_MAX: usize = 200;
/// Most words used in one search.
pub const SEARCH_TERMS_MAX: usize = 8;

/// The words of a search: lowercase letters and digits only, so nothing a
/// user types can be read as search syntax by either database. The last word
/// is matched as a prefix by the server (so results appear while typing).
pub fn search_terms(input: &str) -> Result<Vec<String>, ValidationError> {
    if input.chars().count() > SEARCH_QUERY_MAX {
        return Err(err("q", format!("Searches can be up to {SEARCH_QUERY_MAX} characters.")));
    }
    let terms: Vec<String> = input
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase().chars().take(40).collect::<String>())
        .take(SEARCH_TERMS_MAX)
        .collect();
    if terms.is_empty() {
        return Err(err("q", "Search for at least one letter or number."));
    }
    Ok(terms)
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_kind_of_emoji_is_accepted() {
        for e in [
            "😀", "❤️", "👍🏽", "🇿🇦", "1️⃣", "#️⃣", "*️⃣", "👨‍👩‍👧‍👦", "🧑🏽‍❤️‍💋‍🧑🏿", "🏴󠁧󠁢󠁥󠁮󠁧󠁿", "©️", "™️",
        ] {
            assert!(super::emoji(e).is_ok(), "{e} should be accepted");
            assert!(super::status_emoji(e).is_ok(), "{e} should be a valid status emoji");
        }
        for bad in ["a", "1", "#", "*", "lol", "😀 😀", "", "<:x:1>x", &"😀".repeat(20)] {
            assert!(super::emoji(bad).is_err(), "{bad:?} should be refused");
        }
    }

    #[test]
    fn emoji_tokens_are_found_in_text() {
        let t = "hi <:cat_a:12> and <:no:x> <:dog_b:34><:cat_a:12> <: <:ünï:5>";
        let f: Vec<_> = super::custom_emoji_tokens(t).into_iter().map(|(_, _, n, i)| (n, i)).collect();
        assert_eq!(f, vec![("cat_a", 12), ("dog_b", 34), ("cat_a", 12)]);
        let (s, e, ..) = super::custom_emoji_tokens(t)[0];
        assert_eq!(&t[s..e], "<:cat_a:12>");
        assert!(super::custom_emoji_tokens("").is_empty());
    }

    #[test]
    fn community_emoji_references() {
        assert_eq!(super::custom_emoji_ref("<:party_cat:12345>"), Some(("party_cat", 12345)));
        assert!(super::emoji("<:party_cat:12345>").is_ok());
        for bad in ["<:a:1>", "<:bad name:1>", "<:ok:>", "<:ok:abc>", "<:ok:0>", "<ok:1>", "<:ok:1", "<:ok:99999999999999999999>", "<::1>"] {
            assert!(super::custom_emoji_ref(bad).is_none(), "{bad}");
        }
        assert!(super::expression_name("party_cat", "name").is_ok());
        assert!(super::expression_name("x", "name").is_err());
        assert!(super::expression_name("no spaces", "name").is_err());
        assert!(super::expression_name("ünï", "name").is_err());
    }

    use super::*;

    #[test]
    fn filenames_are_made_safe() {
        assert_eq!(filename("C:\\Users\\me\\cat.png").unwrap(), "cat.png");
        assert_eq!(filename("../../etc/passwd").unwrap(), "passwd");
        assert_eq!(filename(".hidden").unwrap(), "hidden");
        assert_eq!(filename("photo\u{202E}gpj.exe").unwrap(), "photogpj.exe");
        assert_eq!(filename("a\0b\n.txt").unwrap(), "ab.txt");
        assert!(filename("").is_err());
        assert!(filename("/").is_err());
        assert!(filename("...").is_err());
        let long = format!("{}.pdf", "é".repeat(200));
        let out = filename(&long).unwrap();
        assert!(out.len() <= 120 && out.ends_with(".pdf"));
    }

    #[test]
    fn community_names() {
        use super::*;
        assert_eq!(guild_name("  My   Club ").unwrap(), "My Club");
        assert!(guild_name("x").is_err());
        assert!(guild_name(&"a".repeat(101)).is_err());
        assert_eq!(channel_name(" General  Chat!! ", true).unwrap(), "general-chat");
        assert_eq!(channel_name("Ünïcode ok", true).unwrap(), "ünïcode-ok");
        assert!(channel_name("!!!", true).is_err());
        assert_eq!(channel_name("  Gaming Lounge ", false).unwrap(), "Gaming Lounge");
        assert!(role_name("@everyone").is_err());
        assert_eq!(topic("  \n ").unwrap(), None);
        assert!(topic("a\u{7}").is_err());
    }

    #[test]
    fn bio_rules() {
        use super::*;
        assert_eq!(bio("  \n ").unwrap(), None);
        assert_eq!(bio(" hi\r\nthere ").unwrap().as_deref(), Some("hi\nthere"));
        assert!(bio(&"a".repeat(BIO_MAX + 1)).is_err());
        assert!(bio(&"a\n".repeat(BIO_MAX_LINES + 1)).is_err());
        assert!(bio("tab\there").is_err());
    }

    #[test]
    fn message_content_rules() {
        use super::*;
        assert_eq!(message_content("  hi\nthere \n").unwrap(), "hi\nthere");
        assert!(message_content(" \n\t ").is_err());
        assert_eq!(message_content("a\r\nb").unwrap(), "a\nb");
        assert!(message_content("a\u{7}b").is_err());
        assert!(message_content(&"x".repeat(MESSAGE_MAX)).is_ok());
        assert!(message_content(&"x".repeat(MESSAGE_MAX + 1)).is_err());
        assert_eq!(
            message_content("é".repeat(MESSAGE_MAX).as_str())
                .unwrap()
                .chars()
                .count(),
            MESSAGE_MAX
        );
    }

    #[test]
    fn emails() {
        assert_eq!(
            email("  Ann@Example.COM ", "email").unwrap(),
            "ann@example.com"
        );
        for bad in [
            "",
            "ann",
            "ann@",
            "@x.com",
            "ann@localhost",
            "a b@x.com",
            "ann@x.com.",
            "a@@x.com",
        ] {
            assert!(email(bad, "email").is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn usernames() {
        assert_eq!(username(" Ann_99 ").unwrap(), "Ann_99");
        assert!(username("a.b").is_ok());
        for bad in [
            "a",
            ".ann",
            "ann.",
            "a..b",
            "ann smith",
            "ännä",
            &"x".repeat(33),
        ] {
            assert!(username(bad).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn passwords() {
        assert!(password("12345678", "password").is_ok());
        assert!(password("1234567", "password").is_err());
        assert!(password(&"x".repeat(129), "password").is_err());
        assert!(password("abc\u{0}defgh", "password").is_err());
        // Multi-byte characters count once each.
        assert!(password("ééééééé", "password").is_err());
    }

    #[test]
    fn optional_fields() {
        assert_eq!(optional_text("  ", "x", 10).unwrap(), None);
        assert_eq!(optional_text(" hi ", "x", 10).unwrap(), Some("hi".into()));
        assert!(optional_text("line\nbreak", "x", 20).is_err());
        assert!(status_emoji("🎧").unwrap().is_some());
        assert_eq!(status_emoji(" <:party_cat:12345> ").unwrap().as_deref(), Some("<:party_cat:12345>"));
        assert!(status_emoji("<:bad name:1>").is_err());
        assert!(status_emoji("lol").is_err());
        assert_eq!(device_label(Some("  laptop\n ")), Some("laptop".into()));
        assert_eq!(device_label(Some("   ")), None);
    }

    #[test]
    fn search_terms_keep_only_words() {
        assert_eq!(search_terms("  Hello, WORLD! \"quo*te\" -x OR (y) ").unwrap(), ["hello", "world", "quo", "te", "x", "or", "y"]);
        assert_eq!(search_terms("café ünï 42").unwrap(), ["café", "ünï", "42"]);
        assert!(search_terms("  !!! -- ").is_err());
        assert!(search_terms(&"a".repeat(201)).is_err());
        assert_eq!(search_terms(&"w ".repeat(20)).unwrap().len(), SEARCH_TERMS_MAX);
    }
}
