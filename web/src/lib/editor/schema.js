import { Schema } from "prosemirror-model";
import { isSafeLinkUrl } from "../format.js";

const ATTACHMENT_SRC = /^\/api\/articles\/[A-Za-z0-9_-]+\/attachments\/[A-Za-z0-9_-]+$/;

export function isAttachmentSrc(src) {
  return ATTACHMENT_SRC.test(String(src ?? ""));
}

/**
 * ProseMirror schema for the shared document: paragraphs, headings (H1-H3),
 * quotes, code blocks, inline images, links and the Telegram-flavoured marks
 * below. Lists and tables do not exist here, so pasted markup using them is
 * downgraded to paragraphs by the DOMParser.
 */
export const schema = new Schema({
  nodes: {
    doc: { content: "block+" },
    paragraph: {
      content: "inline*",
      group: "block",
      parseDOM: [{ tag: "p" }, { tag: "li" }],
      toDOM() {
        return ["p", 0];
      },
    },
    heading: {
      attrs: { level: { default: 1 } },
      content: "inline*",
      group: "block",
      defining: true,
      parseDOM: [
        { tag: "h1", attrs: { level: 1 } },
        { tag: "h2", attrs: { level: 2 } },
        { tag: "h3", attrs: { level: 3 } },
        { tag: "h4", attrs: { level: 3 } },
        { tag: "h5", attrs: { level: 3 } },
        { tag: "h6", attrs: { level: 3 } },
      ],
      toDOM(node) {
        const level = Math.min(3, Math.max(1, Number(node.attrs.level) || 1));
        const tag = `h${level}`;
        return [tag, { class: `doc-heading doc-h${level}` }, 0];
      },
    },
    blockquote: {
      content: "paragraph+",
      group: "block",
      defining: true,
      parseDOM: [{ tag: "blockquote" }],
      toDOM() {
        return ["blockquote", { class: "md-quote" }, 0];
      },
    },
    code_block: {
      content: "text*",
      marks: "",
      group: "block",
      code: true,
      defining: true,
      attrs: { lang: { default: "" } },
      parseDOM: [
        {
          tag: "pre",
          preserveWhitespace: "full",
          getAttrs(dom) {
            return { lang: dom.getAttribute("data-lang") || "" };
          },
        },
      ],
      toDOM(node) {
        return [
          "pre",
          { class: "md-pre", "data-lang": node.attrs.lang || null },
          ["code", 0],
        ];
      },
    },
    horizontal_rule: {
      group: "block",
      parseDOM: [{ tag: "hr" }],
      toDOM() {
        return ["hr", { class: "md-hr" }];
      },
    },
    text: { group: "inline" },
    image: {
      inline: true,
      group: "inline",
      atom: true,
      draggable: true,
      attrs: {
        src: {},
        alt: { default: "" },
        attachmentId: { default: "" },
        width: { default: 0 },
        height: { default: 0 },
      },
      parseDOM: [
        {
          tag: "img[data-writer-image]",
          getAttrs(dom) {
            const src = dom.getAttribute("src") || "";
            if (!isAttachmentSrc(src)) return false;
            return {
              src,
              alt: dom.getAttribute("alt") || "",
              attachmentId: dom.getAttribute("data-attachment-id") || "",
              width: Number(dom.getAttribute("width")) || 0,
              height: Number(dom.getAttribute("height")) || 0,
            };
          },
        },
      ],
      toDOM(node) {
        return [
          "img",
          {
            src: node.attrs.src,
            alt: node.attrs.alt,
            "data-writer-image": "true",
            "data-attachment-id": node.attrs.attachmentId,
            width: node.attrs.width || null,
            height: node.attrs.height || null,
          },
        ];
      },
    },
    hard_break: {
      inline: true,
      group: "inline",
      selectable: false,
      parseDOM: [{ tag: "br" }],
      toDOM() {
        return ["br"];
      },
    },
  },
  marks: {
    strong: {
      parseDOM: [
        { tag: "strong" },
        { tag: "b" },
        { style: "font-weight=bold" },
        { style: "font-weight=700" },
      ],
      toDOM() {
        return ["strong", 0];
      },
    },
    em: {
      parseDOM: [{ tag: "em" }, { tag: "i" }],
      toDOM() {
        return ["em", 0];
      },
    },
    underline: {
      parseDOM: [{ tag: "u" }, { style: "text-decoration=underline" }],
      toDOM() {
        return ["u", { class: "md-underline" }, 0];
      },
    },
    strike: {
      parseDOM: [{ tag: "s" }, { tag: "strike" }, { tag: "del" }],
      toDOM() {
        return ["s", { class: "md-strike" }, 0];
      },
    },
    code: {
      excludes: "_",
      parseDOM: [{ tag: "code" }],
      toDOM() {
        return ["code", { class: "md-code-inline" }, 0];
      },
    },
    spoiler: {
      excludes: "",
      parseDOM: [{ tag: "span[data-spoiler]" }],
      toDOM() {
        return ["span", { class: "md-spoiler", "data-spoiler": "true" }, 0];
      },
    },
    link: {
      attrs: { href: {} },
      inclusive: false,
      parseDOM: [
        {
          tag: "a[href]",
          getAttrs(dom) {
            const href = dom.getAttribute("href") || "";
            return isSafeLinkUrl(href) ? { href } : false;
          },
        },
      ],
      toDOM(mark) {
        return [
          "a",
          {
            class: "md-link",
            href: mark.attrs.href,
            target: "_blank",
            rel: "nofollow ugc noopener noreferrer",
          },
          0,
        ];
      },
    },
  },
});

export function emptyDocument() {
  return schema.node("doc", null, [schema.node("paragraph")]);
}

export function isDocumentEmpty(doc) {
  return (
    doc.childCount === 1 &&
    doc.firstChild?.type === schema.nodes.paragraph &&
    doc.firstChild.content.size === 0
  );
}
