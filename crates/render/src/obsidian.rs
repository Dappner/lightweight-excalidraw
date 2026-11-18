//! Obsidian's `.excalidraw.md`: the drawing JSON lives in a fenced code block, either
//! `compressed-json` (LZ-String `compressToBase64`) or plain `json`.

use crate::Error;

/// Pull the drawing JSON out of an Obsidian Excalidraw markdown file.
pub fn extract_json(markdown: &str) -> Result<String, Error> {
    if let Some(block) = fenced_block(markdown, "compressed-json") {
        let b64: String = block.chars().filter(|c| !c.is_whitespace()).collect();
        let units = lz_str::decompress_from_base64(&b64)
            .ok_or_else(|| Error::Format("could not decompress the compressed-json block".into()))?;
        return String::from_utf16(&units)
            .map_err(|_| Error::Format("compressed-json block is not valid UTF-16".into()));
    }
    if let Some(block) = fenced_block(markdown, "json") {
        return Ok(block.to_string());
    }
    Err(Error::Format("no compressed-json or json drawing block found".into()))
}

/// The content of the first ```` ```lang ```` fenced block.
fn fenced_block<'a>(text: &'a str, lang: &str) -> Option<&'a str> {
    let fence = format!("```{lang}");
    let mut search = 0;
    while let Some(rel) = text[search..].find(&fence) {
        let start = search + rel;
        let after = start + fence.len();
        // The info string must end here (so `json` does not match `jsonc`).
        let rest = &text[after..];
        let line_end = rest.find('\n')?;
        if rest[..line_end].trim().is_empty() {
            let body = &rest[line_end + 1..];
            let end = body.find("```")?;
            return Some(&body[..end]);
        }
        search = after;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r##"{"type":"excalidraw","elements":[{"id":"a","type":"rectangle","x":1,"y":2,"width":30,"height":40}],"appState":{"viewBackgroundColor":"#ffffff"}}"##;

    #[test]
    fn plain_json_block() {
        let md = format!("---\nexcalidraw-plugin: parsed\n---\n\n%%\n# Drawing\n```json\n{JSON}\n```\n%%\n");
        assert_eq!(extract_json(&md).unwrap().trim(), JSON);
    }

    #[test]
    fn compressed_block_from_real_lz_string() {
        // Produced by the npm `lz-string` package: LZString.compressToBase64(JSON), wrapped at 64 columns the
        // way the Obsidian plugin writes it.
        let compressed = include_str!("../tests/data/obsidian_compressed.txt");
        let md = format!("# Excalidraw Data\n\n%%\n## Drawing\n```compressed-json\n{compressed}\n```\n%%\n");
        let json = extract_json(&md).unwrap();
        assert_eq!(json, JSON);
        let scene = crate::load_str(&md).unwrap();
        assert_eq!(scene.elements.len(), 1);
    }

    #[test]
    fn round_trips_with_the_rust_compressor() {
        let b64 = lz_str::compress_to_base64(JSON);
        let md = format!("```compressed-json\n{b64}\n```");
        assert_eq!(extract_json(&md).unwrap(), JSON);
    }

    #[test]
    fn missing_block_is_an_error() {
        assert!(extract_json("# nothing here").is_err());
    }
}
