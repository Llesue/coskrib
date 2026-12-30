import { describe, expect, test } from "bun:test";
import * as Y from "yjs";
import { Awareness } from "y-protocols/awareness";

function bytesToBase64(bytes) {
  let binary = "";
  for (let i = 0; i < bytes.length; i += 1) binary += String.fromCharCode(bytes[i]);
  return btoa(binary);
}

globalThis.window = globalThis.window ?? {
  setTimeout,
  clearTimeout,
  setInterval,
  clearInterval,
  location: { protocol: "http:", host: "localhost" },
};
globalThis.WebSocket = globalThis.WebSocket ?? { CONNECTING: 0, OPEN: 1, CLOSING: 2, CLOSED: 3 };

const { CollabProvider } = await import("../src/lib/realtime.js");

function makeProvider({ canEdit = false, initialDoc = "" } = {}) {
  const ydoc = new Y.Doc();
  if (initialDoc) {
    const text = ydoc.getText("t");
    ydoc.transact(() => text.insert(0, initialDoc));
  }
  const awareness = new Awareness(ydoc);
  const sent = [];
  const events = {
    modes: [],
    errors: [],
    docReplaced: [],
    acks: [],
    updateAcks: [],
    snapshotStale: 0,
    snapshotRequests: 0,
    grants: [],
    revoked: 0,
  };
  const provider = new CollabProvider({
    slug: "doc",
    ydoc,
    awareness,
    canEdit,
    user: { name: "Tester", anonName: "Anon0001", anonNumber: 1, color: "#123456" },
    handlers: {
      onMode: (mode) => events.modes.push(mode),
      onError: (error) => events.errors.push(error),
      onDocReplaced: (payload) => events.docReplaced.push(payload),
      onSnapshotAck: (seq) => events.acks.push(seq),
      onUpdateAck: (seq) => events.updateAcks.push(seq),
      onSnapshotStale: () => {
        events.snapshotStale += 1;
      },
      onSnapshotRequested: () => {
        events.snapshotRequests += 1;
      },
      onAccessGranted: () => events.grants.push(true),
      onAccessRevoked: () => {
        events.revoked += 1;
      },
    },
  });
  provider.ws = {
    readyState: 1,
    sent: 0,
    send(raw) {
      sent.push(JSON.parse(raw));
    },
    close() {},
  };
  return { provider, ydoc, awareness, sent, events };
}

function serverState(text) {
  const doc = new Y.Doc();
  if (text) {
    const board = doc.getText("t");
    doc.transact(() => board.insert(0, text));
  }
  return {
    update: bytesToBase64(Y.encodeStateAsUpdate(doc)),
    stateVector: bytesToBase64(Y.encodeStateVector(doc)),
  };
}

describe("CollabProvider", () => {
  test("read-only sync applies state and never uploads a full state", () => {
    const { provider, ydoc, sent } = makeProvider({ canEdit: false });
    const server = serverState("shared");
    provider.handleMessage(
      { type: "sync_state", update: server.update, generation: 3, stateVector: server.stateVector },
      "ws",
    );
    expect(ydoc.getText("t").toString()).toBe("shared");
    expect(provider.docEpoch).toBe(3);
    expect(provider.synced).toBe(true);
    expect(sent).toEqual([]);
  });

  test("sync uploads only a state-vector diff of local changes", () => {
    const { provider, ydoc, sent, events } = makeProvider({ canEdit: true, initialDoc: "local" });
    const server = serverState("");
    provider.handleMessage(
      { type: "sync_state", update: server.update, generation: 1, stateVector: server.stateVector },
      "ws",
    );
    expect(ydoc.getText("t").toString()).toBe("local");
    const updates = sent.filter((message) => message.type === "update");
    expect(updates.length).toBe(1);
    expect(updates[0].update.length).toBeGreaterThan(0);
    expect(updates[0].seq).toBe(1);
    expect(provider.hasPendingLocalUpdates()).toBe(true);
    provider.handleMessage({ type: "update_ack", seq: 1 }, "ws");
    expect(provider.hasPendingLocalUpdates()).toBe(false);
    expect(events.updateAcks).toContain(1);
  });

  test("generation mismatch discards stale state and asks for a reload", () => {
    const { provider, ydoc, events, sent } = makeProvider({ canEdit: true });
    const first = serverState("old");
    provider.handleMessage(
      { type: "sync_state", update: first.update, generation: 1, stateVector: first.stateVector },
      "ws",
    );
    const second = serverState("restored");
    provider.handleMessage(
      { type: "sync_state", update: second.update, generation: 2, stateVector: second.stateVector },
      "ws",
    );
    expect(events.docReplaced).toEqual([{ reset: true, generation: 2 }]);
    expect(provider.stale).toBe(true);
    expect(ydoc.getText("t").toString()).toBe("old");
    const updates = sent.filter((message) => message.type === "update");
    expect(updates.every((message) => message.update?.length > 0)).toBe(true);
  });

  test("snapshots are suppressed during composition and carry seq/stateVector afterwards", async () => {
    const { provider, sent } = makeProvider({ canEdit: true });
    const server = serverState("abc");
    provider.handleMessage(
      { type: "sync_state", update: server.update, generation: 4, stateVector: server.stateVector },
      "ws",
    );
    sent.length = 0;
    provider.beginComposition();
    expect(provider.sendSnapshot("md", "text")).toBe(0);
    expect(sent.length).toBe(0);
    provider.endComposition();
    await new Promise((resolve) => setTimeout(resolve, 5));
    expect(provider.sendSnapshot("md", "text")).toBe(1);
    const snapshot = sent.find((message) => message.type === "snapshot");
    expect(snapshot.seq).toBe(1);
    expect(snapshot.generation).toBe(4);
    expect(typeof snapshot.stateVector).toBe("string");
  });

  test("heartbeat, snapshot ack and access events dispatch to handlers", () => {
    const { provider, sent, events } = makeProvider({ canEdit: true });
    provider.handleMessage({ type: "ping" }, "ws");
    expect(sent.some((message) => message.type === "pong")).toBe(true);
    provider.handleMessage({ type: "snapshot_ack", seq: 9 }, "ws");
    expect(events.acks).toEqual([9]);
    provider.handleMessage({ type: "snapshot_requested" }, "ws");
    expect(events.snapshotRequests).toBe(1);
    provider.handleMessage(
      { type: "sync_state", update: serverState("x").update, generation: 1, stateVector: serverState("x").stateVector, snapshotStale: true },
      "ws",
    );
    expect(events.snapshotStale).toBe(1);
    provider.handleMessage({ type: "access_granted" }, "ws");
    expect(events.grants.length).toBe(1);
    provider.handleMessage({ type: "access_revoked" }, "ws");
    expect(events.revoked).toBe(1);
    expect(provider.authRevoked).toBe(true);
  });
});
