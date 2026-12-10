//! Mentions live in message text as tokens, so renaming a user, role or
//! channel never breaks old messages:
//!
//! - `<@123>` a person, `<@&123>` a role, `<#123>` a channel
//! - `@everyone` everyone who can see the channel
//!
//! [`parse`] only finds tokens. The server decides which of them are allowed
//! to notify anyone (the person must be able to see the channel, `@everyone`
//! needs MENTION_EVERYONE, and so on).

/// Most distinct mentions of each kind that count in one message.
pub const MAX_MENTIONS: usize = 50;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub users: Vec<i64>,
    pub roles: Vec<i64>,
    pub channels: Vec<i64>,
    pub everyone: bool,
}

pub fn parse(text: &str) -> Parsed {
    let mut out = Parsed::default();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'<' => {
                if let Some((kind, id, len)) = token(&bytes[i..]) {
                    let list = match kind {
                        b'@' => &mut out.users,
                        b'&' => &mut out.roles,
                        _ => &mut out.channels,
                    };
                    if list.len() < MAX_MENTIONS && !list.contains(&id) {
                        list.push(id);
                    }
                    i += len;
                    continue;
                }
            }
            b'@' if text[i..].starts_with("@everyone") => {
                // Not part of a longer word, e.g. an email address.
                let before_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
                let after = bytes.get(i + 9).copied();
                if before_ok && !after.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_') {
                    out.everyone = true;
                }
                i += 9;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// `<@123>`, `<@&123>` or `<#123>` at the start of `b`: (marker, id, length).
fn token(b: &[u8]) -> Option<(u8, i64, usize)> {
    let marker = match (b.get(1)?, b.get(2)?) {
        (b'@', b'&') => b'&',
        (b'@', _) => b'@',
        (b'#', _) => b'#',
        _ => return None,
    };
    let start = if marker == b'&' { 3 } else { 2 };
    let digits = b[start..].iter().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 19 || b.get(start + digits) != Some(&b'>') {
        return None;
    }
    let id: i64 = std::str::from_utf8(&b[start..start + digits]).ok()?.parse().ok()?;
    (id > 0).then_some((marker, id, start + digits + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_each_kind_once() {
        let p = parse("hi <@12> and <@12> and <@&7> in <#9> @everyone!");
        assert_eq!(p.users, vec![12]);
        assert_eq!(p.roles, vec![7]);
        assert_eq!(p.channels, vec![9]);
        assert!(p.everyone);
    }

    #[test]
    fn ignores_malformed_tokens() {
        for s in ["<@>", "<@abc>", "<@12", "<@-5>", "<@0>", "<@99999999999999999999>", "a@everyone", "@everyones", "mail@everyone.com"] {
            assert_eq!(parse(s), Parsed::default(), "{s}");
        }
    }

    #[test]
    fn caps_the_number_of_mentions() {
        let text: String = (1..200).map(|i| format!("<@{i}>")).collect();
        assert_eq!(parse(&text).users.len(), MAX_MENTIONS);
    }
}
