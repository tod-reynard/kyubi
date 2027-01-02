// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The event cache's store, with the index hearing of every event written to
//! it (D890). Every call goes on to the store underneath as it is; the two
//! that write events are announced to the index before and told to it after.

use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::ruma::events::relation::RelationType;
use matrix_sdk::ruma::{EventId, OwnedEventId, RoomId};
use matrix_sdk_base::cross_process_lock::CrossProcessLockGeneration;
use matrix_sdk_base::event_cache::Gap;
use matrix_sdk_base::event_cache::store::{EventCacheStore, EventCacheStoreError};
use matrix_sdk_base::event_cache::thread::ThreadInfo;
use matrix_sdk_base::linked_chunk::{
    ChunkIdentifier, ChunkIdentifierGenerator, ChunkMetadata, LinkedChunkId, Position, RawChunk,
    Update,
};

use super::Inner;
use super::content::concerns;

/// A store of the event cache that an index follows.
pub struct Watched<S> {
    store: S,
    index: Arc<Inner>,
}

impl<S> Watched<S> {
    pub(super) const fn new(store: S, index: Arc<Inner>) -> Self {
        Self { store, index }
    }
}

impl<S> fmt::Debug for Watched<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Watched").finish_non_exhaustive()
    }
}

/// The events among `updates` that the index has to hear of.
fn written(updates: &[Update<TimelineEvent, Gap>]) -> Vec<TimelineEvent> {
    let mut events = Vec::new();
    for update in updates {
        match update {
            Update::PushItems { items, .. } => {
                events.extend(items.iter().filter(|event| concerns(event)).cloned());
            }
            Update::ReplaceItem { item, .. } => {
                events.extend(Some(item).filter(|event| concerns(event)).cloned());
            }
            // The rest moves events about or lets go of them. What the event
            // cache lets go of, the index keeps.
            Update::NewItemsChunk { .. }
            | Update::NewGapChunk { .. }
            | Update::RemoveChunk(_)
            | Update::RemoveItem { .. }
            | Update::DetachLastItems { .. }
            | Update::StartReattachItems
            | Update::EndReattachItems
            | Update::Clear => {}
        }
    }
    events
}

#[async_trait]
impl<S: EventCacheStore> EventCacheStore for Watched<S> {
    type Error = EventCacheStoreError;

    async fn try_take_leased_lock(
        &self,
        lease_duration_ms: u32,
        key: &str,
        holder: &str,
    ) -> Result<Option<CrossProcessLockGeneration>, Self::Error> {
        self.store
            .try_take_leased_lock(lease_duration_ms, key, holder)
            .await
            .map_err(Into::into)
    }

    async fn handle_linked_chunk_updates(
        &self,
        linked_chunk_id: LinkedChunkId<'_>,
        updates: Vec<Update<TimelineEvent, Gap>>,
    ) -> Result<(), Self::Error> {
        let room = linked_chunk_id.room_id().to_owned();
        let events = written(&updates);
        let write = async {
            let wrote = self
                .store
                .handle_linked_chunk_updates(linked_chunk_id, updates);
            wrote.await.map_err(Into::into)
        };
        self.index.follow(&room, events, write).await
    }

    async fn load_all_chunks(
        &self,
        linked_chunk_id: LinkedChunkId<'_>,
    ) -> Result<Vec<RawChunk<TimelineEvent, Gap>>, Self::Error> {
        self.store
            .load_all_chunks(linked_chunk_id)
            .await
            .map_err(Into::into)
    }

    async fn load_all_chunks_metadata(
        &self,
        linked_chunk_id: LinkedChunkId<'_>,
    ) -> Result<Vec<ChunkMetadata>, Self::Error> {
        self.store
            .load_all_chunks_metadata(linked_chunk_id)
            .await
            .map_err(Into::into)
    }

    async fn load_last_chunk(
        &self,
        linked_chunk_id: LinkedChunkId<'_>,
    ) -> Result<
        (
            Option<RawChunk<TimelineEvent, Gap>>,
            ChunkIdentifierGenerator,
        ),
        Self::Error,
    > {
        self.store
            .load_last_chunk(linked_chunk_id)
            .await
            .map_err(Into::into)
    }

    async fn load_previous_chunk(
        &self,
        linked_chunk_id: LinkedChunkId<'_>,
        before_chunk_identifier: ChunkIdentifier,
    ) -> Result<Option<RawChunk<TimelineEvent, Gap>>, Self::Error> {
        self.store
            .load_previous_chunk(linked_chunk_id, before_chunk_identifier)
            .await
            .map_err(Into::into)
    }

    async fn load_thread_info(
        &self,
        room_id: &RoomId,
        thread_id: &EventId,
        insert_default_if_missing: bool,
    ) -> Result<Option<ThreadInfo>, Self::Error> {
        self.store
            .load_thread_info(room_id, thread_id, insert_default_if_missing)
            .await
            .map_err(Into::into)
    }

    async fn update_thread_info(
        &self,
        room_id: &RoomId,
        thread_id: &EventId,
        thread_info: &ThreadInfo,
    ) -> Result<(), Self::Error> {
        self.store
            .update_thread_info(room_id, thread_id, thread_info)
            .await
            .map_err(Into::into)
    }

    async fn clear_all_events(&self, room_id: Option<&RoomId>) -> Result<(), Self::Error> {
        self.store
            .clear_all_events(room_id)
            .await
            .map_err(Into::into)
    }

    async fn filter_duplicated_events(
        &self,
        linked_chunk_id: LinkedChunkId<'_>,
        events: Vec<OwnedEventId>,
    ) -> Result<Vec<(OwnedEventId, Position)>, Self::Error> {
        self.store
            .filter_duplicated_events(linked_chunk_id, events)
            .await
            .map_err(Into::into)
    }

    async fn find_event(
        &self,
        room_id: &RoomId,
        event_id: &EventId,
    ) -> Result<Option<TimelineEvent>, Self::Error> {
        self.store
            .find_event(room_id, event_id)
            .await
            .map_err(Into::into)
    }

    async fn find_event_relations(
        &self,
        room_id: &RoomId,
        event_id: &EventId,
        filter: Option<&[RelationType]>,
    ) -> Result<Vec<(TimelineEvent, Option<Position>)>, Self::Error> {
        self.store
            .find_event_relations(room_id, event_id, filter)
            .await
            .map_err(Into::into)
    }

    async fn find_events_before_timestamp(
        &self,
        room_id: &RoomId,
        cutoff_ms: u64,
    ) -> Result<Vec<TimelineEvent>, Self::Error> {
        self.store
            .find_events_before_timestamp(room_id, cutoff_ms)
            .await
            .map_err(Into::into)
    }

    async fn find_events_with_state_key_before_timestamp(
        &self,
        room_id: &RoomId,
        state_key: Option<String>,
        cutoff_ms: u64,
    ) -> Result<Vec<TimelineEvent>, Self::Error> {
        self.store
            .find_events_with_state_key_before_timestamp(room_id, state_key, cutoff_ms)
            .await
            .map_err(Into::into)
    }

    async fn get_room_events(
        &self,
        room_id: &RoomId,
        event_type: Option<&str>,
        session_id: Option<&str>,
    ) -> Result<Vec<TimelineEvent>, Self::Error> {
        self.store
            .get_room_events(room_id, event_type, session_id)
            .await
            .map_err(Into::into)
    }

    async fn save_event(&self, room_id: &RoomId, event: TimelineEvent) -> Result<(), Self::Error> {
        let events = Some(&event).filter(|event| concerns(event)).cloned();
        let write = async {
            let wrote = self.store.save_event(room_id, event);
            wrote.await.map_err(Into::into)
        };
        self.index
            .follow(room_id, events.into_iter().collect(), write)
            .await
    }

    async fn close(&self) -> Result<(), Self::Error> {
        self.store.close().await.map_err(Into::into)
    }

    async fn reopen(&self) -> Result<(), Self::Error> {
        self.store.reopen().await.map_err(Into::into)
    }

    async fn optimize(&self) -> Result<(), Self::Error> {
        self.store.optimize().await.map_err(Into::into)
    }

    async fn get_size(&self) -> Result<Option<usize>, Self::Error> {
        self.store.get_size().await.map_err(Into::into)
    }
}
