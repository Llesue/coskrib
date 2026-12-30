import * as Y from "yjs";
import { Awareness } from "y-protocols/awareness";
import { EditorState, Plugin, TextSelection } from "prosemirror-state";
import { DOMSerializer, Fragment, Slice } from "prosemirror-model";
import { Decoration, DecorationSet, EditorView } from "prosemirror-view";
import { keymap } from "prosemirror-keymap";
import { baseKeymap, exitCode, toggleMark } from "prosemirror-commands";
import {
  initProseMirrorDoc,
  redoCommand,
  undoCommand,
  yCursorPlugin,
  ySyncPlugin,
  yUndoPlugin,
  yUndoPluginKey,
} from "y-prosemirror";
import { emptyDocument, isDocumentEmpty, schema } from "./schema.js";
import { t } from "../i18n-core.js";
import { createInputRulesPlugin } from "./inputRules.js";
import {
  hideSpoilerReveal,
  revealSpoilerAt,
  spoilerPlugin,
  spoilerRevealIdInDom,
} from "./spoiler.js";
import {
  guardCommand,
  insertHardBreak,
  insertHorizontalRule as insertHorizontalRuleCommand,
  isInBlockquote,
  maybeExitFenceOnEnter,
  setParagraph,
  toggleBlockquote,
  toggleCodeBlock,
  toggleHeading,
} from "./commands.js";
import { createImageNodeView } from "./imageView.js";
import { parseMarkdown } from "./markdownImport.js";
import { searchPlugin, searchPluginKey } from "./search.js";
import { serializeMarkdown, serializeText } from "./markdown.js";
import { normalizeLinkUrl, slugifyHeading } from "../format.js";
import { REMOTE_ORIGIN } from "../syncOrigin.js";

const CURSOR_FALLBACK_COLOR = "#B84A2B";

function cursorBuilder(user, clientId, awareness) {
  const state = awareness?.getStates?.().get(clientId);
  const idle = state ? state.idle !== false : false;
  const cursor = document.createElement("span");
  cursor.className = idle ? "remote-cursor is-idle" : "remote-cursor";
  cursor.dataset.clientId = String(clientId);
  cursor.style.setProperty("--cursor-color", user.color || CURSOR_FALLBACK_COLOR);
  const label = document.createElement("span");
  label.className = "remote-cursor-label";
  label.textContent = user.name || "Anon";
  label.style.backgroundColor = user.color || CURSOR_FALLBACK_COLOR;
  cursor.appendChild(label);
  return cursor;
}

function selectionBuilder(user) {
  return {
    class: "remote-selection",
    style: `background-color: ${user.color || CURSOR_FALLBACK_COLOR}30`,
  };
}

function markActive(state, type) {
  const { from, to, empty, $from } = state.selection;
  if (empty) {
    return !!(state.storedMarks || $from.marks()).some((mark) => mark.type === type);
  }
  return state.doc.rangeHasMark(from, to, type);
}

/**
 * Owns the Yjs document, the awareness instance and the ProseMirror view for
 * one shared document. Networking is handled by CollabProvider, which shares
 * the same `ydoc` and `awareness`.
 */
export class CollabEditor {
  constructor(options) {
    this.slug = options.slug;
    this.me = options.me;
    this.openLightbox = options.openLightbox;
    this.onToolbarChange = options.onToolbarChange;
    this.onLocalChange = options.onLocalChange;
    this.onLinkRequest = options.onLinkRequest;
    this.onSelectionChange = options.onSelectionChange;
    this.onSlashRequest = options.onSlashRequest;
    this.onCompositionStart = options.onCompositionStart;
    this.onCompositionEnd = options.onCompositionEnd;
    this.composing = false;
    this.awaitingCompositionCommit = false;
    this.compositionFallbackTimer = null;
    this.compositionSafetyTimer = null;
    this.searchQuery = "";
    this.searchMatches = [];
    this.searchIndex = -1;
    this.editable = false;
    this.destroyed = false;

    this.ydoc = new Y.Doc();
    this.fragment = this.ydoc.getXmlFragment("prosemirror");
    // Never seed the shared fragment before the server sync arrives. A locally
    // inserted placeholder paragraph would be merged into the authoritative
    // Yjs document and add another blank line on every page load. The
    // ProseMirror view starts from an in-memory empty paragraph; ySyncPlugin
    // renders the server state on `sync_state` and only writes to Yjs once the
    // user actually edits an empty document.
    const initial = this.fragment.length > 0 ? initProseMirrorDoc(this.fragment, schema) : null;
    let pmDoc = initial?.doc;
    let mapping = initial?.mapping ?? new Map();
    if (!pmDoc || pmDoc.childCount === 0) {
      pmDoc = emptyDocument();
    }

    this.awareness = new Awareness(this.ydoc);
    this.awareness.setLocalState(null);

    const isEditable = () => this.editable;

    const plugins = [
      ySyncPlugin(this.fragment, { mapping }),
      yCursorPlugin(this.awareness, {
        cursorBuilder: (user, clientId) => cursorBuilder(user, clientId, this.awareness),
        selectionBuilder,
      }),
      yUndoPlugin(),
      new Plugin({
        props: {
          decorations(state) {
            const decorations = [];
            const counts = new Map();
            state.doc.descendants((node, pos) => {
              if (node.type.name !== "heading") return;
              const base = slugifyHeading(node.textContent);
              const count = (counts.get(base) || 0) + 1;
              counts.set(base, count);
              const id = count === 1 ? base : `${base}-${count}`;
              decorations.push(Decoration.node(pos, pos + node.nodeSize, { id }));
            });
            return DecorationSet.create(state.doc, decorations);
          },
        },
      }),
      spoilerPlugin(),
      searchPlugin(),
      new Plugin({
        props: {
          handleTextInput: (view, from, to, text) => {
            if (text !== "/" || !this.editable) return false;
            const selection = view.state.selection;
            if (!selection.empty) return false;
            const $from = view.state.doc.resolve(from);
            if ($from.parent.type !== schema.nodes.paragraph || $from.parent.textContent.length !== 0) {
              return false;
            }
            const coords = view.coordsAtPos(from);
            queueMicrotask(() => {
              if (this.destroyed) return;
              this.onSlashRequest?.({ x: coords.left, y: coords.bottom });
            });
            return false;
          },
        },
      }),
      createInputRulesPlugin(),
      keymap({
        "Mod-b": guardCommand(isEditable, toggleMark(schema.marks.strong)),
        "Mod-i": guardCommand(isEditable, toggleMark(schema.marks.em)),
        "Mod-u": guardCommand(isEditable, toggleMark(schema.marks.underline)),
        "Mod-Shift-x": guardCommand(isEditable, toggleMark(schema.marks.strike)),
        "Mod-Shift-p": guardCommand(isEditable, toggleMark(schema.marks.spoiler)),
        "Mod-e": guardCommand(isEditable, toggleMark(schema.marks.code)),
        "Mod-Alt-c": guardCommand(isEditable, toggleCodeBlock),
        "Mod-Shift-9": guardCommand(isEditable, toggleBlockquote),
        "Mod-Alt-1": guardCommand(isEditable, toggleHeading(1)),
        "Mod-Alt-2": guardCommand(isEditable, toggleHeading(2)),
        "Mod-Alt-3": guardCommand(isEditable, toggleHeading(3)),
        "Mod-Alt-0": guardCommand(isEditable, setParagraph),
        "Mod-z": guardCommand(isEditable, undoCommand),
        "Mod-Shift-z": guardCommand(isEditable, redoCommand),
        "Mod-y": guardCommand(isEditable, redoCommand),
        "Mod-Enter": guardCommand(isEditable, exitCode),
        Enter: (state, dispatch, view) => {
          if (!this.editable) return false;
          this.stopUndoCapture();
          return maybeExitFenceOnEnter(state, dispatch, view);
        },
        "Shift-Enter": (state, dispatch, view) => {
          if (!this.editable) return false;
          this.stopUndoCapture();
          return insertHardBreak(state, dispatch, view);
        },
        "Mod-k": () => {
          if (!this.editable) return false;
          this.requestLink();
          return true;
        },
      }),
      keymap(baseKeymap),
    ];

    this.view = new EditorView(options.mount, {
      state: EditorState.create({ doc: pmDoc, plugins }),
      nodeViews: {
        image: createImageNodeView((image) => this.openLightbox?.(image)),
      },
      editable: () => this.editable,
      attributes: {
        class: "ProseMirror writer-editor",
        spellcheck: "true",
        autocapitalize: "sentences",
        "aria-label": t("共享文档正文"),
        "aria-multiline": "true",
      },
      dispatchTransaction: (tr) => {
        // y-prosemirror can dispatch a queued metadata transaction after the
        // view has been torn down (e.g. awareness cleanup while navigating).
        if (this.destroyed || !this.view || !this.view.docView) return;
        // Moving the caret starts a fresh undo group, so continuous typing
        // followed by a selection + formatting action can be undone separately.
        if (tr.selectionSet && !tr.docChanged) this.stopUndoCapture();
        const nextState = this.view.state.apply(tr);
        this.view.updateState(nextState);
        this.updateToolbar();
        if (tr.docChanged && this.awaitingCompositionCommit) {
          this.finishComposition();
        }
      },
    });

    this.undoManager = yUndoPluginKey.getState(this.view.state)?.undoManager ?? null;
    if (this.undoManager) {
      // Yjs groups every transaction within `captureTimeout` into one undo
      // step; keep the window short and add explicit boundaries below.
      this.undoManager.captureTimeout = 350;
    }

    this.docListener = (_update, origin) => {
      if (this.destroyed) return;
      if (origin === REMOTE_ORIGIN) {
        queueMicrotask(() => this.updateToolbar());
        return;
      }
      this.updateToolbar();
      this.onLocalChange?.();
    };
    this.ydoc.on("update", this.docListener);

    // Clicking a spoiler reveals it via a ProseMirror decoration. Once the
    // pointer leaves that spoiler, it is covered again 5 seconds later;
    // returning the pointer before then cancels the timer.
    this.spoilerHideTimers = new Map();
    this.spoilerClickHandler = (event) => {
      const target = event.target instanceof Element ? event.target.closest(".md-spoiler") : null;
      if (!target || !this.view?.dom.contains(target)) return;
      const revealId = spoilerRevealIdInDom(target);
      if (revealId) {
        this.clearSpoilerTimer(revealId);
        hideSpoilerReveal(this.view, revealId);
        return;
      }
      const coords = this.view.posAtCoords({ left: event.clientX, top: event.clientY });
      if (coords) revealSpoilerAt(this.view, coords.pos);
    };
    this.spoilerLeaveHandler = (event) => {
      const target = event.target instanceof Element ? event.target.closest(".md-spoiler") : null;
      if (!target || !this.view?.dom.contains(target)) return;
      const related = event.relatedTarget;
      if (related instanceof Node && target.contains(related)) return;
      const revealId = spoilerRevealIdInDom(target);
      if (revealId) this.scheduleSpoilerHide(revealId);
    };
    this.spoilerEnterHandler = (event) => {
      const target = event.target instanceof Element ? event.target.closest(".md-spoiler") : null;
      if (!target || !this.view?.dom.contains(target)) return;
      const revealId = spoilerRevealIdInDom(target);
      if (revealId) this.clearSpoilerTimer(revealId);
    };
    this.view.dom.addEventListener("click", this.spoilerClickHandler);
    this.view.dom.addEventListener("mouseout", this.spoilerLeaveHandler);
    this.view.dom.addEventListener("mouseover", this.spoilerEnterHandler);

    // Clicking/tapping a link opens it in a new tab (desktop) or system
    // browser (WebView shell). Editing the link text still works via the link
    // toolbar button / right-click menu.
    this.linkClickHandler = (event) => {
      if (event.button !== 0) return;
      const anchor = event.target instanceof Element ? event.target.closest("a.md-link") : null;
      if (!anchor || !this.view?.dom.contains(anchor)) return;
      const href = anchor.getAttribute("href") || "";
      if (!/^https?:|^mailto:/i.test(href)) return;
      event.preventDefault();
      event.stopPropagation();
      if (href.toLowerCase().startsWith("mailto:")) {
        window.location.href = href;
        return;
      }
      window.open(href, "_blank", "noopener,noreferrer");
    };
    this.view.dom.addEventListener("click", this.linkClickHandler);

    // Switching tabs/windows does not always fire a DOM focusout on the
    // contenteditable, so explicitly clear the shared cursor on window blur.
    // Remote users then hide this Anon name label until the editor is focused
    // again. (Normal focus changes are already handled by yCursorPlugin.)
    // Track IME composition so remote Yjs updates can be held until the
    // local composition commits; otherwise Android WebView aborts typing.
    this.compositionStartHandler = () => {
      if (this.destroyed) return;
      if (this.compositionFallbackTimer !== null) {
        window.clearTimeout(this.compositionFallbackTimer);
        this.compositionFallbackTimer = null;
      }
      if (this.compositionSafetyTimer !== null) {
        window.clearTimeout(this.compositionSafetyTimer);
      }
      // If a browser/WebView swallows compositionend, do not freeze realtime
      // sync forever: release the composition gate after a bounded interval.
      this.compositionSafetyTimer = window.setTimeout(() => {
        this.compositionSafetyTimer = null;
        if (this.destroyed) return;
        if (this.composing || this.awaitingCompositionCommit) this.finishComposition();
      }, 60000);
      this.awaitingCompositionCommit = false;
      this.composing = true;
      this.onCompositionStart?.();
    };
    this.compositionEndHandler = () => {
      if (this.destroyed) return;
      this.composing = false;
      this.awaitingCompositionCommit = true;
      if (this.compositionFallbackTimer !== null) {
        window.clearTimeout(this.compositionFallbackTimer);
      }
      this.compositionFallbackTimer = window.setTimeout(() => {
        this.compositionFallbackTimer = null;
        if (this.destroyed || !this.awaitingCompositionCommit) return;
        this.finishComposition();
      }, 120);
    };
    this.view.dom.addEventListener("compositionstart", this.compositionStartHandler);
    this.view.dom.addEventListener("compositionend", this.compositionEndHandler);

    this.windowBlurHandler = () => {
      if (this.destroyed) return;
      if (this.composing) this.finishComposition();
      const local = this.awareness.getLocalState();
      if (local && local.cursor != null) {
        this.awareness.setLocalStateField("cursor", null);
      }
    };
    window.addEventListener("blur", this.windowBlurHandler);
    this.visibilityHandler = () => {
      if (this.destroyed) return;
      if (document.visibilityState === "hidden" && (this.composing || this.awaitingCompositionCommit)) {
        this.finishComposition();
      }
    };
    document.addEventListener("visibilitychange", this.visibilityHandler);

    this.updateToolbar();
  }

  finishComposition() {
    const wasPending = this.composing || this.awaitingCompositionCommit;
    this.composing = false;
    this.awaitingCompositionCommit = false;
    if (this.compositionFallbackTimer !== null) {
      window.clearTimeout(this.compositionFallbackTimer);
      this.compositionFallbackTimer = null;
    }
    if (this.compositionSafetyTimer !== null) {
      window.clearTimeout(this.compositionSafetyTimer);
      this.compositionSafetyTimer = null;
    }
    if (wasPending) this.onCompositionEnd?.();
  }

  stopUndoCapture() {
    this.undoManager?.stopCapturing();
  }

  scheduleSpoilerHide(id) {
    if (!id) return;
    this.clearSpoilerTimer(id);
    const timer = window.setTimeout(() => {
      this.spoilerHideTimers.delete(id);
      if (!this.destroyed && this.view) hideSpoilerReveal(this.view, id);
    }, 5000);
    this.spoilerHideTimers.set(id, timer);
  }

  clearSpoilerTimer(id) {
    const timer = this.spoilerHideTimers.get(id);
    if (timer) {
      window.clearTimeout(timer);
      this.spoilerHideTimers.delete(id);
    }
  }

  clearSpoilerTimers() {
    for (const timer of this.spoilerHideTimers.values()) window.clearTimeout(timer);
    this.spoilerHideTimers.clear();
  }

  setEditable(value) {
    const next = !!value;
    if (this.editable === next) return;
    this.editable = next;
    this.stopUndoCapture();
    if (this.view) {
      this.view.setProps({ editable: () => this.editable });
      this.updateToolbar();
    }
  }

  setAwarenessFlag(key, value) {
    if (this.destroyed) return;
    const local = this.awareness.getLocalState();
    if (!local || !local.user) return;
    const next = !!value;
    if (!!local[key] === next) return;
    this.awareness.setLocalStateField(key, next);
  }

  setTyping(typing) {
    this.setAwarenessFlag("typing", typing);
  }

  /** True after 5 seconds without local input; remote cursor labels fade. */
  setIdle(idle) {
    this.setAwarenessFlag("idle", idle);
  }

  focus() {
    this.view?.focus();
  }

  serialize() {
    const doc = this.view.state.doc;
    return {
      markdown: serializeMarkdown(doc),
      text: serializeText(doc),
    };
  }

  updateToolbar() {
    if (this.destroyed || !this.view) return;
    const state = this.view.state;
    const marks = {};
    for (const name of Object.keys(schema.marks)) {
      marks[name] = markActive(state, schema.marks[name]);
    }
    const parent = state.selection.$from.parent;
    let block = "paragraph";
    if (parent.type === schema.nodes.heading) {
      block = `heading${Math.min(3, Math.max(1, Number(parent.attrs.level) || 1))}`;
    } else if (parent.type.name === "code_block") {
      block = "code_block";
    } else if (isInBlockquote(state)) {
      block = "blockquote";
    }
    const headings = [];
    state.doc.forEach((node, offset) => {
      if (node.type === schema.nodes.heading) {
        const level = Math.min(3, Math.max(1, Number(node.attrs.level) || 1));
        const text = node.textContent.replace(/\s+/g, " ").trim() || t("无标题");
        headings.push({ level, text, pos: offset });
      }
    });
    const undoState = yUndoPluginKey.getState(state);
    const undoManager = undoState?.undoManager;
    this.onToolbarChange?.({
      marks,
      block,
      headings,
      canUndo: !!undoManager?.canUndo(),
      canRedo: !!undoManager?.canRedo(),
      linkHref: this.getActiveLinkHref(),
      docEmpty: isDocumentEmpty(state.doc),
      charCount: state.doc.textContent.length,
    });
    if (this.onSelectionChange) {
      const { selection } = state;
      if (!selection.empty && this.editable) {
        try {
          const start = this.view.coordsAtPos(selection.from);
          const end = this.view.coordsAtPos(selection.to);
          const top = Math.min(start.top, end.top);
          const bottom = Math.max(start.bottom, end.bottom);
          // Keep the toolbar fully inside the viewport and flip it below the
          // selection when there is not enough room above (e.g. first line).
          const halfWidth = 96;
          const maxX = Math.max(halfWidth, window.innerWidth - halfWidth);
          const x = Math.min(Math.max((start.left + end.right) / 2, halfWidth), maxX);
          const toolbarRoom = 58;
          const placeBelow = top < toolbarRoom && bottom + toolbarRoom < window.innerHeight;
          this.onSelectionChange({
            visible: true,
            x,
            y: placeBelow ? bottom : top,
            below: placeBelow,
          });
        } catch {
          this.onSelectionChange({ visible: false });
        }
      } else {
        this.onSelectionChange({ visible: false });
      }
    }
  }

  hasSelection() {
    return !!this.view && !this.view.state.selection.empty;
  }

  getCursorPos() {
    return this.view?.state.selection.from ?? 0;
  }

  restoreCursorPos(pos) {
    if (!this.view || !Number.isFinite(pos)) return;
    const max = this.view.state.doc.content.size;
    try {
      const selection = TextSelection.near(this.view.state.doc.resolve(Math.max(0, Math.min(pos, max))));
      if (selection) this.view.dispatch(this.view.state.tr.setSelection(selection));
    } catch {
      // Ignore stale positions after the document was shortened elsewhere.
    }
  }

  /** Returns Markdown + HTML for the selected content, or the whole document when selection is empty. */
  copyPayload() {
    if (!this.view) return null;
    const { state } = this.view;
    const { from, to, empty } = state.selection;
    if (empty) {
      const container = document.createElement("div");
      container.appendChild(DOMSerializer.fromSchema(schema).serializeFragment(state.doc.content));
      return {
        markdown: serializeMarkdown(state.doc),
        html: container.innerHTML,
        text: serializeText(state.doc),
      };
    }
    const slice = state.doc.slice(from, to).content;
    const container = document.createElement("div");
    container.appendChild(DOMSerializer.fromSchema(schema).serializeFragment(slice));
    const nodes = [];
    let inline = [];
    const flushInline = () => {
      if (inline.length === 0) return;
      nodes.push(schema.nodes.paragraph.create(null, inline));
      inline = [];
    };
    slice.forEach((node) => {
      if (node.isInline) {
        inline.push(node);
      } else {
        flushInline();
        nodes.push(node);
      }
    });
    flushInline();
    const temporal = schema.nodes.doc.create(
      null,
      nodes.length > 0 ? nodes : [schema.nodes.paragraph.create()],
    );
    return {
      markdown: serializeMarkdown(temporal),
      html: container.innerHTML,
      text: state.doc.textBetween(from, to, "\n"),
    };
  }

  insertMarkdown(markdown) {
    if (!this.editable || !this.view) return false;
    const parsed = parseMarkdown(markdown);
    if (!parsed || parsed.childCount === 0) return false;
    this.stopUndoCapture();
    const nodes = [];
    parsed.forEach((node) => nodes.push(node));
    const slice = new Slice(Fragment.fromArray(nodes), 0, 0);
    const tr = this.view.state.tr.replaceSelection(slice).scrollIntoView();
    this.view.dispatch(tr);
    this.stopUndoCapture();
    this.view.focus();
    return true;
  }

  deleteSlashBeforeCursor() {
    if (!this.view) return false;
    const { state } = this.view;
    const { from, empty } = state.selection;
    if (!empty || from <= 0) return false;
    const before = state.doc.textBetween(Math.max(0, from - 1), from, "\u0000");
    if (before !== "/") return false;
    this.view.dispatch(state.tr.delete(from - 1, from));
    return true;
  }

  search(query) {
    if (!this.view) return { count: 0, index: -1 };
    this.searchQuery = query;
    const matches = [];
    const lower = query.toLowerCase();
    if (lower) {
      this.view.state.doc.descendants((node, pos) => {
        if (!node.isText) return;
        const haystack = (node.text || "").toLowerCase();
        let offset = 0;
        while (offset <= haystack.length - lower.length) {
          const found = haystack.indexOf(lower, offset);
          if (found === -1) break;
          matches.push({ from: pos + found, to: pos + found + lower.length });
          offset = found + Math.max(1, lower.length);
        }
      });
    }
    this.searchMatches = matches;
    this.searchIndex = matches.length > 0 ? 0 : -1;
    this.applySearch();
    return { count: matches.length, index: this.searchIndex };
  }

  searchStep(direction) {
    if (!this.searchMatches.length) return { count: 0, index: -1 };
    this.searchIndex =
      (this.searchIndex + direction + this.searchMatches.length) % this.searchMatches.length;
    this.applySearch();
    return { count: this.searchMatches.length, index: this.searchIndex };
  }

  applySearch() {
    if (!this.view) return;
    this.view.dispatch(
      this.view.state.tr.setMeta(searchPluginKey, {
        query: this.searchQuery,
        activeIndex: this.searchIndex,
      }),
    );
    const active = this.searchMatches[this.searchIndex];
    if (active) {
      try {
        const dom = this.view.domAtPos(active.from).node;
        const element = dom.nodeType === 1 ? dom : dom.parentElement;
        element?.scrollIntoView({ block: "center", behavior: "smooth" });
      } catch {
        // Scrolling is best-effort.
      }
    }
  }

  clearSearch() {
    this.searchQuery = "";
    this.searchMatches = [];
    this.searchIndex = -1;
    if (this.view) {
      this.view.dispatch(this.view.state.tr.setMeta(searchPluginKey, { query: "", activeIndex: -1 }));
    }
  }

  toggleMark(name) {
    if (!this.editable) return;
    const type = schema.marks[name];
    if (!type) return;
    this.stopUndoCapture();
    const dispatch = (tr) => this.view.dispatch(tr);
    toggleMark(type)(this.view.state, dispatch, this.view);
    this.stopUndoCapture();
    this.view.focus();
  }

  toggleBlock(name) {
    if (!this.editable) return;
    let command;
    if (name === "code_block") command = toggleCodeBlock;
    else if (name === "blockquote") command = toggleBlockquote;
    else if (name.startsWith("heading")) {
      const level = Number(name.slice("heading".length)) || 1;
      command = toggleHeading(level);
    } else {
      command = setParagraph;
    }
    this.stopUndoCapture();
    const dispatch = (tr) => this.view.dispatch(tr);
    command(this.view.state, dispatch, this.view);
    this.stopUndoCapture();
    this.view.focus();
  }

  insertHorizontalRule() {
    if (!this.editable) return;
    this.stopUndoCapture();
    insertHorizontalRuleCommand(this.view.state, (tr) => this.view.dispatch(tr), this.view);
    this.stopUndoCapture();
    this.view.focus();
  }

  /** Scrolls the editor so the heading at `index` is centered in the viewport. */
  scrollToHeading(index) {
    if (!this.view) return;
    const elements = this.view.dom.querySelectorAll("h1, h2, h3");
    const element = elements[index];
    if (!element) return;
    const reduceMotion = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    element.scrollIntoView({ behavior: reduceMotion ? "auto" : "smooth", block: "center" });
  }

  undo() {
    if (!this.editable) return;
    undoCommand(this.view.state, (tr) => this.view.dispatch(tr));
    this.view.focus();
  }

  redo() {
    if (!this.editable) return;
    redoCommand(this.view.state, (tr) => this.view.dispatch(tr));
    this.view.focus();
  }

  /** Contiguous range of the link mark around the caret, if any. */
  linkRangeAtCursor() {
    const { state } = this.view;
    const { $from, empty } = state.selection;
    if (!empty) return null;
    const type = schema.marks.link;
    const pos = $from.pos;
    const start = $from.start();
    const end = $from.end();
    let current = null;
    let found = null;
    state.doc.nodesBetween(start, end, (node, nodePos) => {
      if (!node.isText) return;
      const link = type.isInSet(node.marks);
      if (link) {
        if (current && current.href === link.attrs.href && current.to === nodePos) {
          current.to = nodePos + node.nodeSize;
        } else {
          current = { from: nodePos, to: nodePos + node.nodeSize, href: link.attrs.href };
        }
        if (nodePos <= pos && pos <= nodePos + node.nodeSize) found = current;
      } else {
        current = null;
      }
    });
    return found;
  }

  getActiveLinkHref() {
    const { state } = this.view;
    const { from, to, empty, $from } = state.selection;
    const type = schema.marks.link;
    if (empty) {
      const range = this.linkRangeAtCursor();
      if (range) return range.href;
      const mark = type.isInSet(state.storedMarks || $from.marks());
      return mark ? mark.attrs.href : null;
    }
    let href = null;
    state.doc.nodesBetween(from, to, (node) => {
      if (href) return false;
      if (node.isText) {
        const mark = type.isInSet(node.marks);
        if (mark) href = mark.attrs.href;
      }
      return true;
    });
    return href;
  }

  requestLink() {
    if (!this.editable) return;
    const href = this.getActiveLinkHref();
    this.onLinkRequest?.({
      href: href || "",
      active: !!href,
      hasSelection: !this.view.state.selection.empty,
    });
  }

  applyLink(raw) {
    if (!this.editable) return false;
    const href = normalizeLinkUrl(raw);
    if (!href) return false;
    const { state } = this.view;
    const type = schema.marks.link;
    const { from, to, empty } = state.selection;
    const tr = state.tr;
    if (!empty) {
      tr.removeMark(from, to, type);
      tr.addMark(from, to, type.create({ href }));
    } else {
      const range = this.linkRangeAtCursor();
      if (range) {
        tr.removeMark(range.from, range.to, type);
        tr.addMark(range.from, range.to, type.create({ href }));
      } else {
        tr.insertText(href, from, to);
        tr.addMark(from, from + href.length, type.create({ href }));
      }
    }
    tr.removeStoredMark(type);
    this.stopUndoCapture();
    this.view.dispatch(tr.scrollIntoView());
    this.stopUndoCapture();
    this.view.focus();
    return true;
  }

  removeLink() {
    if (!this.editable) return;
    const { state } = this.view;
    const type = schema.marks.link;
    const { from, to, empty } = state.selection;
    const tr = state.tr;
    if (!empty) {
      tr.removeMark(from, to, type);
    } else {
      const range = this.linkRangeAtCursor();
      if (range) tr.removeMark(range.from, range.to, type);
    }
    tr.removeStoredMark(type);
    this.stopUndoCapture();
    this.view.dispatch(tr.scrollIntoView());
    this.stopUndoCapture();
    this.view.focus();
  }

  /**
   * Inserts an uploaded image at the caret. Inside code blocks (where inline
   * images are not allowed) a new paragraph with the image is added after the
   * enclosing top-level block instead.
   */
  insertImage(attachment) {
    if (!this.editable) return;
    const { state } = this.view;
    const imageType = schema.nodes.image;
    const node = imageType.create({
      src: attachment.url,
      alt: t("图片"),
      attachmentId: attachment.id || "",
      width: attachment.width || 0,
      height: attachment.height || 0,
    });
    const { $to } = state.selection;
    let tr = state.tr;
    if ($to.parent.canReplaceWith($to.index(), $to.index(), imageType)) {
      const pos = $to.pos;
      tr.insert(pos, node);
      tr.setSelection(TextSelection.near(tr.doc.resolve(pos + 1)));
    } else {
      const afterBlock = $to.after(1);
      tr.insert(afterBlock, schema.nodes.paragraph.create(null, node));
      tr.setSelection(TextSelection.near(tr.doc.resolve(afterBlock + 1)));
    }
    this.stopUndoCapture();
    this.view.dispatch(tr.scrollIntoView());
    this.stopUndoCapture();
    this.view.focus();
  }

  /** Moves the caret to the clicked position before opening the context menu. */
  moveSelectionNearCoords(x, y) {
    const info = this.view.posAtCoords({ left: x, top: y });
    if (!info) return;
    const { state } = this.view;
    const current = state.selection;
    // Right-clicking inside an existing selection keeps it, so the context
    // menu's formatting buttons can act on the selected text.
    if (!current.empty && info.pos >= current.from && info.pos <= current.to) return;
    try {
      const selection = TextSelection.near(state.doc.resolve(info.pos));
      if (selection) this.view.dispatch(state.tr.setSelection(selection));
    } catch {
      // Clicking outside the document text keeps the current selection.
    }
  }

  destroy() {
    if (this.destroyed) return;
    this.destroyed = true;
    this.ydoc.off("update", this.docListener);
    if (this.compositionFallbackTimer !== null) {
      window.clearTimeout(this.compositionFallbackTimer);
      this.compositionFallbackTimer = null;
    }
    if (this.compositionSafetyTimer !== null) {
      window.clearTimeout(this.compositionSafetyTimer);
      this.compositionSafetyTimer = null;
    }
    window.removeEventListener("blur", this.windowBlurHandler);
    document.removeEventListener("visibilitychange", this.visibilityHandler);
    if (this.spoilerHideTimers) this.clearSpoilerTimers();
    if (this.view?.dom) {
      this.view.dom.removeEventListener("click", this.spoilerClickHandler);
      this.view.dom.removeEventListener("mouseout", this.spoilerLeaveHandler);
      this.view.dom.removeEventListener("mouseover", this.spoilerEnterHandler);
      this.view.dom.removeEventListener("click", this.linkClickHandler);
      this.view.dom.removeEventListener("compositionstart", this.compositionStartHandler);
      this.view.dom.removeEventListener("compositionend", this.compositionEndHandler);
    }
    this.view?.destroy();
    this.awareness.setLocalState(null);
  }
}
