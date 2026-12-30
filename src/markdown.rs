//! Server-side renderer for the Markdown snapshot produced by the WYSIWYG
//! editor. It produces sanitized HTML for the SEO shell and must stay in sync
//! with the frontend serializer.
//!
//! Supported blocks: paragraphs, `#`/`##`/`###` headings (rendered as semantic
//! `h2`-`h4` below the page title), `>` quotes and backtick fenced code blocks.
//! Supported inline marks: `***strong em***`, `**strong**`, `*em*`,
//! `__underline__`, `~~strike~~`, `||spoiler||`, `` `code` ``, links and
//! inline images pointing at article attachments.
//!
//! Everything else (raw HTML, tables, lists) is treated as plain text and
//! HTML-escaped.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Delim {
    StrongEm,
    Strong,
    Emphasis,
    Underline,
    Strike,
    Spoiler,
}

impl Delim {
    fn marker(self) -> &'static str {
        match self {
            Delim::StrongEm => "***",
            Delim::Strong => "**",
            Delim::Emphasis => "*",
            Delim::Underline => "__",
            Delim::Strike => "~~",
            Delim::Spoiler => "||",
        }
    }

    fn open_tag(self) -> &'static str {
        match self {
            Delim::StrongEm => "<strong><em>",
            Delim::Strong => "<strong>",
            Delim::Emphasis => "<em>",
            Delim::Underline => "<u class=\"md-underline\">",
            Delim::Strike => "<s class=\"md-strike\">",
            Delim::Spoiler => "<span class=\"md-spoiler\" data-spoiler=\"true\">",
        }
    }

    fn close_tag(self) -> &'static str {
        match self {
            Delim::StrongEm => "</em></strong>",
            Delim::Strong => "</strong>",
            Delim::Emphasis => "</em>",
            Delim::Underline => "</u>",
            Delim::Strike => "</s>",
            Delim::Spoiler => "</span>",
        }
    }
}

fn escape_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn is_safe_link(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let safe_scheme = lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:");
    safe_scheme && !url.chars().any(|ch| ch.is_control() || ch.is_whitespace())
}

fn valid_attachment_url(url: &str, slug: &str) -> bool {
    let prefix = format!("/api/articles/{slug}/attachments/");
    let Some(id) = url.strip_prefix(&prefix) else {
        return false;
    };
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

pub struct RenderedDocument {
    pub html: String,
    pub first_image: Option<String>,
}

struct Work {
    used: usize,
    limit: usize,
}

impl Work {
    fn new(input_chars: usize) -> Self {
        Self {
            used: 0,
            limit: input_chars.saturating_mul(16).saturating_add(4096),
        }
    }

    fn tick(&mut self) -> bool {
        if self.used >= self.limit {
            return false;
        }
        self.used += 1;
        true
    }
}

const MAX_INLINE_DEPTH: usize = 32;

struct Renderer<'a> {
    slug: &'a str,
    first_image: Option<String>,
    heading_ids: std::collections::HashMap<String, usize>,
}

impl<'a> Renderer<'a> {
    fn new(slug: &'a str) -> Self {
        Self {
            slug,
            first_image: None,
            heading_ids: std::collections::HashMap::new(),
        }
    }

    fn next_heading_id(&mut self, text: &str) -> String {
        let base = slugify_heading(text);
        let count = self.heading_ids.entry(base.clone()).or_insert(0);
        *count += 1;
        if *count == 1 {
            base
        } else {
            format!("{base}-{}", *count)
        }
    }

    fn render_inline(
        &mut self,
        chars: &[char],
        allow_images: bool,
        depth: usize,
        work: &mut Work,
    ) -> String {
        if depth > MAX_INLINE_DEPTH {
            return escape_html(&chars.iter().collect::<String>());
        }
        let mut out = String::new();
        let mut i = 0;

        while i < chars.len() {
            if !work.tick() {
                out.push_str(&escape_html(&chars[i..].iter().collect::<String>()));
                break;
            }
            let ch = chars[i];

            if ch == '\\' && i + 1 < chars.len() {
                out.push_str(&escape_html(&chars[i + 1].to_string()));
                i += 2;
                continue;
            }
            if ch == '\n' {
                out.push_str("<br>");
                i += 1;
                continue;
            }
            if ch == '`' {
                if let Some((content, next)) = parse_code_span(chars, i, work) {
                    out.push_str("<code class=\"md-code-inline\">");
                    out.push_str(&escape_html(&content));
                    out.push_str("</code>");
                    i = next;
                    continue;
                }
                out.push('`');
                i += 1;
                continue;
            }
            if ch == '!' && allow_images && chars.get(i + 1) == Some(&'[') {
                if let Some((alt, url, next)) = parse_image(chars, i, work) {
                    if valid_attachment_url(&url, self.slug) {
                        if self.first_image.is_none() {
                            self.first_image = Some(url.clone());
                        }
                        out.push_str(&format!(
                            "<img class=\"md-img\" src=\"{}?variant=thumb\" data-preview=\"{}?variant=preview\" alt=\"{}\" loading=\"lazy\" decoding=\"async\">",
                            escape_html(&url),
                            escape_html(&url),
                            escape_html(&alt)
                        ));
                    } else {
                        out.push_str("[图片：");
                        out.push_str(&escape_html(&alt));
                        out.push(']');
                    }
                    i = next;
                    continue;
                }
            }
            if ch == '[' {
                if let Some((label, url, next)) = parse_link(chars, i, work) {
                    let label_html = self.render_inline(&label, false, depth + 1, work);
                    if is_safe_link(&url) {
                        out.push_str(&format!(
                            "<a class=\"md-link\" href=\"{}\" target=\"_blank\" rel=\"nofollow ugc noopener noreferrer\">{}</a>",
                            escape_html(&url),
                            label_html
                        ));
                    } else {
                        out.push_str(&label_html);
                        out.push_str(" <span class=\"md-link-literal\">(");
                        out.push_str(&escape_html(&url));
                        out.push_str(")</span>");
                    }
                    i = next;
                    continue;
                }
            }

            if let Some((delim, len)) = match_delim(chars, i) {
                let next = chars.get(i + len).copied();
                let opening_ok = next.map(|ch| !ch.is_whitespace()).unwrap_or(false);
                if opening_ok {
                    if let Some(close) = find_closing(chars, i, delim, len, work) {
                        let inner: String = chars[i + len..close].iter().collect();
                        let inner_chars: Vec<char> = inner.chars().collect();
                        let inner_html =
                            self.render_inline(&inner_chars, allow_images, depth + 1, work);
                        out.push_str(delim.open_tag());
                        out.push_str(&inner_html);
                        out.push_str(delim.close_tag());
                        i = close + len;
                        continue;
                    }
                }
                out.push_str(&escape_html(delim.marker()));
                i += len;
                continue;
            }

            out.push_str(&escape_html(&ch.to_string()));
            i += 1;
        }
        out
    }
}

fn match_delim(chars: &[char], i: usize) -> Option<(Delim, usize)> {
    let rest = &chars[i..];
    if rest.starts_with(&['*', '*', '*']) {
        return Some((Delim::StrongEm, 3));
    }
    if rest.starts_with(&['*', '*']) {
        return Some((Delim::Strong, 2));
    }
    if rest.starts_with(&['*']) {
        return Some((Delim::Emphasis, 1));
    }
    if rest.starts_with(&['_', '_']) {
        return Some((Delim::Underline, 2));
    }
    if rest.starts_with(&['~', '~']) {
        return Some((Delim::Strike, 2));
    }
    if rest.starts_with(&['|', '|']) {
        return Some((Delim::Spoiler, 2));
    }
    None
}

fn find_closing(
    chars: &[char],
    opening: usize,
    delim: Delim,
    len: usize,
    work: &mut Work,
) -> Option<usize> {
    let marker: Vec<char> = delim.marker().chars().collect();
    let start = opening + len;
    let mut j = start;
    while j + len <= chars.len() {
        if !work.tick() {
            return None;
        }
        let ch = chars[j];
        if ch == '\\' && j + 1 < chars.len() {
            j += 2;
            continue;
        }
        if ch == '`' {
            if let Some((_, next)) = parse_code_span(chars, j, work) {
                j = next;
                continue;
            }
        }
        if chars[j..].starts_with(&marker) {
            let before = chars[j - 1];
            if j > start && !before.is_whitespace() {
                return Some(j);
            }
        }
        j += 1;
    }
    None
}

fn parse_code_span(chars: &[char], start: usize, work: &mut Work) -> Option<(String, usize)> {
    // start points at an opening backtick. Serializer escapes inner backslashes
    // and backticks with a backslash, so the span ends at the next unescaped
    // backtick.
    let mut content = String::new();
    let mut j = start + 1;
    while j < chars.len() {
        if !work.tick() {
            return None;
        }
        let ch = chars[j];
        if ch == '\\' && j + 1 < chars.len() {
            content.push(chars[j + 1]);
            j += 2;
            continue;
        }
        if ch == '`' {
            return Some((content, j + 1));
        }
        content.push(ch);
        j += 1;
    }
    None
}

fn find_closing_bracket(chars: &[char], open: usize, work: &mut Work) -> Option<usize> {
    let mut depth = 1usize;
    let mut j = open + 1;
    while j < chars.len() {
        if !work.tick() {
            return None;
        }
        let ch = chars[j];
        if ch == '\\' && j + 1 < chars.len() {
            j += 2;
            continue;
        }
        if ch == '[' {
            depth += 1;
        } else if ch == ']' {
            depth -= 1;
            if depth == 0 {
                return Some(j);
            }
        } else if ch == '\n' {
            return None;
        }
        j += 1;
    }
    None
}

/// Parses `(url)` starting at `paren` and returns the URL and the index after
/// the closing parenthesis.
fn parse_paren_url(chars: &[char], paren: usize, work: &mut Work) -> Option<(String, usize)> {
    if chars.get(paren) != Some(&'(') {
        return None;
    }
    let mut j = paren + 1;
    let mut depth = 1usize;
    let mut url = String::new();
    while j < chars.len() {
        if !work.tick() {
            return None;
        }
        let ch = chars[j];
        if ch == '\\' && j + 1 < chars.len() {
            url.push(chars[j + 1]);
            j += 2;
            continue;
        }
        match ch {
            '(' => {
                depth += 1;
                url.push(ch);
            }
            ')' => {
                depth -= 1;
                if depth == 0 {
                    let trimmed = url.trim().to_string();
                    if trimmed.is_empty() {
                        return None;
                    }
                    return Some((trimmed, j + 1));
                }
                url.push(ch);
            }
            '\n' => return None,
            _ => url.push(ch),
        }
        j += 1;
    }
    None
}

fn unescape_plain(chars: &[char], work: &mut Work) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if !work.tick() {
            break;
        }
        if chars[i] == '\\' && i + 1 < chars.len() {
            out.push(chars[i + 1]);
            i += 2;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn parse_link(chars: &[char], start: usize, work: &mut Work) -> Option<(Vec<char>, String, usize)> {
    let close = find_closing_bracket(chars, start, work)?;
    let (url, next) = parse_paren_url(chars, close + 1, work)?;
    let label: Vec<char> = chars[start + 1..close].to_vec();
    if label.is_empty() {
        return None;
    }
    Some((label, url, next))
}

/// Parses `![alt](url)` at index `start` (the `!`).
fn parse_image(chars: &[char], start: usize, work: &mut Work) -> Option<(String, String, usize)> {
    if chars.get(start + 1) != Some(&'[') {
        return None;
    }
    let close = find_closing_bracket(chars, start + 1, work)?;
    let (url, next) = parse_paren_url(chars, close + 1, work)?;
    let alt = unescape_plain(&chars[start + 2..close], work);
    Some((alt, url, next))
}

fn opening_fence(trimmed: &str) -> Option<(usize, &str)> {
    let ticks = trimmed.chars().take_while(|ch| *ch == '`').count();
    if ticks < 3 {
        return None;
    }
    let rest = trimmed[ticks..].trim();
    let valid_lang = rest.is_empty()
        || rest
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "+#_.-".contains(ch));
    if valid_lang {
        Some((ticks, rest))
    } else {
        None
    }
}

fn closing_fence(trimmed: &str, open_ticks: usize) -> bool {
    let ticks = trimmed.chars().take_while(|ch| *ch == '`').count();
    ticks >= open_ticks && trimmed[ticks..].trim().is_empty()
}

/// Stable GitHub-style anchor id derived from heading text. Inline markdown
/// punctuation is ignored; duplicate headings receive `-2`, `-3`, ... suffixes.
pub fn slugify_heading(text: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in text.chars().flat_map(|ch| ch.to_lowercase()) {
        if ch.is_alphanumeric() {
            out.push(ch);
            last_dash = false;
        } else if (ch.is_whitespace() || ch == '-') && !out.is_empty() && !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "section".to_string()
    } else {
        trimmed
    }
}

/// ATX heading: 1-3 leading `#` followed by a space. Four or more `#` are not
/// headings in this dialect (matching the editor schema).
fn parse_heading(trimmed: &str) -> Option<(usize, &str)> {
    let hashes = trimmed.chars().take_while(|ch| *ch == '#').count();
    if !(1..=3).contains(&hashes) {
        return None;
    }
    let rest = trimmed[hashes..].strip_prefix(' ')?;
    Some((hashes, rest))
}

/// Horizontal rule: `----` (canonical exported form) or `***` / `___`.
fn parse_horizontal_rule(trimmed: &str) -> bool {
    matches!(trimmed, "----" | "***" | "___")
}

/// Renders a Markdown snapshot into sanitized HTML for public SEO pages.
pub fn render_document_html(markdown: &str, slug: &str) -> RenderedDocument {
    let normalized = markdown.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut renderer = Renderer::new(slug);
    let mut work = Work::new(normalized.chars().count());
    let mut out = String::new();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();

        if let Some((open_ticks, lang)) = opening_fence(trimmed) {
            i += 1;
            let mut code: Vec<&str> = Vec::new();
            while i < lines.len() {
                if closing_fence(lines[i].trim_start(), open_ticks) {
                    i += 1;
                    break;
                }
                code.push(lines[i]);
                i += 1;
            }
            let lang_attr = if lang.is_empty() {
                String::new()
            } else {
                format!(" data-lang=\"{}\"", escape_html(lang))
            };
            let lang_class = if lang.is_empty() {
                String::new()
            } else {
                format!(
                    " class=\"language-{}\"",
                    escape_html(&lang.to_ascii_lowercase())
                )
            };
            out.push_str(&format!(
                "<pre class=\"md-pre\"{lang_attr}><code{lang_class}>{}</code></pre>",
                escape_html(&code.join("\n"))
            ));
            continue;
        }

        if let Some((level, text)) = parse_heading(trimmed) {
            let chars: Vec<char> = text.chars().collect();
            let html = renderer.render_inline(&chars, true, 0, &mut work);
            let tag = format!("h{}", level + 1);
            let id = renderer.next_heading_id(text);
            out.push_str(&format!(
                "<{tag} id=\"{}\" class=\"md-h md-h{level}\"><a class=\"md-anchor\" href=\"#{}\" aria-label=\"链接到本节\">#</a>{html}</{tag}>",
                escape_html(&id),
                escape_html(&id)
            ));
            i += 1;
            continue;
        }

        if parse_horizontal_rule(trimmed) {
            out.push_str("<hr class=\"md-hr\" />");
            i += 1;
            continue;
        }

        if trimmed.starts_with('>') {
            let mut quoted: Vec<String> = Vec::new();
            while i < lines.len() {
                let current = lines[i].trim_start();
                let Some(rest) = current.strip_prefix('>') else {
                    break;
                };
                let rest = rest.strip_prefix(' ').unwrap_or(rest);
                quoted.push(rest.to_string());
                i += 1;
            }
            let joined = quoted.join("\n");
            let chars: Vec<char> = joined.chars().collect();
            let html = renderer.render_inline(&chars, true, 0, &mut work);
            out.push_str("<blockquote class=\"md-quote\">");
            out.push_str(&html);
            out.push_str("</blockquote>");
            continue;
        }

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        let mut paragraph: Vec<&str> = Vec::new();
        while i < lines.len() {
            let current = lines[i];
            let current_trim = current.trim_start();
            if current_trim.is_empty()
                || current_trim.starts_with('>')
                || opening_fence(current_trim).is_some()
                || parse_heading(current_trim).is_some()
                || parse_horizontal_rule(current_trim)
            {
                break;
            }
            paragraph.push(current);
            i += 1;
        }
        let joined = paragraph.join("\n");
        let chars: Vec<char> = joined.chars().collect();
        let html = renderer.render_inline(&chars, true, 0, &mut work);
        out.push_str("<p class=\"md-p\">");
        out.push_str(&html);
        out.push_str("</p>");
    }

    RenderedDocument {
        html: out,
        first_image: renderer.first_image,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html(md: &str) -> String {
        render_document_html(md, "demo").html
    }

    #[test]
    fn horizontal_rules_render_as_hr() {
        assert_eq!(
            html("before\n\n----\n\nafter\n***\n___"),
            "<p class=\"md-p\">before</p><hr class=\"md-hr\" /><p class=\"md-p\">after</p><hr class=\"md-hr\" /><hr class=\"md-hr\" />"
        );
    }

    #[test]
    fn renders_telegram_style_inline_marks() {
        assert_eq!(
            html("**bold** *italic* __under__ ~~strike~~ ||secret|| `code`"),
            "<p class=\"md-p\"><strong>bold</strong> <em>italic</em> <u class=\"md-underline\">under</u> <s class=\"md-strike\">strike</s> <span class=\"md-spoiler\" data-spoiler=\"true\">secret</span> <code class=\"md-code-inline\">code</code></p>"
        );
        assert_eq!(
            html("***both*** and **bold** with __under__ and *nested*"),
            "<p class=\"md-p\"><strong><em>both</em></strong> and <strong>bold</strong> with <u class=\"md-underline\">under</u> and <em>nested</em></p>"
        );
    }

    #[test]
    fn escaped_literals_and_unsupported_syntax_stay_text() {
        assert_eq!(
            html("\\*\\*not bold\\*\\* \\|\\|x\\|\\| \\# heading"),
            "<p class=\"md-p\">**not bold** ||x|| # heading</p>"
        );
        assert_eq!(
            html("| a | b |\n| - | - |\n\n- list item"),
            "<p class=\"md-p\">| a | b |<br>| - | - |</p><p class=\"md-p\">- list item</p>"
        );
    }

    #[test]
    fn headings_render_with_semantic_levels_and_inline_marks() {
        assert_eq!(
            html("# 一级 **标题**\n\n## 二级\n\n### 三级\n\n#### 四级"),
            "<h2 id=\"一级-标题\" class=\"md-h md-h1\"><a class=\"md-anchor\" href=\"#一级-标题\" aria-label=\"链接到本节\">#</a>一级 <strong>标题</strong></h2><h3 id=\"二级\" class=\"md-h md-h2\"><a class=\"md-anchor\" href=\"#二级\" aria-label=\"链接到本节\">#</a>二级</h3><h4 id=\"三级\" class=\"md-h md-h3\"><a class=\"md-anchor\" href=\"#三级\" aria-label=\"链接到本节\">#</a>三级</h4><p class=\"md-p\">#### 四级</p>"
        );
        assert_eq!(
            html("# "),
            "<h2 id=\"section\" class=\"md-h md-h1\"><a class=\"md-anchor\" href=\"#section\" aria-label=\"链接到本节\">#</a></h2>"
        );
        assert!(html("# Same\n\n# Same").contains("id=\"same-2\""));
    }

    #[test]
    fn escapes_html_and_blocks_unsafe_links() {
        assert_eq!(
            html("<script>alert(1)</script> & \"quoted\""),
            "<p class=\"md-p\">&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;quoted&quot;</p>"
        );
        let rendered = html("[good](https://example.com/a?x=1&y=2) [bad](javascript:alert(1))");
        assert!(rendered.contains("<a class=\"md-link\" href=\"https://example.com/a?x=1&amp;y=2\" target=\"_blank\" rel=\"nofollow ugc noopener noreferrer\">good</a>"));
        assert!(!rendered.contains("href=\"javascript"));
        assert!(
            rendered.contains("bad <span class=\"md-link-literal\">(javascript:alert(1))</span>")
        );
    }

    #[test]
    fn code_spans_and_fences_are_escaped() {
        assert_eq!(
            html("use `a \\` b \\\\ c` and `<b>`"),
            "<p class=\"md-p\">use <code class=\"md-code-inline\">a ` b \\ c</code> and <code class=\"md-code-inline\">&lt;b&gt;</code></p>"
        );
        assert_eq!(
            html("```rust\nlet x = **1**; // <tag>\n```"),
            "<pre class=\"md-pre\" data-lang=\"rust\"><code class=\"language-rust\">let x = **1**; // &lt;tag&gt;</code></pre>"
        );
        assert_eq!(
            html("````\n```\ninner\n```\n````"),
            "<pre class=\"md-pre\"><code>```\ninner\n```</code></pre>"
        );
    }

    #[test]
    fn blockquotes_and_hard_breaks() {
        assert_eq!(
            html("> quoted **text**\n> second line\n\nafter\nbreak"),
            "<blockquote class=\"md-quote\">quoted <strong>text</strong><br>second line</blockquote><p class=\"md-p\">after<br>break</p>"
        );
    }

    #[test]
    fn images_only_allow_article_attachments() {
        let rendered = render_document_html(
            "Hello ![cat](/api/articles/demo/attachments/abc123def4567890)",
            "demo",
        );
        assert_eq!(
            rendered.html,
            "<p class=\"md-p\">Hello <img class=\"md-img\" src=\"/api/articles/demo/attachments/abc123def4567890?variant=thumb\" data-preview=\"/api/articles/demo/attachments/abc123def4567890?variant=preview\" alt=\"cat\" loading=\"lazy\" decoding=\"async\"></p>"
        );
        assert_eq!(
            rendered.first_image.as_deref(),
            Some("/api/articles/demo/attachments/abc123def4567890")
        );

        let external =
            html("![x](https://evil.example/track.png) ![y](/api/articles/other/attachments/abc)");
        assert!(!external.contains("<img"));
        assert!(external.contains("[图片：x]"));
        assert!(external.contains("[图片：y]"));
    }

    #[test]
    fn literal_escaped_delimiters_inside_code_do_not_break() {
        assert_eq!(
            html("`**x**` and **a `b` c**"),
            "<p class=\"md-p\"><code class=\"md-code-inline\">**x**</code> and <strong>a <code class=\"md-code-inline\">b</code> c</strong></p>"
        );
    }
    #[test]
    fn deeply_nested_markdown_and_brackets_are_bounded() {
        let mut nested = String::from("a");
        for _ in 0..20_000 {
            let mut next = String::with_capacity(nested.len() + 5);
            next.push('[');
            next.push_str(&nested);
            next.push_str("](x)");
            nested = next;
        }
        let rendered = render_document_html(&nested, "test");
        assert!(!rendered.html.is_empty());
        assert!(rendered.html.len() < 2_000_000);

        let brackets = "[".repeat(50_000);
        let rendered = render_document_html(&brackets, "test");
        assert!(rendered.html.len() >= 50_000);
    }
}
