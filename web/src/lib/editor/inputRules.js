import { InputRule, inputRules, wrappingInputRule } from "prosemirror-inputrules";
import { TextSelection } from "prosemirror-state";
import { isSafeLinkUrl } from "../format.js";
import { schema } from "./schema.js";

/**
 * Markdown-style input rules for the WYSIWYG editor. Typing the closing
 * delimiter converts the enclosed text immediately, e.g. **bold**, *italic*,
 * __underline__, ~~strike~~, ||spoiler||, `code`, [label](https://…), > quote
 * and ```lang + space for a code block.
 */

function markInputRule(pattern, markType, getAttrs) {
  return new InputRule(pattern, (state, match, start, end) => {
    const content = match[1];
    if (!content) return null;
    const attrs = typeof getAttrs === "function" ? getAttrs(match) : getAttrs;
    if (attrs === false) return null;
    const textStart = start + match[0].indexOf(content);
    const textEnd = textStart + content.length;
    const tr = state.tr;
    if (textEnd < end) tr.delete(textEnd, end);
    if (textStart > start) tr.delete(start, textStart);
    const finalEnd = start + content.length;
    tr.addMark(start, finalEnd, markType.create(attrs ?? null));
    tr.removeStoredMark(markType);
    return tr;
  });
}

function codeBlockInputRule() {
  return new InputRule(/^```([A-Za-z0-9+#_.-]*)\s$/, (state, match, start) => {
    const $start = state.doc.resolve(start);
    if (!$start.parent.isTextblock || $start.parent.type === schema.nodes.code_block) {
      return null;
    }
    const lang = /^[A-Za-z0-9+#_.-]+$/.test(match[1] ?? "") ? match[1] : "";
    const node = schema.nodes.code_block.create({ lang });
    return state.tr.replaceWith($start.before(), $start.after(), node);
  });
}

/** Typing `# `, `## ` or `### ` at the start of a paragraph creates a heading. */
function headingInputRule() {
  return new InputRule(/^(#{1,3})\s$/, (state, match, start) => {
    const $start = state.doc.resolve(start);
    if ($start.parent.type !== schema.nodes.paragraph) return null;
    const level = match[1].length;
    const before = $start.before();
    const node = schema.nodes.heading.create({ level });
    const tr = state.tr.replaceWith(before, $start.after(), node);
    // Keep the caret inside the new empty heading instead of letting the
    // replacement map it to the position after the heading (next line).
    tr.setSelection(TextSelection.create(tr.doc, before + 1));
    return tr;
  });
}

/** Typing `----`, `***` or `___` on its own line inserts a horizontal rule. */
function horizontalRuleInputRule() {
  return new InputRule(/^(?:----|\*\*\*|___)$/, (state, match, start) => {
    const $start = state.doc.resolve(start);
    if ($start.parent.type !== schema.nodes.paragraph) return null;
    const before = $start.before();
    const after = $start.after();
    const tr = state.tr.replaceWith(before, after, [
      schema.nodes.horizontal_rule.create(),
      schema.nodes.paragraph.create(),
    ]);
    tr.setSelection(TextSelection.near(tr.doc.resolve(before + 2), 1));
    return tr;
  });
}

export function createInputRulesPlugin() {
  const rules = [
    markInputRule(/\*\*([^*\n]+)\*\*$/, schema.marks.strong),
    markInputRule(/__([^_\n]+)__$/, schema.marks.underline),
    markInputRule(/~~([^~\n]+)~~$/, schema.marks.strike),
    markInputRule(/\|\|([^|\n]+)\|\|$/, schema.marks.spoiler),
    markInputRule(/`([^`\n]+)`$/, schema.marks.code),
    // The negative lookbehind prevents italic from stealing the first closing
    // star while the user is still typing **bold**.
    markInputRule(/(?<!\*)\*([^*\n]+)\*$/, schema.marks.em),
    markInputRule(/\[([^\]\n]+)\]\(([^)\s]+)\)$/, schema.marks.link, (match) => {
      const href = match[2];
      return isSafeLinkUrl(href) ? { href } : false;
    }),
    wrappingInputRule(/^\s*>\s$/, schema.nodes.blockquote),
    codeBlockInputRule(),
    headingInputRule(),
    horizontalRuleInputRule(),
  ];
  return inputRules({ rules });
}
