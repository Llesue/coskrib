import { Plugin, PluginKey } from "prosemirror-state";
import { Decoration, DecorationSet } from "prosemirror-view";
import { schema } from "./schema.js";

export const spoilerPluginKey = new PluginKey("spoiler-reveal");

const REVEAL_CLASS = "md-spoiler-revealed";
const REVEAL_ATTR = "data-spoiler-reveal";

let nextRevealId = 1;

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
 * re-renders caused by the click's own selection change. Each reveal gets an
 * id so a mouse-leave timer can cover exactly that spoiler again later.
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
        const meta = tr.getMeta(spoilerPluginKey);
        if (meta?.reveal) {
          const { from, to, id } = meta.reveal;
          return mapped.add(tr.doc, [
            Decoration.inline(from, to, { class: REVEAL_CLASS, [REVEAL_ATTR]: id }),
          ]);
        }
        if (meta?.hide) {
          const existing = mapped
            .find()
            .filter((decoration) => decoration.type.attrs?.[REVEAL_ATTR] === meta.hide);
          if (existing.length > 0) return mapped.remove(existing);
        }
        return mapped;
      },
    },
    props: {
      decorations(state) {
        return spoilerPluginKey.getState(state);
      },
    },
  });
}

export function revealSpoilerAt(view, pos) {
  if (!view) return null;
  const range = findSpoilerRangeAt(view.state, pos);
  if (!range) return null;
  const id = `r${nextRevealId++}`;
  view.dispatch(view.state.tr.setMeta(spoilerPluginKey, { reveal: { ...range, id } }));
  return id;
}

export function hideSpoilerReveal(view, id) {
  if (!view || !id) return false;
  const state = view.state;
  const pluginState = spoilerPluginKey.getState(state);
  const exists = pluginState
    ?.find()
    .some((decoration) => decoration.type.attrs?.[REVEAL_ATTR] === id);
  if (!exists) return false;
  view.dispatch(state.tr.setMeta(spoilerPluginKey, { hide: id }));
  return true;
}

export function spoilerRevealIdInDom(target) {
  if (!(target instanceof Element)) return null;
  const own = target.closest(`[${REVEAL_ATTR}]`);
  if (own) return own.getAttribute(REVEAL_ATTR);
  const nested = target.querySelector(`[${REVEAL_ATTR}]`);
  return nested?.getAttribute(REVEAL_ATTR) || null;
}
