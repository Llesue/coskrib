use std::collections::HashMap;
use std::sync::Arc;
use yrs::types::{Attrs, Delta};
use yrs::{Any, Doc, In, Text, Transact, Xml, XmlElementPrelim, XmlFragment, XmlTextPrelim};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Mark {
    Strong,
    Em,
    Underline,
    Strike,
    Spoiler,
    Code,
    Link(String),
}

#[derive(Clone, Debug)]
enum Inline {
    Text(String, Vec<Mark>),
    Image {
        src: String,
        alt: String,
        id: String,
    },
    HardBreak,
}

#[derive(Clone, Debug)]
enum Block {
    Paragraph(Vec<Inline>),
    Heading(u8, Vec<Inline>),
    Quote(Vec<Vec<Inline>>),
    Code { lang: String, text: String },
    Rule,
}

pub struct NativeDocument {
    pub state: Vec<u8>,
    pub markdown: String,
    pub text: String,
}

fn is_safe_url(url: &str) -> bool {
    let value = url.trim();
    value.starts_with("https://")
        || value.starts_with("http://")
        || (value.starts_with("mailto:") && value.len() > 7)
        || value.starts_with('/')
}

fn valid_attachment_src(src: &str, slug: &str) -> bool {
    let prefix = format!("/api/articles/{slug}/attachments/");
    let Some(id) = src.strip_prefix(&prefix) else {
        return false;
    };
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn push_text(out: &mut Vec<Inline>, text: &str, marks: &[Mark]) {
    if text.is_empty() {
        return;
    }
    if let Some(Inline::Text(last, last_marks)) = out.last_mut() {
        if *last_marks == marks {
            last.push_str(text);
            return;
        }
    }
    out.push(Inline::Text(text.to_string(), marks.to_vec()));
}

fn find_closing(s: &str, from: usize, needle: &str) -> Option<usize> {
    s[from..].find(needle).map(|idx| from + idx)
}

fn parse_inline(source: &str, slug: &str) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let bytes = source.as_bytes();
    while i < source.len() {
        let rest = &source[i..];
        if rest.starts_with('\\') && i + 1 < source.len() {
            if let Some(ch) = rest[1..].chars().next() {
                push_text(&mut out, &ch.to_string(), &[]);
                i += 1 + ch.len_utf8();
                continue;
            }
        }
        if rest.starts_with('\n') {
            out.push(Inline::HardBreak);
            i += 1;
            continue;
        }
        if rest.starts_with("![") {
            if let Some((alt, url, next)) = parse_link_like(source, i + 1) {
                if valid_attachment_src(&url, slug) {
                    out.push(Inline::Image {
                        id: url.rsplit('/').next().unwrap_or_default().to_string(),
                        src: url,
                        alt,
                    });
                } else {
                    push_text(&mut out, &format!("![{alt}]({url})"), &[]);
                }
                i = next;
                continue;
            }
        }
        if rest.starts_with('[') {
            if let Some((label, url, next)) = parse_link_like(source, i) {
                if is_safe_url(&url) {
                    push_text(&mut out, &label, &[Mark::Link(url)]);
                } else {
                    push_text(&mut out, &format!("[{label}]({url})"), &[]);
                }
                i = next;
                continue;
            }
        }
        if rest.starts_with("***") {
            if let Some(close) = find_closing(source, i + 3, "***") {
                push_text(&mut out, &source[i + 3..close], &[Mark::Strong, Mark::Em]);
                i = close + 3;
                continue;
            }
        }
        if rest.starts_with("**") {
            if let Some(close) = find_closing(source, i + 2, "**") {
                push_text(&mut out, &source[i + 2..close], &[Mark::Strong]);
                i = close + 2;
                continue;
            }
        }
        if rest.starts_with("__") {
            if let Some(close) = find_closing(source, i + 2, "__") {
                push_text(&mut out, &source[i + 2..close], &[Mark::Underline]);
                i = close + 2;
                continue;
            }
        }
        if rest.starts_with("~~") {
            if let Some(close) = find_closing(source, i + 2, "~~") {
                push_text(&mut out, &source[i + 2..close], &[Mark::Strike]);
                i = close + 2;
                continue;
            }
        }
        if rest.starts_with("||") {
            if let Some(close) = find_closing(source, i + 2, "||") {
                push_text(&mut out, &source[i + 2..close], &[Mark::Spoiler]);
                i = close + 2;
                continue;
            }
        }
        if rest.starts_with('`') {
            if let Some(close) = find_closing(source, i + 1, "`") {
                push_text(&mut out, &source[i + 1..close], &[Mark::Code]);
                i = close + 1;
                continue;
            }
        }
        if rest.starts_with('*') {
            if let Some(close) = find_closing(source, i + 1, "*") {
                if close > i + 1 {
                    push_text(&mut out, &source[i + 1..close], &[Mark::Em]);
                    i = close + 1;
                    continue;
                }
            }
        }
        let ch_len = rest.chars().next().map(char::len_utf8).unwrap_or(1);
        push_text(&mut out, &source[i..i + ch_len], &[]);
        i += ch_len;
        let _ = bytes;
    }
    out
}

fn parse_link_like(source: &str, start: usize) -> Option<(String, String, usize)> {
    let rest = source.get(start..)?;
    if !rest.starts_with('[') {
        return None;
    }
    let close_bracket = rest.find(']')?;
    let label = rest[1..close_bracket].to_string();
    let after = &rest[close_bracket + 1..];
    if !after.starts_with('(') {
        return None;
    }
    let close_paren = after.find(')')?;
    let url = after[1..close_paren].trim().to_string();
    Some((label, url, start + close_bracket + 1 + close_paren + 1))
}

fn parse_markdown(markdown: &str, slug: &str) -> Vec<Block> {
    let normalized = markdown.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("```") {
            let lang = rest.trim().to_string();
            i += 1;
            let mut code = Vec::new();
            while i < lines.len() {
                if lines[i].trim_start().starts_with("```") {
                    i += 1;
                    break;
                }
                code.push(lines[i]);
                i += 1;
            }
            blocks.push(Block::Code {
                lang,
                text: code.join("\n"),
            });
            continue;
        }
        let hashes = trimmed.chars().take_while(|ch| *ch == '#').count();
        if (1..=3).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
            let text = trimmed[hashes + 1..].trim_end();
            blocks.push(Block::Heading(hashes as u8, parse_inline(text, slug)));
            i += 1;
            continue;
        }
        if matches!(trimmed, "----" | "***" | "___") {
            blocks.push(Block::Rule);
            i += 1;
            continue;
        }
        if trimmed.starts_with('>') {
            let mut quoted = Vec::new();
            while i < lines.len() {
                let current = lines[i].trim_start();
                if !current.starts_with('>') {
                    break;
                }
                let rest = current[1..].strip_prefix(' ').unwrap_or(&current[1..]);
                quoted.push(rest.to_string());
                i += 1;
            }
            let inner = quoted
                .iter()
                .map(|line| parse_inline(line, slug))
                .collect::<Vec<_>>();
            blocks.push(Block::Quote(inner));
            continue;
        }
        let mut paragraph = Vec::new();
        while i < lines.len() {
            let current = lines[i];
            let t = current.trim_start();
            if t.is_empty()
                || t.starts_with("```")
                || t.starts_with('>')
                || matches!(t, "----" | "***" | "___")
                || {
                    let h = t.chars().take_while(|ch| *ch == '#').count();
                    (1..=3).contains(&h) && t[h..].starts_with(' ')
                }
            {
                break;
            }
            paragraph.push(current);
            i += 1;
        }
        let joined = paragraph.join("\n");
        blocks.push(Block::Paragraph(parse_inline(&joined, slug)));
    }
    if blocks.is_empty() {
        blocks.push(Block::Paragraph(Vec::new()));
    }
    blocks
}

fn attrs_for(marks: &[Mark]) -> Attrs {
    let mut attrs = Attrs::new();
    for mark in marks {
        match mark {
            Mark::Strong => {
                attrs.insert(Arc::from("strong"), Any::Map(Arc::new(HashMap::new())));
            }
            Mark::Em => {
                attrs.insert(Arc::from("em"), Any::Map(Arc::new(HashMap::new())));
            }
            Mark::Underline => {
                attrs.insert(Arc::from("underline"), Any::Map(Arc::new(HashMap::new())));
            }
            Mark::Strike => {
                attrs.insert(Arc::from("strike"), Any::Map(Arc::new(HashMap::new())));
            }
            Mark::Spoiler => {
                attrs.insert(Arc::from("spoiler"), Any::Map(Arc::new(HashMap::new())));
            }
            Mark::Code => {
                attrs.insert(Arc::from("code"), Any::Map(Arc::new(HashMap::new())));
            }
            Mark::Link(href) => {
                let mut map = HashMap::new();
                map.insert("href".to_string(), Any::String(Arc::from(href.as_str())));
                attrs.insert(Arc::from("link"), Any::Map(Arc::new(map)));
            }
        }
    }
    attrs
}

fn text_deltas(inlines: &[Inline]) -> Vec<Delta<In>> {
    let mut delta = Vec::new();
    for inline in inlines {
        if let Inline::Text(text, marks) = inline {
            let attrs = attrs_for(marks);
            if attrs.is_empty() {
                delta.push(Delta::insert(In::Any(Any::String(Arc::from(
                    text.as_str(),
                )))));
            } else {
                delta.push(Delta::insert_with(
                    In::Any(Any::String(Arc::from(text.as_str()))),
                    attrs,
                ));
            }
        }
    }
    delta
}

fn append_inline_children(
    txn: &mut yrs::TransactionMut,
    element: &yrs::XmlElementRef,
    inlines: &[Inline],
) {
    let mut pending: Vec<Inline> = Vec::new();
    let flush = |txn: &mut yrs::TransactionMut, pending: &mut Vec<Inline>| {
        if pending.is_empty() {
            return;
        }
        let delta = text_deltas(pending);
        if !delta.is_empty() {
            let text = element.push_back(txn, XmlTextPrelim::new(""));
            text.apply_delta(txn, delta);
        }
        pending.clear();
    };
    for inline in inlines {
        match inline {
            Inline::Text(_, _) => pending.push(inline.clone()),
            Inline::HardBreak => {
                flush(txn, &mut pending);
                element.push_back(txn, XmlElementPrelim::empty("hard_break"));
            }
            Inline::Image { src, alt, id } => {
                flush(txn, &mut pending);
                let img = element.push_back(txn, XmlElementPrelim::empty("image"));
                img.insert_attribute(txn, "src", src.clone());
                img.insert_attribute(txn, "alt", alt.clone());
                img.insert_attribute(txn, "attachmentId", id.clone());
                img.insert_attribute(txn, "width", 0i64);
                img.insert_attribute(txn, "height", 0i64);
            }
        }
    }
    flush(txn, &mut pending);
}

fn plain_text_inlines(inlines: &[Inline], out: &mut String) {
    for inline in inlines {
        match inline {
            Inline::Text(text, _) => out.push_str(text),
            Inline::HardBreak => out.push('\n'),
            Inline::Image { alt, .. } => {
                out.push_str("[图片：");
                out.push_str(if alt.is_empty() { "图片" } else { alt });
                out.push(']');
            }
        }
    }
}

pub fn markdown_to_doc(markdown: &str, slug: &str) -> Result<NativeDocument, String> {
    let blocks = parse_markdown(markdown, slug);
    let doc = Doc::new();
    let fragment = doc.get_or_insert_xml_fragment("prosemirror");
    let mut text_out = String::new();
    {
        let mut txn = doc.transact_mut();
        for (block_index, block) in blocks.iter().enumerate() {
            if block_index > 0 {
                text_out.push_str("\n\n");
            }
            match block {
                Block::Paragraph(inlines) => {
                    let el = fragment.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
                    append_inline_children(&mut txn, &el, inlines);
                    plain_text_inlines(inlines, &mut text_out);
                }
                Block::Heading(level, inlines) => {
                    let el = fragment.push_back(&mut txn, XmlElementPrelim::empty("heading"));
                    el.insert_attribute(&mut txn, "level", *level as i64);
                    append_inline_children(&mut txn, &el, inlines);
                    plain_text_inlines(inlines, &mut text_out);
                }
                Block::Quote(paragraphs) => {
                    let quote = fragment.push_back(&mut txn, XmlElementPrelim::empty("blockquote"));
                    for (idx, inlines) in paragraphs.iter().enumerate() {
                        if idx > 0 {
                            text_out.push('\n');
                        }
                        let p = quote.push_back(&mut txn, XmlElementPrelim::empty("paragraph"));
                        append_inline_children(&mut txn, &p, inlines);
                        plain_text_inlines(inlines, &mut text_out);
                    }
                }
                Block::Code { lang, text } => {
                    let el = fragment.push_back(&mut txn, XmlElementPrelim::empty("code_block"));
                    if !lang.is_empty() {
                        el.insert_attribute(&mut txn, "lang", lang.clone());
                    }
                    let txt = el.push_back(&mut txn, XmlTextPrelim::new(""));
                    txt.push(&mut txn, text.as_str());
                    text_out.push_str(text);
                }
                Block::Rule => {
                    fragment.push_back(&mut txn, XmlElementPrelim::empty("horizontal_rule"));
                }
            }
        }
    }
    let trimmed_md = markdown.trim_end().to_string();
    let text = text_out.trim_end().to_string();
    Ok(NativeDocument {
        state: crate::crdt::encode_state(&doc),
        markdown: if trimmed_md.is_empty() && text.is_empty() {
            String::new()
        } else {
            trimmed_md
        },
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use yrs::GetString;

    #[test]
    fn builds_prosemirror_xml_structure() {
        let md = "# Title **bold**\n\nHello ||secret||\n\n> quoted\n\n```js\nconst x = 1;\n```\n\n----\n\n![图片](/api/articles/demo/attachments/abc123)";
        let doc = markdown_to_doc(md, "demo").expect("parse");
        assert!(doc.text.contains("Title bold"));
        assert!(doc.text.contains("quoted"));
        assert!(!doc.state.is_empty());
        let restored = crate::crdt::doc_from_state(&doc.state).expect("restore");
        let frag = restored.get_or_insert_xml_fragment("prosemirror");
        let txn = restored.transact();
        let s = frag.get_string(&txn);
        assert!(s.contains("heading"));
        assert!(s.contains("<strong>bold</strong>"));
        assert!(s.contains("<spoiler"));
        assert!(s.contains("horizontal_rule"));
        assert!(s.contains("image"));
    }
}
