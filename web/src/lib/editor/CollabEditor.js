import * as Y from "yjs";
import { Awareness } from "y-protocols/awareness";
import { EditorState, TextSelection } from "prosemirror-state";
import { EditorView } from "prosemirror-view";
import { keymap } from "prosemirror-keymap";
import { baseKeymap, exitCode, toggleMark } from "prosemirror-commands";
import {
  initProseMirrorDoc,
  prosemirrorToYXmlFragment,
  redoCommand,
  undoCommand,
  yCursorPlugin,
  ySyncPlugin,
  yUndoPlugin,
  yUndoPluginKey,
} from "y-prosemirror";
import { emptyDocument, isDocumentEmpty, schema } from "./schema.js";
import { createInputRulesPlugin } from "./inputRules.js";
import { spoilerPlugin, toggleSpoilerAt } from "./spoiler.js";
import {
  guardCommand,
  insertHardBreak,
  isInBlockquote,
  maybeExitFenceOnEnter,
  setParagraph,
  toggleBlockquote,
  toggleCodeBlock,
  toggleHeading,
} from "./commands.js";
import { createImageNodeView } from "./imageView.js";
import { serializeMarkdown, serializeText } from "./markdown.js";
import { normalizeLinkUrl } from "../format.js";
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
    this.editable = false;
    this.destroyed = false;

    this.ydoc = new Y.Doc();
    this.fragment = this.ydoc.getXmlFragment("prosemirror");
    if (this.fragment.length === 0) {
      prosemirrorToYXmlFragment(emptyDocument(), this.fragment);
    }

    let initial = initProseMirrorDoc(this.fragment, schema);
    let pmDoc = initial.doc;
    let mapping = initial.mapping;
    if (!pmDoc || pmDoc.childCount === 0) {
      // Defensive recovery for an unexpectedly empty/incompatible fragment.
      const fallback = emptyDocument();
      prosemirrorToYXmlFragment(fallback, this.fragment);
      initial = initProseMirrorDoc(this.fragment, schema);
      pmDoc = initial.doc && initial.doc.childCount > 0 ? initial.doc : fallback;
      mapping = initial.mapping;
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
      spoilerPlugin(),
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
        "aria-label": "共享文档正文",
        "aria-multiline": "true",
      },
      dispatchTransaction: (tr) => {
        // y-prosemirror can dispatch a queued metadata transaction after the
        // view has been torn down (e.g. awareness cleanup while navigating).
        if (this.destroyed || !this.view || !this.view.docView) return;
        // Moving the caret starts a fresh undo group, so continuous typing
        // followed by a selection + formatting action can be undone separately.
        if (tr.selectionSet && !tr.docChanged) this.stopUndoCapture();
        this.view.updateState(this.view.state.apply(tr));
        this.updateToolbar();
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

    // Clicking a spoiler toggles a ProseMirror decoration that keeps it
    // revealed while editing (decorations survive DOM re-renders).
    this.spoilerClickHandler = (event) => {
      const target = event.target instanceof Element ? event.target.closest(".md-spoiler") : null;
      if (!target || !this.view?.dom.contains(target)) return;
      const coords = this.view.posAtCoords({ left: event.clientX, top: event.clientY });
      if (coords) toggleSpoilerAt(this.view, coords.pos);
    };
    this.view.dom.addEventListener("click", this.spoilerClickHandler);

    // Switching tabs/windows does not always fire a DOM focusout on the
    // contenteditable, so explicitly clear the shared cursor on window blur.
    // Remote users then hide this Anon name label until the editor is focused
    // again. (Normal focus changes are already handled by yCursorPlugin.)
    this.windowBlurHandler = () => {
      if (this.destroyed) return;
      const local = this.awareness.getLocalState();
      if (local && local.cursor != null) {
        this.awareness.setLocalStateField("cursor", null);
      }
    };
    window.addEventListener("blur", this.windowBlurHandler);

    this.updateToolbar();
  }

  stopUndoCapture() {
    this.undoManager?.stopCapturing();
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
        const text = node.textContent.replace(/\s+/g, " ").trim() || "无标题";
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
      alt: attachment.filename || "图片",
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
    window.removeEventListener("blur", this.windowBlurHandler);
    if (this.view?.dom) this.view.dom.removeEventListener("click", this.spoilerClickHandler);
    this.view?.destroy();
    this.awareness.setLocalState(null);
  }
}
