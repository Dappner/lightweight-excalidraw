//! Obsidian `.excalidraw.md`: everything outside the drawing block is kept verbatim, the block is
//! re-encoded the way it was encoded, and the `## Text Elements` section is kept in step with the
//! text elements the way the Obsidian Excalidraw plugin writes it (`text ^id`, blank line between
//! entries).

use std::collections::BTreeMap;

use crate::Error;

/// A parsed Obsidian file: the text before the block, the block's flavour and layout, the text after.
#[derive(Debug, Clone)]
pub(crate) struct Markdown {
    /// Everything up to and including the opening ```` ```compressed-json ```` / ```` ```json ```` line.
    pub before: String,
    /// Whitespace between the encoded body and the closing fence (normally one newline).
    pub body_end: String,
    /// Everything from the closing fence on.
    pub after: String,
    pub compressed: bool,
    /// Characters per line of the compressed base64 body, and what separates the lines.
    pub chunk: usize,
    pub chunk_separator: &'static str,
}

/// Split an Obsidian file into its text, the drawing JSON and the layout of the block.
pub(crate) fn parse(text: &str) -> Result<(Markdown, String), Error> {
    let (lang, body_start, body_end) = if let Some((s, e)) = find_block(text, "compressed-json") {
        ("compressed-json", s, e)
    } else if let Some((s, e)) = find_block(text, "json") {
        ("json", s, e)
    } else {
        return Err(Error::Format("no compressed-json or json drawing block found".into()));
    };
    let body = &text[body_start..body_end];
    let trimmed_end = body.trim_end();
    let tail = &body[trimmed_end.len()..];
    let compressed = lang == "compressed-json";

    let (json, chunk, chunk_separator) = if compressed {
        let lines: Vec<&str> = trimmed_end.trim_start().split('\n').map(str::trim).collect();
        let non_empty: Vec<&&str> = lines.iter().filter(|l| !l.is_empty()).collect();
        let chunk =
            if non_empty.len() > 1 { non_empty[0].len() } else { 1024.max(non_empty.first().map_or(0, |l| l.len())) };
        let separator = if lines.len() > 1 && lines[1].is_empty() { "\n\n" } else { "\n" };
        let b64: String = trimmed_end.chars().filter(|c| !c.is_whitespace()).collect();
        let units = lz_str::decompress_from_base64(&b64)
            .ok_or_else(|| Error::Format("could not decompress the compressed-json block".into()))?;
        let json = String::from_utf16(&units)
            .map_err(|_| Error::Format("compressed-json block is not valid UTF-16".into()))?;
        (json, chunk, separator)
    } else {
        (trimmed_end.to_string(), 0, "\n")
    };

    Ok((
        Markdown {
            before: text[..body_start].to_string(),
            body_end: tail.to_string(),
            after: text[body_end..].to_string(),
            compressed,
            chunk,
            chunk_separator,
        },
        json,
    ))
}

/// `(body start, body end)` of the first ```` ```lang ```` block.
fn find_block(text: &str, lang: &str) -> Option<(usize, usize)> {
    let fence = format!("```{lang}");
    let mut search = 0;
    while let Some(rel) = text[search..].find(&fence) {
        let start = search + rel;
        let after = start + fence.len();
        let rest = &text[after..];
        let line_end = rest.find('\n')?;
        // The info string must end here (so `json` does not match `jsonc`), and the fence must
        // start its line.
        let at_line_start = start == 0 || text[..start].ends_with('\n');
        if rest[..line_end].trim().is_empty() && at_line_start {
            let body_start = after + line_end + 1;
            let end = text[body_start..].find("```")?;
            return Some((body_start, body_start + end));
        }
        search = after;
    }
    None
}

impl Markdown {
    /// Assemble the file around a freshly serialised drawing JSON.
    pub fn assemble(&self, json: &str) -> String {
        let body = if self.compressed {
            let b64 = lz_str::compress_to_base64(json);
            let chunk = self.chunk.max(1);
            let mut out = String::with_capacity(b64.len() + b64.len() / chunk * 2);
            for (i, piece) in b64.as_bytes().chunks(chunk).enumerate() {
                if i > 0 {
                    out.push_str(self.chunk_separator);
                }
                // base64 is ASCII
                out.push_str(std::str::from_utf8(piece).unwrap_or_default());
            }
            out
        } else {
            json.to_string()
        };
        let tail = if self.body_end.is_empty() { "\n" } else { self.body_end.as_str() };
        format!("{}{}{}{}", self.before, body, tail, self.after)
    }

    /// Bring the `## Text Elements` section in line with `texts` (`(id, text)` in element order).
    /// The section is only rewritten if its entries differ, so untouched files stay byte-identical.
    pub fn sync_text_elements(&mut self, texts: &[(String, String)]) {
        const HEADING: &str = "## Text Elements\n";
        let Some(pos) = self.before.find(HEADING) else { return };
        let start = pos + HEADING.len();
        // The section ends at the next section the Obsidian plugin writes, or the drawing block.
        // Only these exact markers count: entries are raw text and may contain `# ` or `%%` lines.
        const NEXT: [&str; 5] =
            ["\n## Element Links\n", "\n## Embedded Files\n", "\n%%\n", "\n## Drawing\n", "\n# Drawing\n"];
        let rest = &self.before[start..];
        let end = NEXT.iter().filter_map(|m| rest.find(m).map(|i| i + 1)).min().unwrap_or(rest.len());
        let section = &rest[..end];
        if parse_entries(section) == texts.iter().cloned().collect::<BTreeMap<_, _>>() {
            return;
        }
        let mut new = String::new();
        for (id, text) in texts {
            new.push_str(text);
            new.push_str(" ^");
            new.push_str(id);
            new.push_str("\n\n");
        }
        self.before.replace_range(start..start + end, &new);
    }
}

/// Entries of a `## Text Elements` section: `text ^id`, separated by blank lines.
fn parse_entries(section: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for entry in section.split("\n\n") {
        let entry = entry.trim_matches('\n');
        let Some(caret) = entry.rfind(" ^") else { continue };
        let id = &entry[caret + 2..];
        if id.is_empty() || id.contains(char::is_whitespace) {
            continue;
        }
        out.insert(id.to_string(), entry[..caret].to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r##"{"type":"excalidraw","elements":[],"appState":{}}"##;

    fn md(body: &str) -> String {
        format!(
            "---\nexcalidraw-plugin: parsed\n---\n\n# Excalidraw Data\n\n## Text Elements\nHello ^abc12345\n\n%%\n## Drawing\n```{body}```\n%%\n"
        )
    }

    #[test]
    fn text_entries_that_look_like_headings_do_not_duplicate_the_section() {
        let text = md(&format!("json\n{JSON}\n"));
        let (mut m, json) = parse(&text).unwrap();
        let texts =
            vec![("A".to_string(), "Notes\n# todo\n## more".to_string()), ("B".to_string(), "Other".to_string())];
        m.sync_text_elements(&texts);
        let once = m.assemble(&json);
        m.sync_text_elements(&texts);
        assert_eq!(m.assemble(&json), once, "a second sync changes nothing");
        assert!(once.contains("## Text Elements\nNotes\n# todo\n## more ^A\n\nOther ^B\n\n%%\n## Drawing"), "{once}");
    }

    #[test]
    fn parses_and_reassembles_plain_json() {
        let text = md(&format!("json\n{JSON}\n"));
        let (m, json) = parse(&text).unwrap();
        assert_eq!(json, JSON);
        assert_eq!(m.assemble(&json), text);
    }

    #[test]
    fn parses_and_reassembles_compressed_json_with_the_same_chunking() {
        let big =
            format!(r#"{{"type":"excalidraw","elements":[{}],"appState":{{}}}}"#, vec![r#"{"id":"a"}"#; 200].join(","));
        let b64 = lz_str::compress_to_base64(&big);
        let chunked: Vec<&str> = b64.as_bytes().chunks(256).map(|c| std::str::from_utf8(c).unwrap()).collect();
        for sep in ["\n", "\n\n"] {
            let text = md(&format!("compressed-json\n{}\n", chunked.join(sep)));
            let (m, json) = parse(&text).unwrap();
            assert_eq!(json, big);
            assert_eq!((m.chunk, m.chunk_separator), (256, sep));
            assert_eq!(m.assemble(&json), text, "separator {sep:?}");
        }
    }

    #[test]
    fn text_elements_are_only_rewritten_when_they_differ() {
        let text = md(&format!("json\n{JSON}\n"));
        let (mut m, _) = parse(&text).unwrap();
        let before = m.before.clone();
        m.sync_text_elements(&[("abc12345".into(), "Hello".into())]);
        assert_eq!(m.before, before);
        m.sync_text_elements(&[("abc12345".into(), "Hi\nthere".into()), ("zzzzzzzz".into(), "New".into())]);
        assert!(
            m.before.contains("## Text Elements\nHi\nthere ^abc12345\n\nNew ^zzzzzzzz\n\n%%\n## Drawing"),
            "{}",
            m.before
        );
    }

    #[test]
    fn no_block_is_an_error() {
        assert!(parse("# nothing").is_err());
    }
}
