use crate::crdt;
use crate::db::Db;
use crate::error::{ApiError, ApiResult};
use crate::models::Article;
use crate::repo;
use crate::state::AppState;
use dashmap::DashMap;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::{mpsc, Notify};
use yrs::Doc;

pub struct Subscriber {
    pub user_id: String,
    pub is_owner: bool,
    pub can_edit: bool,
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
    /// Full Yjs document state, sent only to a newly connected subscriber.
    SyncState {
        update: String,
    },
    /// Incremental Yjs update broadcast after an editor applied local changes.
    DocUpdate {
        update: String,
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
    /// Sent when an owner restores a historical snapshot; clients reload.
    DocReplaced {
        update: String,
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
    Error {
        code: String,
        message: String,
    },
}

fn lock_doc(doc: &Mutex<Doc>) -> MutexGuard<'_, Doc> {
    match doc.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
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
    closed: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl Room {
    fn new(article_id: &str, slug: &str, doc: Doc) -> Self {
        Self {
            article_id: article_id.to_string(),
            slug: slug.to_string(),
            subs: DashMap::new(),
            awareness: DashMap::new(),
            next_sub_id: AtomicU64::new(1),
            doc: Arc::new(Mutex::new(doc)),
            dirty: Arc::new(AtomicBool::new(false)),
            version: Arc::new(AtomicU64::new(0)),
            closed: Arc::new(AtomicBool::new(false)),
            notify: Arc::new(Notify::new()),
        }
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
                    let saved = db
                        .call(move |conn| {
                            if version_for_save.load(Ordering::SeqCst) != version_before {
                                return Ok(());
                            }
                            repo::save_document_state(conn, &article_id, &state, repo::now_secs())
                                .map_err(ApiError::from)
                        })
                        .await;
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
        self.subs.len()
    }

    /// Stops the persistence worker. Used before an article is deleted so the
    /// worker cannot try to write a document row for a deleted article.
    fn stop_persistence_without_flush(&self) {
        self.dirty.store(false, Ordering::SeqCst);
        self.closed.store(true, Ordering::SeqCst);
        self.notify.notify_one();
    }

    pub fn add_subscriber(
        self: &Arc<Self>,
        user_id: String,
        is_owner: bool,
        can_edit: bool,
        tx: mpsc::Sender<ServerEvent>,
    ) -> u64 {
        let sub_id = self.next_sub_id.fetch_add(1, Ordering::Relaxed);
        self.subs.insert(
            sub_id,
            Subscriber {
                user_id,
                is_owner,
                can_edit,
                tx,
            },
        );
        self.broadcast_presence();
        sub_id
    }

    pub fn send_to(&self, sub_id: u64, event: ServerEvent) -> bool {
        match self.subs.get(&sub_id) {
            Some(sub) => sub.tx.try_send(event).is_ok(),
            None => false,
        }
    }

    pub fn broadcast(&self, event: ServerEvent) {
        self.broadcast_except(event, None);
    }

    /// Relays an incremental document update to every subscriber except the
    /// editor that produced it.
    pub fn broadcast_update_except(&self, exclude_sub: u64, update: String) {
        self.broadcast_except(ServerEvent::DocUpdate { update }, Some(exclude_sub));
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
            online: self.subs.len(),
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

    /// Replaces the authoritative in-memory document with a snapshot state and
    /// returns the base64-encoded full state update.
    pub async fn replace_doc_from_state(&self, state: Vec<u8>) -> Result<String, String> {
        let new_doc = crdt::doc_from_state(&state)?;
        let encoded = {
            let mut guard = lock_doc(&self.doc);
            *guard = new_doc;
            crdt::encode_state(&guard)
        };
        self.version.fetch_add(1, Ordering::SeqCst);
        self.dirty.store(false, Ordering::SeqCst);
        Ok(crdt::encode_b64(&encoded))
    }

    pub async fn current_state_b64(&self) -> Result<String, String> {
        let doc = self.doc.clone();
        let bytes = tokio::task::spawn_blocking(move || {
            let guard = lock_doc(&doc);
            crdt::encode_state(&guard)
        })
        .await
        .map_err(|err| format!("encode task failed: {err}"))?;
        Ok(crdt::encode_b64(&bytes))
    }

    /// Sends the initial full document state and all cached awareness states to
    /// one subscriber.
    pub async fn send_initial_state(&self, sub_id: u64) {
        match self.current_state_b64().await {
            Ok(update) => {
                self.send_to(sub_id, ServerEvent::SyncState { update });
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

    /// Applies a Yjs update to the authoritative document and marks it dirty.
    pub async fn apply_update(&self, bytes: Vec<u8>) -> Result<(), String> {
        let doc = self.doc.clone();
        tokio::task::spawn_blocking(move || {
            let guard = lock_doc(&doc);
            crdt::apply_update(&guard, &bytes)
        })
        .await
        .map_err(|err| format!("apply task failed: {err}"))??;
        self.version.fetch_add(1, Ordering::SeqCst);
        self.dirty.store(true, Ordering::SeqCst);
        self.notify.notify_one();
        Ok(())
    }

    /// Caches and relays an awareness update. Returns false if the sender is
    /// unknown or not allowed to edit.
    pub fn set_awareness(&self, sub_id: u64, client_id: u64, update: String) -> bool {
        let Some(sub) = self.subs.get(&sub_id) else {
            return false;
        };
        if !sub.can_edit {
            return false;
        }
        drop(sub);
        self.awareness.insert(
            client_id,
            AwarenessEntry {
                sub_id,
                update: update.clone(),
            },
        );
        self.broadcast_except(ServerEvent::Awareness { client_id, update }, Some(sub_id));
        true
    }

    pub fn remove_subscriber(&self, sub_id: u64) -> bool {
        if self.subs.remove(&sub_id).is_none() {
            return false;
        }
        self.remove_awareness_for_sub(sub_id);
        self.broadcast_presence();
        true
    }

    fn remove_awareness_for_sub(&self, sub_id: u64) {
        let client_ids: Vec<u64> = self
            .awareness
            .iter()
            .filter(|entry| entry.value().sub_id == sub_id)
            .map(|entry| *entry.key())
            .collect();
        for client_id in &client_ids {
            self.awareness.remove(client_id);
        }
        if !client_ids.is_empty() {
            self.broadcast(ServerEvent::AwarenessRemove { client_ids });
        }
    }

    /// Promotes every connection of `user_id` to owner (used when an ownerless
    /// article such as /main is claimed).
    pub fn promote_owner(&self, user_id: &str) {
        for mut sub in self.subs.iter_mut() {
            if sub.user_id == user_id {
                sub.is_owner = true;
                sub.can_edit = true;
            }
        }
    }

    /// Closes every subscription belonging to one identity (removed member or
    /// banned visitor) and clears its awareness entries.
    pub fn kick_identity(&self, identity_id: &str, event: ServerEvent) -> usize {
        let ids: Vec<u64> = self
            .subs
            .iter()
            .filter(|entry| entry.value().user_id == identity_id)
            .map(|entry| *entry.key())
            .collect();
        let mut removed_clients = Vec::new();
        let count = ids.len();
        for id in ids {
            if let Some((_, sub)) = self.subs.remove(&id) {
                let _ = sub.tx.try_send(event.clone());
                drop(sub.tx);
                let client_ids: Vec<u64> = self
                    .awareness
                    .iter()
                    .filter(|entry| entry.value().sub_id == id)
                    .map(|entry| *entry.key())
                    .collect();
                for client_id in client_ids {
                    self.awareness.remove(&client_id);
                    removed_clients.push(client_id);
                }
            }
        }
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

    /// Closes all non-owner subscriptions because their PIN access was revoked.
    pub fn revoke_non_owners(&self) {
        let ids: Vec<u64> = self
            .subs
            .iter()
            .filter(|entry| !entry.value().is_owner)
            .map(|entry| *entry.key())
            .collect();
        let mut removed_clients = Vec::new();
        for id in ids {
            if let Some((_, sub)) = self.subs.remove(&id) {
                let _ = sub.tx.try_send(ServerEvent::AccessRevoked);
                drop(sub.tx);
                let client_ids: Vec<u64> = self
                    .awareness
                    .iter()
                    .filter(|entry| entry.value().sub_id == id)
                    .map(|entry| *entry.key())
                    .collect();
                for client_id in client_ids {
                    self.awareness.remove(&client_id);
                    removed_clients.push(client_id);
                }
            }
        }
        if !removed_clients.is_empty() {
            self.broadcast(ServerEvent::AwarenessRemove {
                client_ids: removed_clients,
            });
        }
        self.broadcast_presence();
    }

    /// Sends a final event to every subscriber, closes the room and stops its
    /// persistence worker (without flushing, since this is used on deletion).
    pub fn close_all(&self, event: ServerEvent) {
        self.stop_persistence_without_flush();
        let entries: Vec<Subscriber> = self
            .subs
            .iter()
            .map(|entry| Subscriber {
                user_id: entry.value().user_id.clone(),
                is_owner: entry.value().is_owner,
                can_edit: entry.value().can_edit,
                tx: entry.value().tx.clone(),
            })
            .collect();
        self.subs.clear();
        self.awareness.clear();
        for sub in entries {
            let _ = sub.tx.try_send(event.clone());
        }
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
    pub fn room_for(&self, article_id: &str, slug: &str, doc: Doc, db: &Db) -> Arc<Room> {
        match self.rooms.entry(article_id.to_string()) {
            dashmap::mapref::entry::Entry::Occupied(entry) => entry.get().clone(),
            dashmap::mapref::entry::Entry::Vacant(entry) => {
                let room = Arc::new(Room::new(article_id, slug, doc));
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
        Ok(self
            .rooms
            .room_for(&article.id, &article.slug, doc, &self.db))
    }
}
