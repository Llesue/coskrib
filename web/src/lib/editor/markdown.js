import { isAttachmentSrc } from "./schema.js";
import { t } from "../i18n-core.js";

/**
 * Serializes a ProseMirror document into the Telegram-flavoured Markdown
 * dialect consumed by the Rust SEO renderer and the `.md` export.
 *
 * Rust-side rendering lives in src/markdown.rs; keep both in sync.
 */

const ESCAPE_CHARS = new Set(["\\", "*", "_", "~", "|", "`", "[", "]", ">", "#"]);

export function escapeMarkdownText(text) {
  let out = "";
  for (const ch of text) {
    out += ESCAPE_CHARS.has(ch) ? `\\${ch}` : ch;
  }
  return out;
}

function escapeCode(text) {
  return text.replace(/\\/g, "\\\\").replace(/`/g, "\\`");
}

function escapeAlt(text) {
  return String(text ?? "")
    .replace(/\\/g, "\\\\")
    .replace(/\[/g, "\\[")
    .replace(/\]/g, "\\]");
}

function encodeLinkUrl(href) {
  return String(href)
    .trim()
    .replace(/\(/g, "%28")
    .replace(/\)/g, "%29")
    .replace(/\s/g, "%20");
}

function wrapCore(core, marks) {
  const names = new Set(marks.map((mark) => mark.type.name));
  if (names.has("code")) return `\`${escapeCode(core)}\``;

  let out = escapeMarkdownText(core);
  const strong = names.has("strong");
  const em = names.has("em");
  if (strong && em) out = `***${out}***`;
  else if (strong) out = `**${out}**`;
  else if (em) out = `*${out}*`;
  if (names.has("underline")) out = `__${out}__`;
  if (names.has("strike")) out = `~~${out}~~`;
  if (names.has("spoiler")) out = `||${out}||`;
  return out;
}

function renderRun(text, marks) {
  // Keep leading/trailing whitespace outside delimiters so Markdown parsers
  // with flanking rules still recognize marks next to spaces.
  const leadMatch = text.match(/^\s+/);
  const trailMatch = text.match(/\s+$/);
  const lead = leadMatch ? leadMatch[0] : "";
  const trail = trailMatch ? trailMatch[0] : "";
  const allWhitespace = /^\s+$/.test(text);

  if (allWhitespace) return escapeMarkdownText(text);

  const core = text.slice(lead.length, text.length - trail.length);
  const linkMark = marks.find((mark) => mark.type.name === "link");
  const formatMarks = marks.filter((mark) => mark.type.name !== "link");

  let middle = wrapCore(core, formatMarks);
  if (linkMark) {
    middle = `[${middle}](${encodeLinkUrl(linkMark.attrs.href)})`;
  }
  return `${escapeMarkdownText(lead)}${middle}${escapeMarkdownText(trail)}`;
}

function inlineToMarkdown(content) {
  const runs = [];
  content.forEach((node) => {
    if (node.isText) {
      const key = node.marks
        .map((mark) => (mark.type.name === "link" ? `link:${mark.attrs.href}` : mark.type.name))
        .sort()
        .join("|");
      const last = runs[runs.length - 1];
      if (last && last.type === "text" && last.key === key) {
        last.text += node.text;
      } else {
        runs.push({ type: "text", text: node.text ?? "", marks: node.marks, key });
      }
    } else if (node.type.name === "hard_break") {
      runs.push({ type: "break" });
    } else if (node.type.name === "image") {
      runs.push({ type: "image", attrs: node.attrs });
    }
  });

  let out = "";
  for (const run of runs) {
    if (run.type === "break") {
      out += "\n";
    } else if (run.type === "image") {
      if (isAttachmentSrc(run.attrs.src)) {
        out += `![${escapeAlt(run.attrs.alt || t("图片"))}](${run.attrs.src})`;
      }
    } else {
      out += renderRun(run.text, run.marks);
    }
  }
  return out;
}

function longestBacktickRun(text) {
  let max = 0;
  for (const match of text.matchAll(/`+/g)) {
    max = Math.max(max, match[0].length);
  }
  return max;
}

function blockquoteToMarkdown(node) {
  const quotes = [];
  node.forEach((child) => {
    const text = inlineToMarkdown(child.content);
    const lines = text.split("\n").map((line) => (line.length > 0 ? `> ${line}` : ">"));
    quotes.push(lines.join("\n"));
  });
  return quotes.join("\n\n");
}

function blockToMarkdown(node) {
  switch (node.type.name) {
    case "paragraph":
      return inlineToMarkdown(node.content);
    case "heading": {
      const level = Math.min(3, Math.max(1, Number(node.attrs.level) || 1));
      return `${"#".repeat(level)} ${inlineToMarkdown(node.content)}`;
    }
    case "blockquote":
      return blockquoteToMarkdown(node);
    case "horizontal_rule":
      return "----";
    case "code_block": {
      const code = node.textContent;
      const fence = "`".repeat(Math.max(3, longestBacktickRun(code) + 1));
      const lang = /^[A-Za-z0-9+#_.-]*$/.test(node.attrs.lang || "") ? node.attrs.lang || "" : "";
      return `${fence}${lang}\n${code}\n${fence}`;
    }
    default:
      return "";
  }
}

export function serializeMarkdown(doc) {
  const blocks = [];
  doc.forEach((node) => blocks.push(blockToMarkdown(node)));
  return blocks
    .join("\n\n")
    .replace(/^\n+/, "")
    .replace(/\n+$/, "");
}

export function serializeText(doc) {
  return doc
    .textBetween(0, doc.content.size, "\n\n", (leaf) => {
      if (leaf.type.name === "hard_break") return "\n";
      if (leaf.type.name === "image") return t("[图片：{alt}]", { alt: leaf.attrs.alt || t("图片") });
      return "";
    })
    .replace(/\n+$/, "");
}
