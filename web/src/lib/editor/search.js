import { Plugin, PluginKey } from "prosemirror-state";
import { Decoration, DecorationSet } from "prosemirror-view";

export const searchPluginKey = new PluginKey("doc-search");

function buildDecorations(doc, query, activeIndex) {
  if (!query) return DecorationSet.empty;
  const lower = query.toLowerCase();
  const decorations = [];
  let index = 0;
  doc.descendants((node, pos) => {
    if (!node.isText) return;
    const text = node.text || "";
    const haystack = text.toLowerCase();
    let offset = 0;
    while (offset <= haystack.length - lower.length) {
      const found = haystack.indexOf(lower, offset);
      if (found === -1) break;
      decorations.push(
        Decoration.inline(pos + found, pos + found + lower.length, {
          class: index === activeIndex ? "search-match active" : "search-match",
        }),
      );
      index += 1;
      offset = found + Math.max(1, lower.length);
    }
  });
  return DecorationSet.create(doc, decorations);
}

export function searchPlugin() {
  return new Plugin({
    key: searchPluginKey,
    state: {
      init() {
        return { query: "", activeIndex: -1, decorations: DecorationSet.empty };
      },
      apply(tr, value) {
        const meta = tr.getMeta(searchPluginKey);
        if (meta?.query !== undefined) {
          return {
            query: meta.query,
            activeIndex: meta.activeIndex ?? 0,
            decorations: buildDecorations(tr.doc, meta.query, meta.activeIndex ?? 0),
          };
        }
        if (!value.query) return value;
        return { ...value, decorations: value.decorations.map(tr.mapping, tr.doc) };
      },
    },
    props: {
      decorations(state) {
        return searchPluginKey.getState(state)?.decorations ?? DecorationSet.empty;
      },
    },
  });
}
