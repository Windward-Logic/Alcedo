//! A view's messages as conversation rows: GNOME's grouping and expand rules
//! (`group_envelopes` and `flatten_conversation_rows`), with whole
//! conversations sorted so that replies stay under their first message.

use std::collections::{HashMap, HashSet};

use alcedo_core::{Address, Envelope, MessageId, ThreadId, group_envelopes};
use chrono::{DateTime, Utc};

use super::order::{Sort, SortLabels, sort_conversations};
use super::row::{MessageRow, flatten_conversation_rows};

/// What the first row of a conversation of two or more shows for all of it.
#[derive(Clone, Debug)]
pub struct ThreadSummary {
    /// The oldest message, whose row stands for the conversation.
    pub root: MessageId,
    /// Every message, oldest first.
    pub members: Vec<MessageId>,
    pub participants: Vec<Address>,
    pub unread_count: u32,
    pub any_flagged: bool,
    pub any_attachments: bool,
    pub latest_date: DateTime<Utc>,
    pub latest_size: i64,
}

impl ThreadSummary {
    fn of(first_row: &MessageRow) -> Self {
        Self {
            root: first_row.envelope.id,
            members: first_row.member_ids.clone(),
            participants: first_row.participants.clone(),
            unread_count: first_row.unread_count,
            any_flagged: first_row.any_flagged,
            any_attachments: first_row.any_attachments,
            latest_date: first_row.sort_date,
            latest_size: first_row.sort_size,
        }
    }

    /// Count again after a member changed (GNOME's `sync_conversation_row`).
    /// `members` are the conversation's messages as they are now.
    pub fn recount<'a>(&mut self, members: impl Iterator<Item = &'a Envelope>) {
        self.unread_count = 0;
        self.any_flagged = false;
        self.any_attachments = false;
        for member in members {
            self.unread_count += u32::from(!member.seen);
            self.any_flagged |= member.flagged;
            self.any_attachments |= member.has_attachments;
        }
    }
}

/// Messages split into the rows on screen and the replies folded away.
#[derive(Debug, Default)]
pub struct GroupedRows {
    /// In screen order: each conversation's first message, followed by its
    /// replies when it is expanded.
    pub rows: Vec<Envelope>,
    /// Replies of collapsed conversations.
    pub hidden: Vec<Envelope>,
    /// By thread; a message alone in its thread has no entry.
    pub threads: HashMap<ThreadId, ThreadSummary>,
}

/// Group `messages` into conversations, sort them and unfold those in
/// `expanded`. O(n log n), plus the square of each expanded conversation's size.
pub fn group_rows(
    messages: Vec<Envelope>,
    expanded: &HashSet<ThreadId>,
    sort: Sort,
    labels: &SortLabels,
) -> GroupedRows {
    let mut conversations = group_envelopes(&messages);
    drop(messages);
    sort_conversations(&mut conversations, sort, labels);
    let mut threads = HashMap::new();
    let rows: Vec<Envelope> = flatten_conversation_rows(&conversations, expanded)
        .into_iter()
        .map(|row| {
            if row.depth == 0 && row.message_count > 1 {
                threads.insert(row.thread_id, ThreadSummary::of(&row));
            }
            row.envelope
        })
        .collect();
    let shown: HashSet<MessageId> = rows.iter().map(|envelope| envelope.id).collect();
    let hidden = conversations
        .into_iter()
        .flat_map(|conversation| conversation.members)
        .filter(|member| !shown.contains(&member.id))
        .collect();
    GroupedRows {
        rows,
        hidden,
        threads,
    }
}

/// The messages a click on a row's star changes to `star`.
///
/// The first row of a conversation shows a star when any of its messages is
/// starred, so a click that unstars it unstars every starred message;
/// otherwise the star could never be cleared from that row. Starring it stars
/// the first message only, as the menu does for a selected row. Any other row
/// changes its own message. `conversation` is the clicked row's conversation
/// with each message's starred state, oldest first, when the row is its first.
pub fn star_click_targets(
    clicked: MessageId,
    star: bool,
    conversation: &[(MessageId, bool)],
) -> Vec<MessageId> {
    if star
        || conversation
            .first()
            .is_none_or(|(first, _)| *first != clicked)
    {
        return vec![clicked];
    }
    let starred: Vec<MessageId> = conversation
        .iter()
        .filter(|(_, is_starred)| *is_starred)
        .map(|(id, _)| *id)
        .collect();
    if starred.is_empty() {
        vec![clicked]
    } else {
        starred
    }
}

#[cfg(test)]
mod tests;
