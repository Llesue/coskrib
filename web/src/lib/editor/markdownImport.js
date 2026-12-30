import { schema } from "./schema.js";
import { isAttachmentSrc } from "./schema.js";
import { isSafeLinkUrl } from "../format.js";
import { t } from "../i18n-core.js";

/** Detects text that looks like Markdown worth importing rather than plain text. */
export function looksLikeMarkdown(text) {
  const value = String(text || "");
  return (
    /(^|\n)\s{0,3}(#{1,6}\s|>\s|```|----|\*\*\*|___)/.test(value) ||
    /\*\*[^*\n]+\*\*|__[^_\n]+__|~~[^~\n]+~~|\|\|[^|\n]+\|\||`[^`\n]+`|\[[^\]\n]+\]\([^)]+\)/.test(value)
  );
}

function parseInline(text) {
  const nodes = [];
  const pattern = /(\*\*\*([^*\n]+)\*\*\*|\*\*([^*\n]+)\*\*|__([^_\n]+)__|~~([^~\n]+)~~|\|\|([^|\n]+)\|\||`([^`\n]+)`|\[([^\]\n]+)\]\(([^)\s]+)\)|!\[([^\]\n]*)\]\(([^)\s]+)\)|\*([^*\n]+)\*)/g;
  let last = 0;
  let match;
  while ((match = pattern.exec(text)) !== null) {
    if (match.index > last) nodes.push(schema.text(text.slice(last, match.index)));
    if (match[2] !== undefined) {
      nodes.push(schema.text(match[2], [schema.marks.strong.create(), schema.marks.em.create()]));
    } else if (match[3] !== undefined) {
      nodes.push(schema.text(match[3], [schema.marks.strong.create()]));
    } else if (match[4] !== undefined) {
      nodes.push(schema.text(match[4], [schema.marks.underline.create()]));
    } else if (match[5] !== undefined) {
      nodes.push(schema.text(match[5], [schema.marks.strike.create()]));
    } else if (match[6] !== undefined) {
      nodes.push(schema.text(match[6], [schema.marks.spoiler.create()]));
    } else if (match[7] !== undefined) {
      nodes.push(schema.text(match[7], [schema.marks.code.create()]));
    } else if (match[8] !== undefined && match[9] !== undefined) {
      if (isSafeLinkUrl(match[9])) {
        nodes.push(schema.text(match[8], [schema.marks.link.create({ href: match[9] })]));
      } else {
        nodes.push(schema.text(`[${match[8]}](${match[9]})`));
      }
    } else if (match[10] !== undefined && match[11] !== undefined) {
      if (isAttachmentSrc(match[11])) {
        nodes.push(
          schema.nodes.image.create({
            src: match[11],
            alt: match[10] || t("图片"),
            attachmentId: match[11].split("/").pop() || "",
          }),
        );
      } else {
        nodes.push(schema.text(match[0]));
      }
    } else if (match[12] !== undefined) {
      nodes.push(schema.text(match[12], [schema.marks.em.create()]));
    }
    last = pattern.lastIndex;
  }
  if (last < text.length) nodes.push(schema.text(text.slice(last)));
  return nodes;
}

/** Parses a useful subset of the Coskrib Markdown dialect into ProseMirror blocks. */
export function parseMarkdown(source) {
  const lines = String(source || "").replace(/\r\n?/g, "\n").split("\n");
  const blocks = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trimStart();
    if (trimmed === "") {
      i += 1;
      continue;
    }
    const fence = trimmed.match(/^(`{3,})([A-Za-z0-9+#_.-]*)\s*$/);
    if (fence) {
      const ticks = fence[1].length;
      const lang = fence[2] || "";
      i += 1;
      const code = [];
      while (i < lines.length) {
        const close = lines[i].trimStart().match(/^(`{3,})\s*$/);
        if (close && close[1].length >= ticks) {
          i += 1;
          break;
        }
        code.push(lines[i]);
        i += 1;
      }
      blocks.push(
        schema.nodes.code_block.create(
          { lang },
          code.length ? schema.text(code.join("\n")) : null,
        ),
      );
      continue;
    }
    const heading = trimmed.match(/^(#{1,3})\s+(.*)$/);
    if (heading) {
      blocks.push(
        schema.nodes.heading.create({ level: heading[1].length }, parseInline(heading[2])),
      );
      i += 1;
      continue;
    }
    if (trimmed === "----" || trimmed === "***" || trimmed === "___") {
      blocks.push(schema.nodes.horizontal_rule.create());
      i += 1;
      continue;
    }
    if (trimmed.startsWith(">")) {
      const quoted = [];
      while (i < lines.length) {
        const current = lines[i].trimStart();
        if (!current.startsWith(">")) break;
        quoted.push(current.replace(/^>\s?/, ""));
        i += 1;
      }
      const inner = quoted
        .join("\n")
        .split("\n")
        .map((part) => schema.nodes.paragraph.create(null, parseInline(part)));
      blocks.push(schema.nodes.blockquote.create(null, inner));
      continue;
    }
    const paragraphLines = [];
    while (i < lines.length) {
      const current = lines[i].trimStart();
      if (
        current === "" ||
        /^(`{3,})/.test(current) ||
        /^#{1,3}\s+/.test(current) ||
        current.startsWith(">") ||
        current === "----" ||
        current === "***" ||
        current === "___"
      ) {
        break;
      }
      paragraphLines.push(lines[i]);
      i += 1;
    }
    const children = [];
    paragraphLines.forEach((part, index) => {
      if (index > 0) children.push(schema.nodes.hard_break.create());
      children.push(...parseInline(part));
    });
    blocks.push(schema.nodes.paragraph.create(null, children));
  }
  if (blocks.length === 0) blocks.push(schema.nodes.paragraph.create());
  return schema.nodes.doc.create(null, blocks);
}
