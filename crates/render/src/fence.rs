//! Find the drawing block of an Obsidian `.excalidraw.md` file. Shared by the renderer and the
//! editor (which needs the byte offsets to write the file back around the block).
//!
//! Fences are whole lines: an opening fence is ```` ```json ```` or ```` ```compressed-json ````
//! (plus whitespace), the block ends at the next line that is just ```` ``` ```` (trailing
//! whitespace and `\r` allowed), so a ```` ``` ```` inside a JSON string does not end it.
//!
//! The drawing is the block the Obsidian Excalidraw plugin reads: the first `json` /
//! `compressed-json` block that directly follows a `# Drawing` / `## Drawing` heading
//! (`DRAWING_REG` / `DRAWING_COMPRESSED_REG` in the plugin, which take the first such heading).
//! Without a Drawing heading it is the last such block in the file, since the plugin writes the
//! drawing at the end of the note.

use std::ops::Range;

/// How the drawing JSON is encoded in its block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    /// Plain JSON (```` ```json ````).
    Json,
    /// LZ-String `compressToBase64` (```` ```compressed-json ````).
    CompressedJson,
}

/// A fenced drawing block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub lang: Lang,
    /// Byte range of the body: from just after the opening fence's line break to the start of
    /// the closing fence line (so it includes the newline before the closing fence).
    pub body: Range<usize>,
}

/// The drawing block of an Obsidian markdown file, if it has one.
pub fn drawing_block(text: &str) -> Option<Block> {
    // (line start, line end incl. its break, content without the break).
    let mut lines = Vec::new();
    let mut offset = 0;
    for raw in text.split_inclusive('\n') {
        let line = raw.strip_suffix('\n').unwrap_or(raw);
        lines.push((offset, offset + raw.len(), line.strip_suffix('\r').unwrap_or(line)));
        offset += raw.len();
    }
    // The block opened on line `i` and the index of its closing line. Only the drawing languages
    // count, and no other fences are tracked: `## Text Elements` entries are raw user text and
    // may start with ``` on any line.
    let block_at = |i: usize| -> Option<(Block, usize)> {
        let lang = match lines[i].2.strip_prefix("```")?.trim() {
            "json" => Lang::Json,
            "compressed-json" => Lang::CompressedJson,
            _ => return None,
        };
        let close = (i + 1..lines.len()).find(|&j| lines[j].2.trim_end() == "```")?;
        Some((Block { lang, body: lines[i].1..lines[close].0 }, close))
    };
    // Like the plugin: a Drawing heading, anything without a fence, then the block.
    for h in (0..lines.len()).filter(|&i| matches!(lines[i].2.trim_end(), "# Drawing" | "## Drawing")) {
        if let Some(fence) = (h + 1..lines.len()).find(|&i| lines[i].2.starts_with("```"))
            && let Some((block, _)) = block_at(fence)
        {
            return Some(block);
        }
    }
    let mut last = None;
    let mut i = 0;
    while i < lines.len() {
        match block_at(i) {
            Some((block, close)) => {
                last = Some(block);
                i = close + 1;
            }
            None => i += 1,
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(text: &str) -> (Lang, &str) {
        let b = drawing_block(text).expect("a drawing block");
        (b.lang, &text[b.body])
    }

    #[test]
    fn takes_the_block_under_the_drawing_heading_not_an_example_in_the_prose() {
        let text = "# Notes\n```json\n{\"example\":1}\n```\n```compressed-json\nNOPE\n```\n# Excalidraw Data\n\
                    ## Text Elements\n## Drawing\na ```\n``` b ^x\n\n%%\r\n## Drawing\r\n```json\r\n{\"elements\":[\"```\"]}\r\n```\r\n%%\r\n";
        assert_eq!(body(text), (Lang::Json, "{\"elements\":[\"```\"]}\r\n"));
    }

    #[test]
    fn without_a_heading_the_last_block_wins() {
        let text = "```json\n{\"a\":1}\n```\ntext\n```compressed-json\nABC\n```";
        assert_eq!(body(text), (Lang::CompressedJson, "ABC\n"));
        assert!(drawing_block("```json\n{}\n").is_none(), "an unclosed block is no block");
        assert!(drawing_block("```jsonc\n{}\n```\n").is_none());
    }
}
