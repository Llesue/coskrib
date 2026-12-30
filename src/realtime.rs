use crate::crdt;
use crate::db::Db;
use crate::error::{ApiError, ApiResult};
use crate::models::Article;
use crate::repo;
use crate::state::AppState;
use dashmap::DashMap;
use serde::Serialize;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::{mpsc, Notify, OwnedMutexGuard};
use yrs::{Doc, ReadTxn, StateVector, Transact};

pub struct Subscriber {
    pub user_id: String,
    pub is_owner: bool,
    pub can_edit: bool,
    /// Hash of the share-link token this subscription relied on, if any.
    pub share_token: Option<String>,
    /// Hashes of valid owner credentials presented during handshake.
    pub owner_tokens: Vec<String>,
    /// Yjs awareness client id claimed by this connection.
    pub client_id: Option<u64>,
    /// Document generation this subscription was authorized against.
    pub generation: u64,
    pub tx: mpsc::Sender<ServerEvent>,
}

struct AwarenessEntry {
    sub_id: u64,
    update: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArticleUpdateDto {
    pub visibility: String,
    pub locked: bool,
    pub ownerless: bool,
    pub indexable: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerEvent {
    /// Incremental or full Yjs document state sent to a newly connected or
    /// reconnecting subscriber.
    SyncState {
        update: String,
        generation: u64,
        #[serde(rename = "stateVector")]
        state_vector: String,
        #[serde(rename = "snapshotStale")]
        snapshot_stale: bool,
    },
    /// Incremental Yjs update broadcast after an editor applied local changes.
    DocUpdate {
        update: String,
        generation: u64,
    },
    Awareness {
        #[serde(rename = "clientId")]
        client_id: u64,
        update: String,
    },
    AwarenessRemove {
        #[serde(rename = "clientIds")]
        client_ids: Vec<u64>,
    },
    Presence {
        online: usize,
    },
    ArticleUpdated {
        article: ArticleUpdateDto,
    },
    ArticleDeleted,
    AccessRevoked,
    /// Sent to a specific identity when an owner approves their edit request.
    AccessGranted,
    /// Sent when an owner restores a historical snapshot; clients reload.
    DocReplaced {
        update: String,
        generation: u64,
    },
    /// Plain Markdown snapshot broadcast for native clients that do not speak Yjs.
    ContentSnapshot {
        markdown: String,
        #[serde(rename = "updatedAt")]
        updated_at: i64,
    },
    /// Sent when an identity is removed/banned from an article.
    IdentityBanned,
    /// Sent after comments are added or removed so clients can keep the
    /// header comment count in sync without polling.
    CommentsUpdated {
        count: usize,
        added: bool,
        by: Option<i64>,
    },
    /// Server acknowledgement of an applied Yjs update.
    UpdateAck {
        seq: u64,
    },
    /// Server acknowledgement of a saved Markdown snapshot.
    SnapshotAck {
        seq: u64,
    },
    /// Asks an eligible editor to flush a stale Markdown snapshot.
    SnapshotRequested,
    Error {
        code: String,
        message: String,
    },
}

#[derive(Debug)]
pub enum ApplyError {
    Removed,
    ReadOnly,
    Stale,
    Invalid(String),
    Internal(String),
}

#[derive(Debug)]
pub enum SnapshotError {
    Removed,
    ReadOnly,
    Stale,
    Superseded,
}

#[derive(Debug)]
pub enum AwarenessError {
    Removed,
    ReadOnly,
    Stale,
    Invalid,
    ClientMismatch,
}

#[derive(Clone, Copy, Debug)]
pub struct SnapshotTicket {
    pub version: u64,
    pub generation: u64,
}

fn lock_doc(doc: &Mutex<Doc>) -> MutexGuard<'_, Doc> {
    match doc.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn lock_lifecycle(lock: &Mutex<()>) -> MutexGuard<'_, ()> {
    match lock.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn now_secs() -> u64 {
    repo::now_secs().max(0) as u64
}

pub struct Room {
    pub article_id: String,
    pub slug: String,
    subs: DashMap<u64, Subscriber>,
    awareness: DashMap<u64, AwarenessEntry>,
    next_sub_id: AtomicU64,
    doc: Arc<Mutex<Doc>>,
    dirty: Arc<AtomicBool>,
    version: Arc<AtomicU64>,
    snapshot_version: Arc<AtomicU64>,
    generation: Arc<AtomicU64>,
    closed: Arc<AtomicBool>,
    notify: Arc<Notify>,
    persist_lock: Arc<tokio::sync::Mutex<()>>,
    lifecycle: Mutex<()>,
    last_activity: Arc<AtomicU64>,
    last_snapshot_at: Arc<AtomicU64>,
    last_snapshot_request_at: Arc<AtomicU64>,
    snapshot_watch_armed: Arc<AtomicBool>,
}

impl Room {
    fn new(
        article_id: &str,
        slug: &str,
        doc: Doc,
        generation: u64,
        snapshot_version: i64,
        state_version: i64,
    ) -> Self {
        let snapshot_version = snapshot_version.max(0) as u64;
        let version = snapshot_version.max(state_version.max(0) as u64);
        let now = now_secs();
        Self {
            article_id: article_id.to_string(),
            slug: slug.to_string(),
            subs: DashMap::new(),
            awareness: DashMap::new(),
            next_sub_id: AtomicU64::new(1),
            doc: Arc::new(Mutex::new(doc)),
            dirty: Arc::new(AtomicBool::new(false)),
            version: Arc::new(AtomicU64::new(version)),
            snapshot_version: Arc::new(AtomicU64::new(snapshot_version)),
            generation: Arc::new(AtomicU64::new(generation)),
            closed: Arc::new(AtomicBool::new(false)),
            notify: Arc::new(Notify::new()),
            persist_lock: Arc::new(tokio::sync::Mutex::new(())),
            lifecycle: Mutex::new(()),
            last_activity: Arc::new(AtomicU64::new(now)),
            last_snapshot_at: Arc::new(AtomicU64::new(now)),
            last_snapshot_request_at: Arc::new(AtomicU64::new(0)),
            snapshot_watch_armed: Arc::new(AtomicBool::new(false)),
        }
    }

    fn touch(&self) {
        self.last_activity.store(now_secs(), Ordering::SeqCst);
    }

    /// Starts the debounced persistence worker. Called exactly once, when the
    /// room wins the DashMap entry race in `RoomManager::room_for`.
    fn spawn_persistence(self: &Arc<Self>, db: Db) {
        let room_id = self.article_id.clone();
        let doc = self.doc.clone();
        let dirty = self.dirty.clone();
        let version = self.version.clone();
        let closed = self.closed.clone();
        let notify = self.notify.clone();
        let persist_lock = self.persist_lock.clone();

        tokio::spawn(async move {
            loop {
                notify.notified().await;
                if closed.load(Ordering::SeqCst) && !dirty.load(Ordering::SeqCst) {
                    break;
                }
                // Coalesce rapid keystroke updates into one snapshot write.
                tokio::time::sleep(Duration::from_millis(180)).await;
                loop {
                    if !dirty.swap(false, Ordering::SeqCst) {
                        break;
                    }
                    let version_before = version.load(Ordering::SeqCst);
                    let doc_for_encode = doc.clone();
                    let encoded = tokio::task::spawn_blocking(move || {
                        let guard = lock_doc(&doc_for_encode);
                        crdt::encode_state(&guard)
                    })
                    .await;
                    let state = match encoded {
                        Ok(state) => state,
                        Err(err) => {
                            tracing::error!(error = %err, "failed to encode Yjs document");
                            dirty.store(true, Ordering::SeqCst);
                            break;
                        }
                    };
                    let article_id = room_id.clone();
                    let version_for_save = version.clone();
                    let saved = {
                        let _persist_guard = persist_lock.lock().await;
                        db.call(move |conn| {
                            if version_for_save.load(Ordering::SeqCst) != version_before {
                                return Ok(());
                            }
                            repo::save_document_state(
                                conn,
                                &article_id,
                                &state,
                                version_before.min(i64::MAX as u64) as i64,
                                repo::now_secs(),
                            )
                            .map_err(ApiError::from)
                        })
                        .await
                    };
                    if let Err(err) = saved {
                        tracing::error!(error = %err, "failed to persist Yjs state");
                        dirty.store(true, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        break;
                    }
                }
                if closed.load(Ordering::SeqCst) {
                    break;
                }
            }
        });
    }

    pub fn online(&self) -> usize {
        let mut users = HashSet::new();
        for entry in self.subs.iter() {
            users.insert(entry.value().user_id.clone());
        }
        users.len()
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    pub fn current_version(&self) -> u64 {
        self.version.load(Ordering::SeqCst)
    }

    pub async fn persistence_guard(&self) -> OwnedMutexGuard<()> {
        self.persist_lock.clone().lock_owned().await
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_subscriber(
        self: &Arc<Self>,
        user_id: String,
        is_owner: bool,
        can_edit: bool,
        share_token: Option<String>,
        owner_tokens: Vec<String>,
        tx: mpsc::Sender<ServerEvent>,
    ) -> Option<u64> {
        let sub_id = self.next_sub_id.fetch_add(1, Ordering::Relaxed);
        let inserted = {
            let _lifecycle = lock_lifecycle(&self.lifecycle);
            if self.closed.load(Ordering::SeqCst) {
                return None;
            }
            let generation = self.generation.load(Ordering::SeqCst);
            self.subs.insert(
                sub_id,
                Subscriber {
                    user_id,
                    is_owner,
                    can_edit,
                    share_token,
                    owner_tokens,
                    client_id: None,
                    generation,
                    tx,
                },
            );
            self.touch();
            true
        };
        if !inserted {
            return None;
        }
        self.broadcast_presence();
        Some(sub_id)
    }

    pub fn send_to(&self, sub_id: u64, event: ServerEvent) -> bool {
        match self.subs.get(&sub_id) {
            Some(sub) => sub.tx.try_send(event).is_ok(),
            None => false,
        }
    }

    pub fn notify_identity(&self, identity_id: &str, event: ServerEvent) {
        let ids: Vec<u64> = self
            .subs
            .iter()
            .filter(|entry| entry.value().user_id == identity_id)
            .map(|entry| *entry.key())
            .collect();
        for id in ids {
            let _ = self.send_to(id, event.clone());
        }
    }

    pub fn broadcast(&self, event: ServerEvent) {
        self.broadcast_except(event, None);
    }

    /// Relays an incremental document update to every subscriber except the
    /// editor that produced it.
    pub fn broadcast_update_except(&self, exclude_sub: u64, update: String, generation: u64) {
        self.broadcast_except(
            ServerEvent::DocUpdate { update, generation },
            Some(exclude_sub),
        );
    }

    fn broadcast_except(&self, event: ServerEvent, except_sub: Option<u64>) {
        let ids: Vec<u64> = self.subs.iter().map(|entry| *entry.key()).collect();
        let mut dead = Vec::new();
        for id in ids {
            if Some(id) == except_sub {
                continue;
            }
            if let Some(sub) = self.subs.get(&id) {
                if sub.tx.try_send(event.clone()).is_err() {
                    dead.push(id);
                }
            }
        }
        for id in dead {
            self.remove_subscriber(id);
        }
    }

    fn broadcast_presence(&self) {
        self.broadcast(ServerEvent::Presence {
            online: self.online(),
        });
    }

    pub async fn current_state_bytes(&self) -> Result<Vec<u8>, String> {
        let doc = self.doc.clone();
        tokio::task::spawn_blocking(move || {
            let guard = lock_doc(&doc);
            crdt::encode_state(&guard)
        })
        .await
        .map_err(|err| format!("encode task failed: {err}"))
    }

    async fn encode_sync_state(
        &self,
        state_vector: Option<StateVector>,
    ) -> Result<(String, String, u64, bool), String> {
        let doc = self.doc.clone();
        let generation = self.generation.clone();
        let version = self.version.clone();
        let snapshot_version = self.snapshot_version.clone();
        tokio::task::spawn_blocking(move || {
            let guard = lock_doc(&doc);
            let update = crdt::encode_diff(&guard, state_vector.as_ref());
            let sv = crdt::encode_state_vector(&guard);
            let generation = generation.load(Ordering::SeqCst);
            let snapshot_stale =
                version.load(Ordering::SeqCst) > snapshot_version.load(Ordering::SeqCst);
            (
                crdt::encode_b64(&update),
                crdt::encode_b64(&sv),
                generation,
                snapshot_stale,
            )
        })
        .await
        .map_err(|err| format!("encode task failed: {err}"))
    }

    pub async fn state_bytes_for_version(self: &Arc<Self>, version: u64) -> Option<Vec<u8>> {
        let room = self.clone();
        tokio::task::spawn_blocking(move || {
            let _lifecycle = lock_lifecycle(&room.lifecycle);
            let guard = lock_doc(&room.doc);
            if room.version.load(Ordering::SeqCst) != version {
                return None;
            }
            Some(crdt::encode_state(&guard))
        })
        .await
        .ok()
        .flatten()
    }

    /// Installs a hard document replacement. Callers must hold `persistence_guard`
    /// and persist the replacement to SQLite before calling this.
    pub async fn install_replaced_doc(
        &self,
        new_doc: Doc,
        new_generation: u64,
        new_version: u64,
    ) -> Result<String, String> {
        let encoded = {
            let _lifecycle = lock_lifecycle(&self.lifecycle);
            let mut guard = lock_doc(&self.doc);
            *guard = new_doc;
            self.generation.store(new_generation, Ordering::SeqCst);
            self.version.store(new_version, Ordering::SeqCst);
            self.snapshot_version.store(new_version, Ordering::SeqCst);
            self.last_snapshot_at.store(now_secs(), Ordering::SeqCst);
            self.dirty.store(false, Ordering::SeqCst);
            self.touch();
            crdt::encode_state(&guard)
        };
        Ok(crdt::encode_b64(&encoded))
    }

    /// Sends the initial document state (or a diff against the client's state
    /// vector) and all cached awareness states to one subscriber.
    pub async fn send_initial_state(&self, sub_id: u64, state_vector: Option<StateVector>) {
        match self.encode_sync_state(state_vector).await {
            Ok((update, server_vector, generation, snapshot_stale)) => {
                self.send_to(
                    sub_id,
                    ServerEvent::SyncState {
                        update,
                        generation,
                        state_vector: server_vector,
                        snapshot_stale,
                    },
                );
            }
            Err(err) => {
                tracing::error!(error = %err, "failed to encode initial sync state");
                self.send_to(
                    sub_id,
                    ServerEvent::Error {
                        code: "internal_error".to_string(),
                        message: "failed to encode document state".to_string(),
                    },
                );
            }
        }
        let cached: Vec<(u64, String)> = self
            .awareness
            .iter()
            .map(|entry| (*entry.key(), entry.value().update.clone()))
            .collect();
        for (client_id, update) in cached {
            self.send_to(sub_id, ServerEvent::Awareness { client_id, update });
        }
    }

    /// Applies a Yjs update from a specific subscriber after re-validating its
    /// live permissions and document generation atomically.
    pub async fn apply_update_from(
        self: &Arc<Self>,
        sub_id: u64,
        bytes: Vec<u8>,
    ) -> Result<u64, ApplyError> {
        let room = self.clone();
        let result = tokio::task::spawn_blocking(move || {
            let _lifecycle = lock_lifecycle(&room.lifecycle);
            if room.closed.load(Ordering::SeqCst) {
                return Err(ApplyError::Removed);
            }
            let current_generation = room.generation.load(Ordering::SeqCst);
            {
                let Some(sub) = room.subs.get(&sub_id) else {
                    return Err(ApplyError::Removed);
                };
                if !sub.can_edit {
                    return Err(ApplyError::ReadOnly);
                }
                if sub.generation != current_generation {
                    return Err(ApplyError::Stale);
                }
            }
            let guard = lock_doc(&room.doc);
            crdt::apply_update(&guard, &bytes).map_err(ApplyError::Invalid)?;
            room.version.fetch_add(1, Ordering::SeqCst);
            room.dirty.store(true, Ordering::SeqCst);
            room.touch();
            Ok(current_generation)
        })
        .await
        .map_err(|err| ApplyError::Internal(format!("apply task failed: {err}")))?;
        if result.is_ok() {
            self.notify.notify_one();
            self.arm_snapshot_watchdog();
        }
        result
    }

    fn arm_snapshot_watchdog(self: &Arc<Self>) {
        if self.snapshot_watch_armed.swap(true, Ordering::SeqCst) {
            return;
        }
        let room = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            room.snapshot_watch_armed.store(false, Ordering::SeqCst);
            room.request_snapshot_if_stale();
        });
    }

    fn request_snapshot_if_stale(&self) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        if self.version.load(Ordering::SeqCst) <= self.snapshot_version.load(Ordering::SeqCst) {
            return;
        }
        let now = now_secs();
        if now.saturating_sub(self.last_snapshot_at.load(Ordering::SeqCst)) < 4 {
            return;
        }
        if now.saturating_sub(self.last_snapshot_request_at.load(Ordering::SeqCst)) < 5 {
            return;
        }
        let generation = self.generation.load(Ordering::SeqCst);
        let candidate = {
            let mut found = None;
            for entry in self.subs.iter() {
                let sub = entry.value();
                if sub.can_edit && sub.generation == generation {
                    found = Some(*entry.key());
                    break;
                }
            }
            found
        };
        if let Some(sub_id) = candidate {
            self.last_snapshot_request_at.store(now, Ordering::SeqCst);
            self.send_to(sub_id, ServerEvent::SnapshotRequested);
        }
    }

    pub fn note_snapshot_stored(&self, version: u64) {
        self.snapshot_version.fetch_max(version, Ordering::SeqCst);
        self.last_snapshot_at.store(now_secs(), Ordering::SeqCst);
    }

    pub fn set_awareness_from(
        &self,
        sub_id: u64,
        client_id: u64,
        update: String,
        decoded_ids: &[u64],
    ) -> Result<(), AwarenessError> {
        if decoded_ids.len() != 1 || decoded_ids[0] != client_id {
            return Err(AwarenessError::Invalid);
        }
        {
            let _lifecycle = lock_lifecycle(&self.lifecycle);
            if self.closed.load(Ordering::SeqCst) {
                return Err(AwarenessError::Removed);
            }
            let current_generation = self.generation.load(Ordering::SeqCst);
            let user_id = {
                let sub = self.subs.get(&sub_id).ok_or(AwarenessError::Removed)?;
                if !sub.can_edit {
                    return Err(AwarenessError::ReadOnly);
                }
                if sub.generation != current_generation {
                    return Err(AwarenessError::Stale);
                }
                if let Some(existing) = sub.client_id {
                    if existing != client_id {
                        return Err(AwarenessError::ClientMismatch);
                    }
                }
                sub.user_id.clone()
            };
            if let Some(entry) = self.awareness.get(&client_id) {
                if entry.sub_id != sub_id {
                    // A reconnecting tab of the same identity may take over its
                    // own awareness client id before the stale socket expires.
                    let same_identity = self
                        .subs
                        .get(&entry.sub_id)
                        .map(|old| old.user_id == user_id)
                        .unwrap_or(false);
                    if !same_identity {
                        return Err(AwarenessError::ClientMismatch);
                    }
                }
            }
            let mut sub = self.subs.get_mut(&sub_id).ok_or(AwarenessError::Removed)?;
            sub.client_id = Some(client_id);
            self.awareness.insert(
                client_id,
                AwarenessEntry {
                    sub_id,
                    update: update.clone(),
                },
            );
            self.touch();
        }
        self.broadcast_except(ServerEvent::Awareness { client_id, update }, Some(sub_id));
        Ok(())
    }

    pub fn remove_subscriber(&self, sub_id: u64) -> bool {
        let (removed, client_ids) = {
            let _lifecycle = lock_lifecycle(&self.lifecycle);
            if self.subs.remove(&sub_id).is_none() {
                return false;
            }
            let client_ids = self.remove_awareness_for_sub_locked(sub_id);
            (true, client_ids)
        };
        if !removed {
            return false;
        }
        if !client_ids.is_empty() {
            self.broadcast(ServerEvent::AwarenessRemove { client_ids });
        }
        self.broadcast_presence();
        true
    }

    fn remove_awareness_for_sub_locked(&self, sub_id: u64) -> Vec<u64> {
        let client_ids: Vec<u64> = self
            .awareness
            .iter()
            .filter(|entry| entry.value().sub_id == sub_id)
            .map(|entry| *entry.key())
            .collect();
        for client_id in &client_ids {
            self.awareness.remove(client_id);
        }
        client_ids
    }

    /// Promotes every connection of `user_id` to owner (used when an ownerless
    /// article such as /main is claimed).
    pub fn promote_owner(&self, user_id: &str) {
        let _lifecycle = lock_lifecycle(&self.lifecycle);
        for mut sub in self.subs.iter_mut() {
            if sub.user_id == user_id {
                sub.is_owner = true;
                sub.can_edit = true;
            }
        }
    }

    pub fn update_subscriber_permissions(&self, sub_id: u64, is_owner: bool, can_edit: bool) {
        let _lifecycle = lock_lifecycle(&self.lifecycle);
        if let Some(mut sub) = self.subs.get_mut(&sub_id) {
            sub.is_owner = is_owner;
            sub.can_edit = can_edit;
        }
    }

    fn kick_where<F>(&self, predicate: F, event: ServerEvent) -> usize
    where
        F: Fn(&Subscriber) -> bool,
    {
        let (count, removed_clients) = {
            let _lifecycle = lock_lifecycle(&self.lifecycle);
            let ids: Vec<u64> = self
                .subs
                .iter()
                .filter(|entry| predicate(entry.value()))
                .map(|entry| *entry.key())
                .collect();
            let count = ids.len();
            let mut removed_clients = Vec::new();
            for id in ids {
                if let Some((_, sub)) = self.subs.remove(&id) {
                    let _ = sub.tx.try_send(event.clone());
                    drop(sub.tx);
                    removed_clients.extend(self.remove_awareness_for_sub_locked(id));
                }
            }
            (count, removed_clients)
        };
        if !removed_clients.is_empty() {
            self.broadcast(ServerEvent::AwarenessRemove {
                client_ids: removed_clients,
            });
        }
        if count > 0 {
            self.broadcast_presence();
        }
        count
    }

    /// Closes every subscription belonging to one identity (removed member or
    /// banned visitor) and clears its awareness entries.
    pub fn kick_identity(&self, identity_id: &str, event: ServerEvent) -> usize {
        self.kick_where(|sub| sub.user_id == identity_id, event)
    }

    /// Closes subscriptions that relied on a revoked share-link token.
    pub fn kick_share_token(&self, token_hash: &str, event: ServerEvent) -> usize {
        self.kick_where(|sub| sub.share_token.as_deref() == Some(token_hash), event)
    }

    /// Closes subscriptions authenticated with a revoked owner device token.
    pub fn kick_owner_token(&self, token_hash: &str, event: ServerEvent) -> usize {
        self.kick_where(
            |sub| sub.owner_tokens.iter().any(|hash| hash == token_hash),
            event,
        )
    }

    /// Closes all non-owner subscriptions because their PIN access was revoked.
    pub fn revoke_non_owners(&self) {
        let _ = self.kick_where(|sub| !sub.is_owner, ServerEvent::AccessRevoked);
    }

    /// Sends a final event to every subscriber, closes the room and stops its
    /// persistence worker (without flushing, since this is used on deletion).
    pub fn close_all(&self, event: ServerEvent) {
        let entries: Vec<Subscriber> = {
            let _lifecycle = lock_lifecycle(&self.lifecycle);
            self.dirty.store(false, Ordering::SeqCst);
            self.closed.store(true, Ordering::SeqCst);
            self.notify.notify_one();
            let entries: Vec<Subscriber> = self
                .subs
                .iter()
                .map(|entry| Subscriber {
                    user_id: entry.value().user_id.clone(),
                    is_owner: entry.value().is_owner,
                    can_edit: entry.value().can_edit,
                    share_token: entry.value().share_token.clone(),
                    owner_tokens: entry.value().owner_tokens.clone(),
                    client_id: entry.value().client_id,
                    generation: entry.value().generation,
                    tx: entry.value().tx.clone(),
                })
                .collect();
            self.subs.clear();
            self.awareness.clear();
            entries
        };
        for sub in entries {
            let _ = sub.tx.try_send(event.clone());
        }
    }

    fn is_idle(&self, now: u64, idle_secs: u64) -> bool {
        if !self.subs.is_empty() || self.closed.load(Ordering::SeqCst) {
            return false;
        }
        now.saturating_sub(self.last_activity.load(Ordering::SeqCst)) >= idle_secs
    }

    fn try_begin_evict(&self, now: u64, idle_secs: u64) -> bool {
        let _lifecycle = lock_lifecycle(&self.lifecycle);
        if !self.subs.is_empty()
            || self.closed.load(Ordering::SeqCst)
            || now.saturating_sub(self.last_activity.load(Ordering::SeqCst)) < idle_secs
        {
            return false;
        }
        self.closed.store(true, Ordering::SeqCst);
        true
    }

    fn notify_worker_exit(&self) {
        self.notify.notify_one();
    }

    /// Flushes the latest dirty document state before shutdown/eviction.
    pub async fn flush_pending(self: &Arc<Self>, db: &Db) {
        loop {
            let persist_guard = self.persist_lock.clone().lock_owned().await;
            if !self.dirty.swap(false, Ordering::SeqCst) {
                drop(persist_guard);
                break;
            }
            let version_before = self.version.load(Ordering::SeqCst);
            let room = self.clone();
            let encoded = tokio::task::spawn_blocking(move || {
                let guard = lock_doc(&room.doc);
                crdt::encode_state(&guard)
            })
            .await;
            let state = match encoded {
                Ok(state) => state,
                Err(err) => {
                    tracing::error!(error = %err, "failed to encode document for flush");
                    self.dirty.store(true, Ordering::SeqCst);
                    drop(persist_guard);
                    break;
                }
            };
            let article_id = self.article_id.clone();
            let version_for_save = self.version.clone();
            let saved = db
                .call(move |conn| {
                    if version_for_save.load(Ordering::SeqCst) != version_before {
                        return Ok(());
                    }
                    repo::save_document_state(
                        conn,
                        &article_id,
                        &state,
                        version_before.min(i64::MAX as u64) as i64,
                        repo::now_secs(),
                    )
                    .map_err(ApiError::from)
                })
                .await;
            let version_changed = self.version.load(Ordering::SeqCst) != version_before;
            drop(persist_guard);
            match saved {
                Ok(()) => {
                    if version_changed {
                        self.dirty.store(true, Ordering::SeqCst);
                        continue;
                    }
                    break;
                }
                Err(err) => {
                    tracing::error!(error = %err, "failed to flush Yjs state");
                    self.dirty.store(true, Ordering::SeqCst);
                    break;
                }
            }
        }
    }

    /// Validates a Markdown snapshot against the live room. Callers must hold
    /// `persistence_guard` until the snapshot row is stored so a concurrent
    /// document replacement cannot interleave.
    pub fn prepare_snapshot(
        &self,
        sub_id: Option<u64>,
        expected_generation: Option<u64>,
        client_state_vector: Option<&StateVector>,
    ) -> Result<SnapshotTicket, SnapshotError> {
        let _lifecycle = lock_lifecycle(&self.lifecycle);
        if self.closed.load(Ordering::SeqCst) {
            return Err(SnapshotError::Removed);
        }
        let current_generation = self.generation.load(Ordering::SeqCst);
        if let Some(sub_id) = sub_id {
            let Some(sub) = self.subs.get(&sub_id) else {
                return Err(SnapshotError::Removed);
            };
            if !sub.can_edit {
                return Err(SnapshotError::ReadOnly);
            }
            if sub.generation != current_generation {
                return Err(SnapshotError::Stale);
            }
        } else {
            match expected_generation {
                Some(generation) if generation == current_generation => {}
                _ => return Err(SnapshotError::Stale),
            }
        }
        if let Some(client_sv) = client_state_vector {
            let doc = lock_doc(&self.doc);
            let txn = doc.transact();
            let server_sv = txn.state_vector();
            if !crdt::state_vector_covers(client_sv, &server_sv) {
                return Err(SnapshotError::Superseded);
            }
        }
        self.touch();
        Ok(SnapshotTicket {
            version: self.version.load(Ordering::SeqCst),
            generation: current_generation,
        })
    }
}

#[derive(Default)]
pub struct RoomManager {
    rooms: DashMap<String, Arc<Room>>,
}

impl RoomManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the room for an article, creating and starting it exactly once.
    #[allow(clippy::too_many_arguments)]
    pub fn room_for(
        &self,
        article_id: &str,
        slug: &str,
        doc: Doc,
        generation: u64,
        snapshot_version: i64,
        state_version: i64,
        db: &Db,
    ) -> Arc<Room> {
        match self.rooms.entry(article_id.to_string()) {
            dashmap::mapref::entry::Entry::Occupied(entry) => entry.get().clone(),
            dashmap::mapref::entry::Entry::Vacant(entry) => {
                let room = Arc::new(Room::new(
                    article_id,
                    slug,
                    doc,
                    generation,
                    snapshot_version,
                    state_version,
                ));
                room.spawn_persistence(db.clone());
                entry.insert(room.clone());
                room
            }
        }
    }

    pub fn get(&self, article_id: &str) -> Option<Arc<Room>> {
        self.rooms.get(article_id).map(|room| room.clone())
    }

    /// Closes the room with a final event and removes it from the map.
    pub fn close_article(&self, article_id: &str, event: ServerEvent) {
        if let Some((_, room)) = self.rooms.remove(article_id) {
            room.close_all(event);
        }
    }

    pub fn broadcast(&self, article_id: &str, event: ServerEvent) {
        if let Some(room) = self.get(article_id) {
            room.broadcast(event);
        }
    }

    /// Flushes every room's dirty document state (used during graceful shutdown).
    pub async fn flush_all(&self, db: &Db) {
        let rooms: Vec<Arc<Room>> = self
            .rooms
            .iter()
            .map(|entry| entry.value().clone())
            .collect();
        for room in rooms {
            room.flush_pending(db).await;
        }
    }

    /// Evicts rooms that have been idle without subscribers for `idle_secs`.
    pub async fn sweep_idle(&self, db: &Db, idle_secs: u64) -> usize {
        let now = now_secs();
        let candidates: Vec<(String, Arc<Room>)> = self
            .rooms
            .iter()
            .filter(|entry| entry.value().is_idle(now, idle_secs))
            .map(|entry| (entry.key().clone(), entry.value().clone()))
            .collect();
        let mut evicted = 0;
        for (article_id, room) in candidates {
            if !room.try_begin_evict(now, idle_secs) {
                continue;
            }
            let removed = self
                .rooms
                .remove_if(&article_id, |_, current| Arc::ptr_eq(current, &room))
                .is_some();
            if !removed {
                continue;
            }
            room.flush_pending(db).await;
            room.notify_worker_exit();
            evicted += 1;
        }
        evicted
    }
}

impl AppState {
    /// Returns the live room for an article, loading its Yjs state from SQLite on
    /// first use.
    pub async fn ensure_room(&self, article: &Article) -> ApiResult<Arc<Room>> {
        if let Some(room) = self.rooms.get(&article.id) {
            return Ok(room);
        }
        let article_id = article.id.clone();
        let document = self
            .db
            .call(move |conn| repo::load_document(conn, &article_id))
            .await?;
        let doc = crdt::doc_from_state(&document.state).map_err(|err| {
            tracing::error!(error = %err, article_id = %article.id, "stored Yjs state is corrupted");
            ApiError::internal("document state is corrupted")
        })?;
        let generation = document.generation.max(0) as u64;
        Ok(self.rooms.room_for(
            &article.id,
            &article.slug,
            doc,
            generation,
            document.snapshot_version,
            document.state_version,
            &self.db,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;
    use yrs::{Text, Transact};

    fn sample_update(text: &str) -> Vec<u8> {
        let doc = Doc::new();
        {
            let board = doc.get_or_insert_text("board");
            let mut txn = doc.transact_mut();
            board.insert(&mut txn, 0, text);
        }
        crdt::encode_state(&doc)
    }

    #[tokio::test]
    async fn room_generation_awareness_and_closed_guards() {
        let room = Arc::new(Room::new("article-1", "slug", Doc::new(), 0, 0, 0));
        let (tx, mut rx) = mpsc::channel(8);
        let sub_id = room
            .add_subscriber("u1".into(), false, true, None, Vec::new(), tx)
            .expect("subscriber");
        while rx.try_recv().is_ok() {}

        let generation = room
            .apply_update_from(sub_id, sample_update("hello"))
            .await
            .expect("apply");
        assert_eq!(generation, 0);
        assert!(room.version.load(Ordering::SeqCst) > room.snapshot_version.load(Ordering::SeqCst));
        room.last_snapshot_at.store(0, Ordering::SeqCst);
        room.request_snapshot_if_stale();
        let requested = rx.try_recv().expect("snapshot request");
        assert!(matches!(requested, ServerEvent::SnapshotRequested));
        room.note_snapshot_stored(room.version.load(Ordering::SeqCst));
        assert_eq!(
            room.version.load(Ordering::SeqCst),
            room.snapshot_version.load(Ordering::SeqCst)
        );

        // Awareness payloads are bound to one client id per subscription.
        assert!(matches!(
            room.set_awareness_from(sub_id, 7, "opaque".into(), &[8]),
            Err(AwarenessError::Invalid)
        ));
        assert!(room
            .set_awareness_from(sub_id, 7, "opaque".into(), &[7])
            .is_ok());
        assert!(matches!(
            room.set_awareness_from(sub_id, 8, "opaque".into(), &[8]),
            Err(AwarenessError::ClientMismatch)
        ));

        // A state vector that has not seen the current document is superseded.
        let empty_sv = StateVector::default();
        assert!(matches!(
            room.prepare_snapshot(Some(sub_id), None, Some(&empty_sv)),
            Err(SnapshotError::Superseded)
        ));

        // Replacing the document bumps the generation and rejects old subscribers.
        let new_doc = Doc::new();
        room.install_replaced_doc(new_doc, 1, 2)
            .await
            .expect("replace");
        assert!(matches!(
            room.apply_update_from(sub_id, sample_update("stale")).await,
            Err(ApplyError::Stale)
        ));
        assert!(matches!(
            room.prepare_snapshot(Some(sub_id), None, None),
            Err(SnapshotError::Stale)
        ));

        room.close_all(ServerEvent::ArticleDeleted);
        let (tx2, _rx2) = mpsc::channel(8);
        assert!(room
            .add_subscriber("u2".into(), false, true, None, Vec::new(), tx2)
            .is_none());
    }

    #[tokio::test]
    async fn room_kick_share_token_only_removes_match() {
        let room = Arc::new(Room::new("a", "s", Doc::new(), 0, 0, 0));
        let (tx1, _rx1) = mpsc::channel(8);
        let (tx2, _rx2) = mpsc::channel(8);
        let share_sub = room
            .add_subscriber(
                "viewer".into(),
                false,
                false,
                Some("hash-a".into()),
                Vec::new(),
                tx1,
            )
            .expect("share sub");
        let _member_sub = room
            .add_subscriber("member".into(), false, true, None, Vec::new(), tx2)
            .expect("member sub");
        assert_eq!(
            room.kick_share_token("hash-b", ServerEvent::AccessRevoked),
            0
        );
        assert_eq!(
            room.kick_share_token("hash-a", ServerEvent::AccessRevoked),
            1
        );
        assert!(!room.subs.contains_key(&share_sub));
        assert_eq!(room.online(), 1);
    }
}
