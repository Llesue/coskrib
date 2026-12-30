import { lift, setBlockType, wrapIn } from "prosemirror-commands";
import { TextSelection } from "prosemirror-state";
import { schema } from "./schema.js";

export function isInBlockquote(state) {
  const { $from } = state.selection;
  for (let depth = $from.depth; depth > 0; depth -= 1) {
    if ($from.node(depth).type === schema.nodes.blockquote) return true;
  }
  return false;
}

export function toggleBlockquote(state, dispatch) {
  if (isInBlockquote(state)) return lift(state, dispatch);
  return wrapIn(schema.nodes.blockquote)(state, dispatch);
}

export function toggleCodeBlock(state, dispatch) {
  const { $from } = state.selection;
  if ($from.parent.type === schema.nodes.code_block) {
    return setBlockType(schema.nodes.paragraph)(state, dispatch);
  }
  return setBlockType(schema.nodes.code_block, { lang: "" })(state, dispatch);
}

/** Applies a heading level (1-3); clicking the active heading style returns to paragraph text. */
export function toggleHeading(level) {
  return (state, dispatch) => {
    const { $from, $to } = state.selection;
    const parent = $from.parent;
    const isSameHeading =
      $from.sameParent($to) &&
      parent.type === schema.nodes.heading &&
      Number(parent.attrs.level) === level;
    const type = isSameHeading ? schema.nodes.paragraph : schema.nodes.heading;
    const attrs = isSameHeading ? null : { level };
    return setBlockType(type, attrs)(state, dispatch);
  };
}

export function setHeading(level) {
  return setBlockType(schema.nodes.heading, { level });
}

export function setParagraph(state, dispatch) {
  return setBlockType(schema.nodes.paragraph)(state, dispatch);
}

/**
 * Typing ``` on its own last line inside a code block and pressing Enter exits
 * the block, mirroring Markdown fence habits.
 */
export function maybeExitFenceOnEnter(state, dispatch) {
  const { $from, empty } = state.selection;
  if (!empty || $from.parent.type !== schema.nodes.code_block) return false;
  const text = $from.parent.textContent;
  if ($from.parentOffset !== text.length) return false;
  const before = text.slice(0, $from.parentOffset);
  const lineStart = before.lastIndexOf("\n") + 1;
  if (before.slice(lineStart) !== "```") return false;

  if (dispatch) {
    const contentStart = $from.start();
    let deleteFrom = contentStart + lineStart;
    if (lineStart > 0 && text[lineStart - 1] === "\n") deleteFrom -= 1;
    const afterBlock = $from.after();
    const removed = $from.pos - deleteFrom;
    let tr = state.tr.delete(deleteFrom, $from.pos);
    const insertPos = afterBlock - removed;
    tr = tr.insert(insertPos, schema.nodes.paragraph.create());
    tr = tr.setSelection(TextSelection.near(tr.doc.resolve(insertPos + 1)));
    dispatch(tr.scrollIntoView());
  }
  return true;
}

/** Inserts a horizontal rule after the current top-level block and moves the cursor into a fresh paragraph below it. */
export function insertHorizontalRule(state, dispatch) {
  const { $from } = state.selection;
  if (!$from.parent.isTextblock) return false;
  let depth = $from.depth;
  while (depth > 1) depth -= 1;
  if (!$from.node(depth).type.isBlock) return false;
  const pos = $from.after(depth);
  if (dispatch) {
    const tr = state.tr.insert(pos, [
      schema.nodes.horizontal_rule.create(),
      schema.nodes.paragraph.create(),
    ]);
    tr.setSelection(TextSelection.near(tr.doc.resolve(pos + 2), 1));
    dispatch(tr.scrollIntoView());
  }
  return true;
}

export function insertHardBreak(state, dispatch) {
  const { $from } = state.selection;
  const node = schema.nodes.hard_break.create();
  if (!$from.parent.canReplaceWith($from.index(), $from.index(), node.type)) return false;
  if (dispatch) dispatch(state.tr.replaceSelectionWith(node).scrollIntoView());
  return true;
}

export function guardCommand(isAllowed, command) {
  return (state, dispatch, view) => {
    if (!isAllowed()) return false;
    return command(state, dispatch, view);
  };
}
