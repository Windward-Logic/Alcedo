//! Conversation rules for the message list.

use alcedo_core::MessageId;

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
mod tests {
    use super::*;

    #[test]
    fn unstarring_a_conversation_row_unstars_every_starred_message() {
        let conversation = [
            (MessageId(1), false),
            (MessageId(2), true),
            (MessageId(3), true),
        ];
        assert_eq!(
            star_click_targets(MessageId(1), false, &conversation),
            [MessageId(2), MessageId(3)]
        );
    }

    #[test]
    fn starring_a_conversation_row_stars_its_first_message() {
        let conversation = [(MessageId(1), false), (MessageId(2), false)];
        assert_eq!(
            star_click_targets(MessageId(1), true, &conversation),
            [MessageId(1)]
        );
    }

    #[test]
    fn a_reply_or_a_single_message_changes_only_itself() {
        let conversation = [(MessageId(1), true), (MessageId(2), true)];
        assert_eq!(
            star_click_targets(MessageId(2), false, &conversation),
            [MessageId(2)]
        );
        assert_eq!(star_click_targets(MessageId(7), false, &[]), [MessageId(7)]);
    }
}
