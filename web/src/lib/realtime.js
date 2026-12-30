import * as Y from "yjs";
import {
  applyAwarenessUpdate,
  encodeAwarenessUpdate,
  removeAwarenessStates,
} from "y-protocols/awareness";
import { REMOTE_ORIGIN } from "./syncOrigin.js";
import { t } from "./i18n-core.js";

function bytesToBase64(bytes) {
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode.apply(null, bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

function base64ToBytes(value) {
  const binary = atob(value);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes;
}

/**
 * Bridges the shared Y.Doc/Awareness with the Rust server.
 *
 * - WebSocket: primary, bidirectional channel (document updates, awareness,
 *   snapshots). Editing is only allowed while a synced WebSocket is open.
 * - SSE: automatic read-only fallback when WebSocket cannot connect or drops.
 *   It receives `sync_state` + incremental updates while WebSocket retries in
 *   the background; once WebSocket recovers, SSE is closed and editing resumes.
 */
export class CollabProvider {
  constructor({ slug, ydoc, awareness, canEdit, user, handlers = {} }) {
    this.slug = slug;
    this.ydoc = ydoc;
    this.awareness = awareness;
    this.canEdit = !!canEdit;
    this.user = user;
    this.handlers = handlers;

    this.ws = null;
    this.es = null;
    this.stopped = false;
    this.authRevoked = false;
    this.mode = "connecting";
    this.synced = false;
    this.sseSynced = false;
    this.everOpened = false;
    this.wsAttempts = 0;
    this.reconnectTimer = null;
    this.sseReopenTimer = null;
    this.fallbackTimer = null;

    this.docUpdateHandler = (update, origin) => {
      if (origin === REMOTE_ORIGIN || this.stopped) return;
      if (this.canSendEdits() && this.ws?.readyState === WebSocket.OPEN) {
        this.send({ type: "update", update: bytesToBase64(update) });
      }
    };
    this.awarenessHandler = ({ added, updated, removed }, origin) => {
      if (origin === REMOTE_ORIGIN || this.stopped) return;
      const clientIds = [...added, ...updated, ...removed];
      if (clientIds.length === 0) return;
      if (!this.canSendEdits() || this.ws?.readyState !== WebSocket.OPEN) return;
      const update = encodeAwarenessUpdate(this.awareness, clientIds);
      this.send({
        type: "awareness",
        clientId: this.ydoc.clientID,
        update: bytesToBase64(update),
      });
    };

    this.ydoc.on("update", this.docUpdateHandler);
    this.awareness.on("update", this.awarenessHandler);
  }

  start() {
    if (this.stopped) return;
    this.openWs();
  }

  close() {
    if (this.stopped) return;
    this.stopped = true;
    this.clearTimer("reconnect");
    this.clearTimer("sseReopen");
    this.clearTimer("fallback");
    this.ydoc.off("update", this.docUpdateHandler);
    this.awareness.off("update", this.awarenessHandler);

    const ws = this.ws;
    this.ws = null;
    if (ws) {
      ws.onopen = null;
      ws.onmessage = null;
      ws.onerror = null;
      ws.onclose = null;
      try {
        ws.close();
      } catch {
        // already closed
      }
    }
    const es = this.es;
    this.es = null;
    if (es) {
      es.onopen = null;
      es.onmessage = null;
      es.onerror = null;
      es.close();
    }
    this.awareness.setLocalState(null);
  }

  /** Retries WebSocket immediately (used by the browser `online` event). */
  kick() {
    if (this.stopped || this.authRevoked) return;
    if (
      this.ws &&
      (this.ws.readyState === WebSocket.OPEN || this.ws.readyState === WebSocket.CONNECTING)
    ) {
      return;
    }
    this.clearTimer("reconnect");
    this.openWs();
  }

  setCanEdit(value) {
    const next = !!value;
    if (this.canEdit === next) return;
    this.canEdit = next;
    if (this.stopped || this.authRevoked) return;
    // The server checks edit permission at WebSocket handshake, so reconnect
    // whenever our permission changes (e.g. a guest joins after unlock).
    this.forceReconnect();
  }

  canSendEdits() {
    return this.canEdit && this.mode === "ws" && this.synced;
  }

  sendSnapshot(markdown, text) {
    if (!this.canSendEdits() || this.ws?.readyState !== WebSocket.OPEN) return false;
    this.send({ type: "snapshot", markdown, text });
    return true;
  }

  send(payload) {
    try {
      this.ws?.send(JSON.stringify(payload));
    } catch {
      // Socket is closing; the reconnect flow will resync from the Y.Doc.
    }
  }

  emitMode(reconnected = false) {
    if (this.stopped) return;
    this.handlers.onMode?.({
      mode: this.mode,
      synced: this.synced,
      canEdit: this.canEdit,
      reconnected,
    });
  }

  forceReconnect() {
    if (this.stopped || this.authRevoked) return;
    this.clearTimer("reconnect");
    this.clearTimer("fallback");
    this.clearTimer("sseReopen");
    const ws = this.ws;
    this.ws = null;
    if (ws) {
      ws.onopen = null;
      ws.onmessage = null;
      ws.onerror = null;
      ws.onclose = null;
      try {
        ws.close();
      } catch {
        // ignore
      }
    }
    this.closeSse();
    this.mode = "connecting";
    this.synced = false;
    this.wsAttempts = 0;
    this.emitMode(false);
    this.openWs();
  }

  openWs() {
    if (this.stopped || this.authRevoked) return;
    if (
      this.ws &&
      (this.ws.readyState === WebSocket.OPEN || this.ws.readyState === WebSocket.CONNECTING)
    ) {
      return;
    }
    const scheme = window.location.protocol === "https:" ? "wss" : "ws";
    const url = `${scheme}://${window.location.host}/api/articles/${encodeURIComponent(this.slug)}/ws`;
    let socket;
    try {
      socket = new WebSocket(url);
    } catch {
      this.openSse();
      this.scheduleWsReconnect();
      return;
    }
    this.ws = socket;

    this.clearTimer("fallback");
    this.fallbackTimer = window.setTimeout(() => {
      this.fallbackTimer = null;
      if (this.stopped || this.authRevoked || this.ws !== socket || socket.readyState === WebSocket.OPEN) return;
      // WebSocket is hanging (blocked upgrade, filtered proxy...). Start the
      // read-only SSE fallback now and close the stuck socket to trigger retry.
      this.openSse();
      if (socket.readyState === WebSocket.CONNECTING) {
        try {
          socket.close();
        } catch {
          // ignore
        }
      }
    }, 2200);

    socket.onopen = () => {
      if (this.stopped || this.ws !== socket) return;
      this.clearTimer("fallback");
      this.wsAttempts = 0;
      this.closeSse();
      this.mode = "ws";
      this.synced = false;
      this.emitMode(false);
    };
    socket.onmessage = (event) => {
      if (this.ws !== socket) return;
      this.handleRaw(event.data, "ws");
    };
    socket.onerror = () => {
      // The browser always follows with `close`.
    };
    socket.onclose = () => {
      if (this.ws !== socket) return;
      this.ws = null;
      this.clearTimer("fallback");
      if (this.stopped || this.authRevoked) return;
      if (this.es && this.sseSynced) {
        this.mode = "sse";
        this.synced = true;
      } else {
        this.mode = "connecting";
        this.synced = false;
      }
      this.emitMode(false);
      this.openSse();
      this.scheduleWsReconnect();
    };
  }

  scheduleWsReconnect() {
    if (this.stopped || this.authRevoked || this.reconnectTimer !== null) return;
    const delay = Math.min(1000 * 2 ** this.wsAttempts, 5000) + Math.floor(Math.random() * 250);
    this.wsAttempts += 1;
    this.reconnectTimer = window.setTimeout(() => {
      this.reconnectTimer = null;
      this.openWs();
    }, delay);
  }

  openSse() {
    if (this.stopped || this.authRevoked || this.es) return;
    if (this.ws && this.ws.readyState === WebSocket.OPEN) return;
    let source;
    try {
      source = new EventSource(`/api/articles/${encodeURIComponent(this.slug)}/events`);
    } catch {
      this.scheduleSseReopen();
      return;
    }
    this.es = source;
    this.sseSynced = false;

    source.onmessage = (event) => {
      if (this.es !== source) return;
      this.handleRaw(event.data, "sse");
    };
    source.onerror = () => {
      if (this.es !== source || this.stopped) return;
      this.handlers.onSseError?.();
      if (source.readyState === EventSource.CLOSED) {
        this.es = null;
        this.sseSynced = false;
        source.close();
        if (this.mode === "sse") {
          this.mode = "connecting";
          this.synced = false;
          this.emitMode(false);
        }
        this.scheduleSseReopen();
      }
    };
  }

  scheduleSseReopen() {
    if (this.stopped || this.authRevoked || this.sseReopenTimer !== null) return;
    this.sseReopenTimer = window.setTimeout(() => {
      this.sseReopenTimer = null;
      this.openSse();
    }, 2500);
  }

  closeSse() {
    this.clearTimer("sseReopen");
    const source = this.es;
    this.es = null;
    this.sseSynced = false;
    if (source) {
      source.onopen = null;
      source.onmessage = null;
      source.onerror = null;
      source.close();
    }
  }

  handleRaw(raw, source) {
    if (this.stopped) return;
    let message;
    try {
      message = JSON.parse(raw);
    } catch {
      return;
    }
    if (!message || typeof message.type !== "string") return;
    this.handleMessage(message, source);
  }

  handleMessage(message, source) {
    switch (message.type) {
      case "sync_state": {
        try {
          Y.applyUpdate(this.ydoc, base64ToBytes(message.update), REMOTE_ORIGIN);
        } catch (error) {
          console.warn("Failed to apply sync state", error);
          this.handlers.onError?.({ code: "sync_failed", message: t("无法应用服务器文档状态") });
          return;
        }
        if (source === "ws") {
          this.mode = "ws";
          this.synced = true;
          this.sseSynced = false;
          // Merge any local/offline state by sending our full state once. Yjs
          // updates are idempotent and commutative, so this is always safe.
          const fullState = Y.encodeStateAsUpdate(this.ydoc);
          this.send({ type: "update", update: bytesToBase64(fullState) });
          if (this.canEdit) {
            this.awareness.setLocalState({
              user: {
                name: this.user.name || this.user.anonName,
                anonName: this.user.anonName || this.user.name,
                anonNumber: this.user.anonNumber,
                color: this.user.color,
                avatarUrl: this.user.avatarUrl || "",
              },
              typing: false,
              idle: true,
            });
          } else if (this.awareness.getLocalState() !== null) {
            this.awareness.setLocalState(null);
          }
          const reconnected = this.everOpened;
          this.everOpened = true;
          this.emitMode(reconnected);
        } else {
          this.mode = "sse";
          this.synced = true;
          this.sseSynced = true;
          if (this.awareness.getLocalState() !== null) {
            this.awareness.setLocalState(null);
          }
          const reconnected = this.everOpened;
          this.everOpened = true;
          this.emitMode(reconnected);
        }
        break;
      }
      case "doc_update": {
        try {
          Y.applyUpdate(this.ydoc, base64ToBytes(message.update), REMOTE_ORIGIN);
        } catch (error) {
          console.warn("Failed to apply remote update", error);
        }
        break;
      }
      case "awareness": {
        try {
          applyAwarenessUpdate(this.awareness, base64ToBytes(message.update), REMOTE_ORIGIN);
        } catch (error) {
          console.warn("Failed to apply awareness update", error);
        }
        break;
      }
      case "awareness_remove": {
        removeAwarenessStates(this.awareness, message.clientIds ?? [], REMOTE_ORIGIN);
        break;
      }
      case "presence":
        this.handlers.onPresence?.(message.online ?? 0);
        break;
      case "article_updated":
        this.handlers.onArticleUpdated?.(message.article);
        break;
      case "comments_updated":
        this.handlers.onCommentsUpdated?.(message);
        break;
      case "access_revoked":
        // Stop reconnecting immediately so a stale cookie cannot trigger a
        // failing SSE handshake before the UI has switched to the PIN gate.
        this.authRevoked = true;
        this.synced = false;
        this.clearTimer("reconnect");
        this.clearTimer("sseReopen");
        this.clearTimer("fallback");
        this.closeSse();
        this.handlers.onAccessRevoked?.();
        break;
      case "article_deleted":
        this.handlers.onArticleDeleted?.();
        break;
      case "identity_banned":
        this.authRevoked = true;
        this.synced = false;
        this.clearTimer("reconnect");
        this.clearTimer("sseReopen");
        this.clearTimer("fallback");
        this.closeSse();
        this.handlers.onIdentityBanned?.();
        break;
      case "doc_replaced":
        this.handlers.onDocReplaced?.(message);
        break;
      case "error":
        this.handlers.onError?.(message);
        break;
      default:
        break;
    }
  }

  clearTimer(kind) {
    const key =
      kind === "reconnect"
        ? "reconnectTimer"
        : kind === "sseReopen"
          ? "sseReopenTimer"
          : "fallbackTimer";
    const timer = this[key];
    if (timer !== null) {
      window.clearTimeout(timer);
      this[key] = null;
    }
  }
}
