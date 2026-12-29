import { Plugin, PluginKey } from "prosemirror-state";
import { Decoration, DecorationSet } from "prosemirror-view";
import { schema } from "./schema.js";

export const spoilerPluginKey = new PluginKey("spoiler-reveal");

const REVEAL_CLASS = "md-spoiler-revealed";

/**
 * Finds the contiguous range of text carrying the spoiler mark around a
 * document position (within its parent textblock), if any.
 */
export function findSpoilerRangeAt(state, rawPos) {
  const doc = state.doc;
  const pos = Math.max(0, Math.min(rawPos, doc.content.size));
  const $pos = doc.resolve(pos);
  if (!$pos.parent.isTextblock) return null;
  const start = $pos.start();
  const end = $pos.end();
  const spoilerType = schema.marks.spoiler;
  let current = null;
  let found = null;
  doc.nodesBetween(start, end, (node, nodePos) => {
    if (!node.isText) return;
    const nodeFrom = nodePos;
    const nodeTo = nodePos + node.nodeSize;
    if (spoilerType.isInSet(node.marks)) {
      if (current && current.to === nodeFrom) current.to = nodeTo;
      else current = { from: nodeFrom, to: nodeTo };
      if (nodeFrom <= pos && pos <= nodeTo) found = current;
    } else {
      current = null;
    }
  });
  return found;
}

/**
 * Reveals clicked spoilers via ProseMirror inline decorations. Decorations are
 * mapped through transactions, so the revealed state survives the DOM
 * re-renders caused by the click's own selection change.
 */
export function spoilerPlugin() {
  return new Plugin({
    key: spoilerPluginKey,
    state: {
      init() {
        return DecorationSet.empty;
      },
      apply(tr, decorations) {
        const mapped = decorations.map(tr.mapping, tr.doc);
        const toggle = tr.getMeta(spoilerPluginKey)?.toggle;
        if (!toggle) return mapped;
        const existing = mapped
          .find(toggle.from, toggle.to)
          .filter((decoration) => decoration.from === toggle.from && decoration.to === toggle.to);
        if (existing.length > 0) return mapped.remove(existing);
        return mapped.add(tr.doc, [
          Decoration.inline(toggle.from, toggle.to, { class: REVEAL_CLASS }),
        ]);
      },
    },
    props: {
      decorations(state) {
        return spoilerPluginKey.getState(state);
      },
    },
  });
}

export function toggleSpoilerAt(view, pos) {
  if (!view) return false;
  const range = findSpoilerRangeAt(view.state, pos);
  if (!range) return false;
  view.dispatch(view.state.tr.setMeta(spoilerPluginKey, { toggle: range }));
  return true;
}
