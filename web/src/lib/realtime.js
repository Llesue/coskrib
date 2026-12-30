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

function isEmptyUpdate(bytes) {
  return bytes.length === 0 || (bytes.length <= 2 && bytes[0] === 0 && (bytes.length === 1 || bytes[1] === 0));
}

/**
 * Bridges the shared Y.Doc/Awareness with the Rust server.
 *
 * - WebSocket: primary, bidirectional channel (document updates, awareness,
 *   snapshots, heartbeats). Editing is only allowed while a synced WebSocket is
 *   open. Reconnect uses Yjs state-vector diffs.
 * - SSE: automatic read-only fallback when WebSocket cannot connect or drops.
 *   It receives `sync_state` + incremental updates while WebSocket retries in
 *   the background; once WebSocket recovers, SSE is closed and editing resumes.
 * - Document generation: a hard reset (snapshot restore / native overwrite)
 *   bumps the server generation. Clients with an older generation discard
 *   their local state and reload instead of merging stale CRDT history back.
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
    this.stale = false;
    this.mode = "connecting";
    this.synced = false;
    this.sseSynced = false;
    this.everOpened = false;
    this.wsAttempts = 0;
    this.reconnectTimer = null;
    this.sseReopenTimer = null;
    this.fallbackTimer = null;
    this.heartbeatTimer = null;
    this.lastServerActivity = 0;
    this.docEpoch = null;
    this.snapshotSeq = 0;
    this.updateSeq = 0;
    this.latestSentUpdateSeq = 0;
    this.latestAckedUpdateSeq = 0;
    this.compositionActive = false;
    this.compositionFlushTimer = null;
    this.pendingOutgoingDoc = [];
    this.pendingIncomingDoc = [];
    this.pendingIncomingAwareness = [];
    this.pendingSync = null;

    this.docUpdateHandler = (update, origin) => {
      if (origin === REMOTE_ORIGIN || this.stopped || this.stale) return;
      if (!this.canSendEdits() || this.ws?.readyState !== WebSocket.OPEN) return;
      if (this.compositionActive) {
        this.pushPendingDoc(this.pendingOutgoingDoc, update);
        return;
      }
      this.sendUpdate(update);
    };
    this.awarenessHandler = ({ added, updated, removed }, origin) => {
      if (origin === REMOTE_ORIGIN || this.stopped || this.stale) return;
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

  stopConnections() {
    this.clearTimer("reconnect");
    this.clearTimer("sseReopen");
    this.clearTimer("fallback");
    this.stopHeartbeat();
    if (this.compositionFlushTimer !== null) {
      window.clearTimeout(this.compositionFlushTimer);
      this.compositionFlushTimer = null;
    }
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
    this.closeSse();
  }

  close() {
    if (this.stopped) return;
    this.stopped = true;
    this.stopConnections();
    this.pendingOutgoingDoc.length = 0;
    this.pendingIncomingDoc.length = 0;
    this.pendingIncomingAwareness.length = 0;
    this.pendingSync = null;
    this.ydoc.off("update", this.docUpdateHandler);
    this.awareness.off("update", this.awarenessHandler);
    this.awareness.setLocalState(null);
  }

  reauthorize() {
    if (this.stopped) return;
    this.authRevoked = false;
    this.stale = false;
    this.forceReconnect();
  }

  beginComposition() {
    if (this.stopped) return;
    this.compositionActive = true;
    if (this.compositionFlushTimer !== null) {
      window.clearTimeout(this.compositionFlushTimer);
      this.compositionFlushTimer = null;
    }
  }

  endComposition() {
    if (this.stopped) return;
    this.compositionActive = false;
    if (this.compositionFlushTimer !== null) return;
    this.compositionFlushTimer = window.setTimeout(() => {
      this.compositionFlushTimer = null;
      if (this.stopped || this.compositionActive) return;
      this.flushCompositionQueues();
    }, 0);
  }

  pushPendingDoc(queue, update) {
    queue.push(update);
    if (queue.length > 32) {
      try {
        const merged = Y.mergeUpdates(queue.splice(0));
        queue.push(merged);
      } catch {
        queue.splice(0, queue.length - 8);
      }
    }
  }

  flushCompositionQueues() {
    const outgoing = this.pendingOutgoingDoc.splice(0);
    const pendingSync = this.pendingSync;
    this.pendingSync = null;
    if (!pendingSync && outgoing.length > 0 && this.canSendEdits() && this.ws?.readyState === WebSocket.OPEN) {
      try {
        const merged = Y.mergeUpdates(outgoing);
        this.sendUpdate(merged);
      } catch (error) {
        console.warn("Failed to flush deferred document updates", error);
      }
    }
    const incoming = this.pendingIncomingDoc.splice(0);
    if (incoming.length > 0) {
      try {
        Y.applyUpdate(this.ydoc, Y.mergeUpdates(incoming), REMOTE_ORIGIN);
      } catch (error) {
        console.warn("Failed to apply deferred remote update", error);
        this.handlers.onError?.({ code: "sync_failed", message: t("无法应用服务器文档状态") });
      }
    }
    const awarenessQueue = this.pendingIncomingAwareness.splice(0);
    for (const item of awarenessQueue) {
      try {
        if (item.ids) {
          removeAwarenessStates(this.awareness, item.ids, REMOTE_ORIGIN);
        } else {
          applyAwarenessUpdate(this.awareness, item.update, REMOTE_ORIGIN);
        }
      } catch (error) {
        console.warn("Failed to apply deferred awareness update", error);
      }
    }
    if (pendingSync) {
      this.completeSyncState(pendingSync.message, pendingSync.source, false);
    }
  }

  /** Retries WebSocket immediately (used by the browser `online` event). */
  kick() {
    if (this.stopped || this.authRevoked || this.stale) return;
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
    if (this.stopped || this.authRevoked || this.stale) return;
    // The server checks edit permission at WebSocket handshake, so reconnect
    // whenever our permission changes (e.g. a guest joins after unlock).
    this.forceReconnect();
  }

  canSendEdits() {
    return this.canEdit && this.mode === "ws" && this.synced && !this.stale;
  }

  sendUpdate(updateBytes) {
    this.updateSeq += 1;
    const seq = this.updateSeq;
    this.latestSentUpdateSeq = seq;
    this.send({ type: "update", update: bytesToBase64(updateBytes), seq });
  }

  hasPendingLocalUpdates() {
    return this.latestSentUpdateSeq > this.latestAckedUpdateSeq;
  }

  snapshotPayload(markdown, text) {
    return {
      markdown,
      text,
      stateVector: bytesToBase64(Y.encodeStateVector(this.ydoc)),
      generation: this.docEpoch ?? 0,
    };
  }

  sendSnapshot(markdown, text) {
    if (!this.canSendEdits() || this.ws?.readyState !== WebSocket.OPEN) return 0;
    if (this.compositionActive) return 0;
    this.snapshotSeq += 1;
    const seq = this.snapshotSeq;
    const payload = this.snapshotPayload(markdown, text);
    this.send({
      type: "snapshot",
      markdown: payload.markdown,
      text: payload.text,
      stateVector: payload.stateVector,
      generation: payload.generation,
      seq,
    });
    return seq;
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
    if (this.stopped || this.authRevoked || this.stale) return;
    this.stopConnections();
    this.mode = "connecting";
    this.synced = false;
    this.wsAttempts = 0;
    this.emitMode(false);
    this.openWs();
  }

  startHeartbeat() {
    this.stopHeartbeat();
    this.lastServerActivity = Date.now();
    this.heartbeatTimer = window.setInterval(() => {
      if (this.stopped || this.stale) return;
      if (
        this.ws?.readyState === WebSocket.OPEN &&
        Date.now() - this.lastServerActivity > 60000
      ) {
        this.forceReconnect();
      }
    }, 10000);
  }

  stopHeartbeat() {
    if (this.heartbeatTimer !== null) {
      window.clearInterval(this.heartbeatTimer);
      this.heartbeatTimer = null;
    }
  }

  openWs() {
    if (this.stopped || this.authRevoked || this.stale) return;
    if (
      this.ws &&
      (this.ws.readyState === WebSocket.OPEN || this.ws.readyState === WebSocket.CONNECTING)
    ) {
      return;
    }
    const scheme = window.location.protocol === "https:" ? "wss" : "ws";
    let sv = "";
    if (this.docEpoch !== null) {
      try {
        sv = `?sv=${encodeURIComponent(bytesToBase64(Y.encodeStateVector(this.ydoc)))}`;
      } catch {
        sv = "";
      }
    }
    const url = `${scheme}://${window.location.host}/api/articles/${encodeURIComponent(this.slug)}/ws${sv}`;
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
      this.startHeartbeat();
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
      this.stopHeartbeat();
      if (this.stopped || this.authRevoked || this.stale) return;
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
    if (this.stopped || this.authRevoked || this.stale || this.reconnectTimer !== null) return;
    const delay = Math.min(1000 * 2 ** this.wsAttempts, 5000) + Math.floor(Math.random() * 250);
    this.wsAttempts += 1;
    this.reconnectTimer = window.setTimeout(() => {
      this.reconnectTimer = null;
      this.openWs();
    }, delay);
  }

  openSse() {
    if (this.stopped || this.authRevoked || this.stale || this.es) return;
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
    if (this.stopped || this.authRevoked || this.stale || this.sseReopenTimer !== null) return;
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
    if (this.stopped || this.stale) return;
    if (source === "ws") this.lastServerActivity = Date.now();
    let message;
    try {
      message = JSON.parse(raw);
    } catch {
      return;
    }
    if (!message || typeof message.type !== "string") return;
    this.handleMessage(message, source);
  }

  handleEpochMismatch(generation) {
    if (this.stale || this.stopped) return;
    this.stale = true;
    this.synced = false;
    this.stopConnections();
    this.handlers.onDocReplaced?.({ reset: true, generation });
  }

  handleMessage(message, source) {
    switch (message.type) {
      case "ping":
        this.send({ type: "pong" });
        break;
      case "sync_state":
        this.handleSyncState(message, source);
        break;
      case "doc_update": {
        if (
          message.generation != null &&
          this.docEpoch !== null &&
          Number(message.generation) !== this.docEpoch
        ) {
          this.handleEpochMismatch(message.generation);
          break;
        }
        const update = base64ToBytes(message.update);
        if (this.compositionActive) {
          this.pushPendingDoc(this.pendingIncomingDoc, update);
          break;
        }
        try {
          Y.applyUpdate(this.ydoc, update, REMOTE_ORIGIN);
        } catch (error) {
          console.warn("Failed to apply remote update", error);
        }
        break;
      }
      case "awareness": {
        const update = base64ToBytes(message.update);
        if (this.compositionActive) {
          this.pendingIncomingAwareness.push({ update });
          if (this.pendingIncomingAwareness.length > 256) this.pendingIncomingAwareness.shift();
          break;
        }
        try {
          applyAwarenessUpdate(this.awareness, update, REMOTE_ORIGIN);
        } catch (error) {
          console.warn("Failed to apply awareness update", error);
        }
        break;
      }
      case "awareness_remove": {
        const clientIds = message.clientIds ?? [];
        if (this.compositionActive) {
          this.pendingIncomingAwareness.push({ ids: clientIds });
          if (this.pendingIncomingAwareness.length > 256) this.pendingIncomingAwareness.shift();
          break;
        }
        removeAwarenessStates(this.awareness, clientIds, REMOTE_ORIGIN);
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
      case "update_ack": {
        const seq = Number(message.seq) || 0;
        if (seq > this.latestAckedUpdateSeq) this.latestAckedUpdateSeq = seq;
        this.handlers.onUpdateAck?.(this.latestAckedUpdateSeq);
        break;
      }
      case "snapshot_ack":
        this.handlers.onSnapshotAck?.(Number(message.seq) || 0);
        break;
      case "snapshot_requested":
        this.handlers.onSnapshotRequested?.();
        break;
      case "access_granted":
        this.handlers.onAccessGranted?.();
        break;
      case "access_revoked":
        // Stop reconnecting immediately so a stale cookie cannot trigger a
        // failing SSE handshake before the UI has re-checked article access.
        this.authRevoked = true;
        this.synced = false;
        this.stopConnections();
        this.handlers.onAccessRevoked?.();
        break;
      case "article_deleted":
        this.handlers.onArticleDeleted?.();
        break;
      case "identity_banned":
        this.authRevoked = true;
        this.synced = false;
        this.stopConnections();
        this.handlers.onIdentityBanned?.();
        break;
      case "doc_replaced": {
        if (message.generation != null) this.docEpoch = Number(message.generation);
        this.handlers.onDocReplaced?.(message);
        break;
      }
      case "content_snapshot":
        break;
      case "error":
        if (message.code === "stale_doc") {
          this.handleEpochMismatch(message.generation);
          break;
        }
        this.handlers.onError?.(message);
        break;
      default:
        break;
    }
  }

  handleSyncState(message, source) {
    const epoch = Number(message.generation) || 0;
    if (this.docEpoch !== null && this.docEpoch !== epoch) {
      this.handleEpochMismatch(epoch);
      return;
    }
    if (this.compositionActive) {
      this.pushPendingDoc(this.pendingIncomingDoc, base64ToBytes(message.update));
      this.pendingSync = { message, source };
      return;
    }
    this.completeSyncState(message, source, true);
  }

  completeSyncState(message, source, applyUpdate) {
    if (applyUpdate) {
      const syncUpdate = base64ToBytes(message.update);
      try {
        if (!isEmptyUpdate(syncUpdate)) {
          Y.applyUpdate(this.ydoc, syncUpdate, REMOTE_ORIGIN);
        }
      } catch (error) {
        console.warn("Failed to apply sync state", error);
        this.handlers.onError?.({ code: "sync_failed", message: t("无法应用服务器文档状态") });
        return;
      }
    }
    this.docEpoch = Number(message.generation) || 0;
    if (source === "ws") {
      this.mode = "ws";
      this.synced = true;
      this.sseSynced = false;
      let sentDiff = false;
      if (this.canEdit) {
        try {
          const serverVector = message.stateVector ? base64ToBytes(message.stateVector) : null;
          const diff = serverVector
            ? Y.encodeStateAsUpdate(this.ydoc, serverVector)
            : Y.encodeStateAsUpdate(this.ydoc);
          if (!isEmptyUpdate(diff)) {
            this.sendUpdate(diff);
            sentDiff = true;
          } else {
            this.latestAckedUpdateSeq = this.latestSentUpdateSeq;
          }
        } catch (error) {
          console.warn("Failed to compute sync diff", error);
        }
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
      if (!sentDiff && this.latestAckedUpdateSeq >= this.latestSentUpdateSeq) {
        this.handlers.onUpdateAck?.(this.latestAckedUpdateSeq);
      }
      if (this.canEdit && message.snapshotStale) {
        this.handlers.onSnapshotStale?.();
      }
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
