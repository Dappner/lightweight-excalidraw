//! Element links (`link`): normalising them the way Excalidraw does before they are used, and
//! telling what a link points at.
//!
//! [`normalize_link`] ports `data/url.ts` (`normalizeLink`) with the `sanitizeUrl` of
//! `@braintree/sanitize-url` 6.0.2, which Excalidraw 0.18 depends on: `javascript:`, `data:` and
//! `vbscript:` links (also when hidden behind HTML entities or control characters) become
//! `about:blank`. [`element_link_id`] ports `parseElementLinkFromURL` (`element/elementLink.ts`).
//! [`openable_url`] is this app's own gate before anything is handed to the operating system:
//! only `http`, `https` and `mailto` pass.

/// What a link that must not be followed is replaced with (`BLANK_URL`).
pub const BLANK_URL: &str = "about:blank";

/// `ELEMENT_LINK_KEY`: the query parameter of a link to an element of the same scene.
pub const ELEMENT_LINK_KEY: &str = "element";

/// `normalizeLink`: trim, escape double quotes, then `sanitizeUrl`. Empty stays empty.
pub fn normalize_link(link: &str) -> String {
    let link = link.trim();
    if link.is_empty() {
        return String::new();
    }
    // `escapeDoubleQuotes`
    sanitize_url(&link.replace('"', "&quot;"))
}

/// `sanitizeUrl` of `@braintree/sanitize-url` 6.0.2.
fn sanitize_url(url: &str) -> String {
    let decoded = decode_html_characters(url);
    let without_ctrl_entities = remove_ctrl_entities(&decoded);
    let sanitized: String = without_ctrl_entities.chars().filter(|c| !is_ctrl_character(*c)).collect();
    let sanitized = sanitized.trim();
    if sanitized.is_empty() {
        return BLANK_URL.into();
    }
    // `isRelativeUrlWithoutProtocol`
    if sanitized.starts_with(['.', '/']) {
        return sanitized.into();
    }
    let Some(scheme) = url_scheme(sanitized) else { return sanitized.into() };
    if is_invalid_protocol(scheme) {
        return BLANK_URL.into();
    }
    sanitized.into()
}

/// `ctrlCharactersRegex`: `[\u0000-\u001F\u007F-\u009F\u2000-\u200D\uFEFF]`.
fn is_ctrl_character(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{2000}'..='\u{200d}' | '\u{feff}')
}

/// `\w` in a JavaScript regular expression without the `u` flag.
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `decodeHtmlCharacters`: every `&#<word chars>` (with an optional `;`) becomes
/// `String.fromCharCode(<word chars>)`.
fn decode_html_characters(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find("&#") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let len = after.find(|c: char| !is_word(c)).unwrap_or(after.len());
        if len == 0 {
            out.push_str("&#");
            rest = after;
            continue;
        }
        out.push(from_char_code(&after[..len]));
        rest = &after[len..];
        if let Some(r) = rest.strip_prefix(';') {
            rest = r;
        }
    }
    out.push_str(rest);
    out
}

/// `String.fromCharCode(Number(s))`: JavaScript's `ToNumber` of a string (decimal, `0x`, `0o`,
/// `0b`, or `NaN`, which is 0), then `ToUint16`. A lone surrogate becomes U+FFFD.
fn from_char_code(s: &str) -> char {
    let lower = s.to_ascii_lowercase();
    let n: f64 = if let Some(h) = lower.strip_prefix("0x") {
        u64::from_str_radix(h, 16).map_or(f64::NAN, |v| v as f64)
    } else if let Some(o) = lower.strip_prefix("0o") {
        u64::from_str_radix(o, 8).map_or(f64::NAN, |v| v as f64)
    } else if let Some(b) = lower.strip_prefix("0b") {
        u64::from_str_radix(b, 2).map_or(f64::NAN, |v| v as f64)
    } else if lower.chars().all(|c| c.is_ascii_digit() || c == 'e') && !lower.starts_with('e') {
        lower.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    };
    let code = if n.is_finite() { (n.trunc().rem_euclid(65536.0)) as u32 } else { 0 };
    char::from_u32(code).unwrap_or('\u{fffd}')
}

/// `htmlCtrlEntityRegex`: removes `&newline;` and `&tab;`, case-insensitively.
fn remove_ctrl_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        let lower = after.get(..9).unwrap_or(after).to_ascii_lowercase();
        if lower.starts_with("&newline;") {
            rest = &after[9..];
        } else if lower.starts_with("&tab;") {
            rest = &after[5..];
        } else {
            out.push('&');
            rest = &after[1..];
        }
    }
    out.push_str(rest);
    out
}

/// `urlSchemeRegex` (`^.+(:|&colon;)`): the longest prefix of at least one character before a
/// `:` or `&colon;`, with it.
fn url_scheme(s: &str) -> Option<&str> {
    let colon = s.char_indices().skip(1).filter(|(_, c)| *c == ':').map(|(i, _)| i + 1).last();
    let entity = s.match_indices("&colon;").filter(|(i, _)| *i >= 1).map(|(i, m)| i + m.len()).last();
    let end = colon.max(entity)?;
    Some(&s[..end])
}

/// `invalidProtocolRegex` (`^([^\w]*)(javascript|data|vbscript)`, case-insensitive).
fn is_invalid_protocol(scheme: &str) -> bool {
    let rest = scheme.trim_start_matches(|c: char| !is_word(c)).to_ascii_lowercase();
    ["javascript", "data", "vbscript"].iter().any(|p| rest.starts_with(p))
}

/// `parseElementLinkFromURL`: the `element` query parameter of `link`, decoded like
/// `URLSearchParams` does. `None` without one (or an empty one).
pub fn element_link_id(link: &str) -> Option<String> {
    let link = link.trim();
    let query = link.split_once('?')?.1;
    let query = query.split_once('#').map_or(query, |(q, _)| q);
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        (percent_decode(key) == ELEMENT_LINK_KEY).then(|| percent_decode(value)).filter(|id| !id.is_empty())
    })
}

/// `application/x-www-form-urlencoded` decoding: `+` is a space, `%XX` a byte.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = |b: u8| (b as char).to_digit(16);
                match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    (Some(hi), Some(lo)) => {
                        out.push((hi * 16 + lo) as u8);
                        i += 2;
                    }
                    _ => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The URL to hand to the operating system for `link`, if it may be opened: after
/// [`normalize_link`], only `http:`, `https:` (with a host) and `mailto:` links. A link without a
/// scheme whose first part looks like a host name (`example.com/page`) is opened as `https://`;
/// anything else without a scheme (relative paths, `#anchors`, Obsidian's `[[note]]` links) is not
/// opened. Never `file:`, `javascript:` or another scheme.
pub fn openable_url(link: &str) -> Option<String> {
    let link = normalize_link(link);
    if link.is_empty() || link.chars().any(char::is_whitespace) {
        return None;
    }
    match scheme_of(&link) {
        Some(scheme) => match scheme.to_ascii_lowercase().as_str() {
            "http" | "https" => {
                let rest = &link[scheme.len() + 1..];
                let host = rest.strip_prefix("//")?;
                let host = host.split(['/', '?', '#']).next().unwrap_or("");
                (!host.is_empty()).then_some(link)
            }
            "mailto" => (link.len() > "mailto:".len()).then_some(link),
            _ => None,
        },
        None => {
            if link.starts_with(['/', '.', '#', '[', '?']) {
                return None;
            }
            let host = link.split(['/', '?', '#']).next().unwrap_or("");
            let looks_like_host = host.contains('.')
                && !host.starts_with('.')
                && !host.ends_with('.')
                && host.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | ':' | '@'));
            looks_like_host.then(|| format!("https://{link}"))
        }
    }
}

/// The URL scheme of `link` (RFC 3986: a letter, then letters, digits, `+`, `-` or `.`, before
/// the first `:`), if it has one.
fn scheme_of(link: &str) -> Option<&str> {
    let end = link.find(':')?;
    let scheme = &link[..end];
    let mut chars = scheme.chars();
    let first = chars.next()?;
    (first.is_ascii_alphabetic() && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
        .then_some(scheme)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_link_matches_excalidraw() {
        assert_eq!(normalize_link("  https://excalidraw.com  "), "https://excalidraw.com");
        assert_eq!(normalize_link("   "), "");
        assert_eq!(normalize_link("example.com"), "example.com");
        assert_eq!(normalize_link("/relative"), "/relative");
        assert_eq!(normalize_link("mailto:a@b.c"), "mailto:a@b.c");
        assert_eq!(normalize_link(r#"https://x.com/"a""#), "https://x.com/&quot;a&quot;");
        // Dangerous schemes, however they are disguised.
        for bad in [
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            "  javascript:alert(1)",
            "java\u{0}script:alert(1)",
            "java&#09;script:alert(1)",
            "&#106;avascript:alert(1)",
            "&#0000106&#0000097&#0000118&#0000097&#0000115&#0000099&#0000114&#0000105&#0000112&#0000116&#0000058;alert(1)",
            "javascript&colon;alert(1)",
            "jav&tab;ascript:alert(1)",
            "data:text/html;base64,PHNjcmlwdD4=",
            "vbscript:msgbox(1)",
            "\u{200b}javascript:alert(1)",
        ] {
            assert_eq!(normalize_link(bad), BLANK_URL, "{bad:?}");
        }
        // `file:` is not one of sanitizeUrl's, so it survives normalising (but is never opened).
        assert_eq!(normalize_link("file:///etc/passwd"), "file:///etc/passwd");
    }

    #[test]
    fn only_web_and_mail_links_are_opened() {
        assert_eq!(openable_url("https://excalidraw.com/x?y=1").as_deref(), Some("https://excalidraw.com/x?y=1"));
        assert_eq!(openable_url("HTTP://example.com").as_deref(), Some("HTTP://example.com"));
        assert_eq!(openable_url("mailto:someone@example.com").as_deref(), Some("mailto:someone@example.com"));
        assert_eq!(openable_url("example.com/page").as_deref(), Some("https://example.com/page"));
        for no in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "FILE:///C:/Windows",
            "data:text/html,hi",
            "about:blank",
            "ftp://example.com",
            "smb://server/share",
            "/etc/passwd",
            "./notes.md",
            "#section",
            "[[Some note]]",
            "http:/no-host",
            "https://",
            "mailto:",
            "two words.com",
            "",
            "localhost:3000",
            "C:\\Windows\\system32",
        ] {
            assert_eq!(openable_url(no), None, "{no:?}");
        }
    }

    #[test]
    fn element_links_carry_the_element_id() {
        assert_eq!(element_link_id("https://excalidraw.com/?element=abc123").as_deref(), Some("abc123"));
        assert_eq!(element_link_id("https://x.com/?a=1&element=a%2Db#json=1,2").as_deref(), Some("a-b"));
        assert_eq!(element_link_id("https://x.com/?element="), None);
        assert_eq!(element_link_id("https://x.com/#element=abc"), None);
        assert_eq!(element_link_id("https://x.com/"), None);
    }
}
