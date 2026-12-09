//! Row model for the message list, and the flattening of conversations into rows.

use std::collections::HashSet;

use alcedo_core::{Address, Conversation, Envelope, MessageId, ThreadId};
use chrono::{DateTime, Utc};

/// Row model for the unified inbox list.
#[derive(Clone, Debug)]
pub struct MessageRow {
    pub envelope: Envelope,
    pub thread_id: ThreadId,
    /// 0 = collapsed thread root; 1 = expanded child.
    pub depth: u8,
    /// Latest thread date for roots (column sort); own date for flat rows/children.
    pub sort_date: DateTime<Utc>,
    /// Latest thread size for roots (column sort); own size for flat rows/children.
    pub sort_size: i64,
    pub message_count: u32,
    pub unread_count: u32,
    pub any_flagged: bool,
    pub any_attachments: bool,
    pub member_ids: Vec<MessageId>,
    pub participants: Vec<Address>,
    pub show_expand: bool,
    pub thread_expanded: bool,
    /// Shared subject key for thread column sort (root + children).
    pub sort_subject: String,
}

impl MessageRow {
    pub fn from_envelope(envelope: Envelope) -> Self {
        let id = envelope.id;
        let date = envelope.date;
        let sort_subject = envelope.display_subject();
        Self {
            thread_id: envelope.thread_id,
            depth: 0,
            sort_date: date,
            sort_size: envelope.size_bytes,
            participants: envelope.from.clone(),
            member_ids: vec![id],
            message_count: 1,
            unread_count: u32::from(!envelope.seen),
            any_flagged: envelope.flagged,
            any_attachments: envelope.has_attachments,
            show_expand: false,
            thread_expanded: false,
            sort_subject,
            envelope,
        }
    }

    pub fn from_conversation_member(
        envelope: &Envelope,
        conversation: &Conversation,
        depth: u8,
        sort_date: DateTime<Utc>,
        sort_size: i64,
        show_expand: bool,
        thread_expanded: bool,
    ) -> Self {
        let unread_count = if depth == 0 {
            conversation.unread_count
        } else {
            u32::from(!envelope.seen)
        };
        let any_flagged = if depth == 0 {
            conversation.any_flagged
        } else {
            envelope.flagged
        };
        let any_attachments = if depth == 0 {
            conversation.any_attachments
        } else {
            envelope.has_attachments
        };
        let sort_subject = conversation
            .members
            .first()
            .unwrap_or(&conversation.latest)
            .display_subject();
        Self {
            envelope: envelope.clone(),
            thread_id: conversation.thread_id,
            depth,
            sort_date,
            sort_size,
            message_count: conversation.message_count,
            unread_count,
            any_flagged,
            any_attachments,
            member_ids: conversation.member_ids.clone(),
            participants: conversation.participants.clone(),
            show_expand,
            thread_expanded,
            sort_subject,
        }
    }

    pub fn from_conversation(conversation: &Conversation) -> Self {
        let members = conversation_members_ordered(conversation);
        let root = members.first().expect("conversation has a member");
        Self::from_conversation_member(
            root,
            conversation,
            0,
            conversation.latest.date,
            conversation.latest.size_bytes,
            false,
            false,
        )
    }
}

/// Flatten grouped conversations into list rows (collapsed root + optional children).
pub fn flatten_conversation_rows(
    conversations: &[Conversation],
    expanded: &HashSet<ThreadId>,
) -> Vec<MessageRow> {
    let mut rows = Vec::new();
    for conversation in conversations {
        let members = conversation_members_ordered(conversation);
        if members.is_empty() {
            continue;
        }
        let sort_date = conversation.latest.date;
        let sort_size = conversation.latest.size_bytes;
        let is_expanded = expanded.contains(&conversation.thread_id);
        let show_expand = conversation.message_count > 1;
        rows.push(MessageRow::from_conversation_member(
            &members[0],
            conversation,
            0,
            sort_date,
            sort_size,
            show_expand,
            is_expanded,
        ));
        if is_expanded && members.len() > 1 {
            for child in &members[1..] {
                rows.push(MessageRow::from_conversation_member(
                    child,
                    conversation,
                    1,
                    sort_date,
                    sort_size,
                    false,
                    false,
                ));
            }
        }
    }
    rows
}

pub fn conversation_members_ordered(conversation: &Conversation) -> Vec<Envelope> {
    if !conversation.members.is_empty() {
        return conversation.members.clone();
    }
    vec![conversation.latest.clone()]
}
