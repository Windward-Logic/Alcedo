//! Rows Undo has put back before the engine has moved the messages back.
//! Until it has, a list without them is an old one, and the removal it reports
//! is the move out of Trash. Without this, the restored row would drop out and
//! its neighbour would be selected and marked read.

use std::collections::{HashMap, HashSet};

use alcedo_core::{Envelope, MessageId};

#[derive(Debug, Default)]
pub(super) struct Restoring {
    /// Whether the engine has reported the move for each held message.
    held: HashMap<MessageId, bool>,
}

impl Restoring {
    pub fn hold(&mut self, ids: impl IntoIterator<Item = MessageId>) {
        self.held.extend(ids.into_iter().map(|id| (id, false)));
    }

    pub fn release(&mut self, ids: &[MessageId]) {
        for id in ids {
            self.held.remove(id);
        }
    }

    pub fn clear(&mut self) {
        self.held.clear();
    }

    /// Stop holding the messages the engine has reported moving back: the
    /// store has them in their folder again, so anything it lists from now
    /// on shows them where they belong.
    pub fn release_moved(&mut self) {
        self.held.retain(|_, moved| !*moved);
    }

    /// The engine removed `id`. True when that is the expected move back, so
    /// the row must stay.
    pub fn is_move_back(&mut self, id: MessageId) -> bool {
        match self.held.get_mut(&id) {
            Some(moved) if !*moved => {
                *moved = true;
                true
            }
            _ => {
                self.held.remove(&id);
                false
            }
        }
    }

    pub fn ids(&self) -> impl Iterator<Item = MessageId> {
        self.held.keys().copied()
    }

    /// Complete a list from the engine: stop holding the rows it has after the
    /// move, and add those of `shown` it does not have yet.
    pub fn carry_over(&mut self, incoming: &mut Vec<Envelope>, shown: Vec<Envelope>) {
        if self.held.is_empty() {
            return;
        }
        let listed: HashSet<MessageId> = incoming.iter().map(|envelope| envelope.id).collect();
        self.held
            .retain(|id, moved| !(*moved && listed.contains(id)));
        incoming.extend(
            shown
                .into_iter()
                .filter(|e| !listed.contains(&e.id) && self.held.contains_key(&e.id)),
        );
    }
}
