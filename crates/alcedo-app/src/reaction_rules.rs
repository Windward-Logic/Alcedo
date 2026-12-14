//! The rules for sending an emoji reaction, shared by the GNOME app and the
//! desktop app: why a message cannot be reacted to, who the reaction goes
//! to, and the message itself. Moved from `alcedo-ui/src/mail/reactions.rs`
//! (its text is unchanged); the screens gather the facts and call these.
//!
//! No I/O and no screen types: facts in, an answer out.

use alcedo_core::{
    ComposeDraft, ComposeFormat, Envelope, ReplyFrom, encrypted_reaction_block, format_mailbox,
    reaction_block_reason, reaction_bodies, reaction_from_display_name,
};
use alcedo_i18n::{tr, trs};

/// What a screen knows about the message a reaction would answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReactionFacts {
    pub is_draft: bool,
    /// The message is itself a reaction.
    pub is_reaction: bool,
    pub has_message_id: bool,
    /// The message has an unsubscribe header: a mailing list.
    pub list_has_action: bool,
    /// Distinct addresses in To and Cc.
    pub to_cc_count: usize,
    /// Addresses a reply to everyone would go to.
    pub reply_all_recipient_count: usize,
    /// Reactions the person already sent to it.
    pub own_reaction_count: usize,
    /// The engine has told the screen what the message holds (its OpenPGP
    /// state), so "encrypted" can be known.
    pub is_loaded: bool,
    pub is_encrypted: bool,
}

/// Why a reaction to the message cannot be sent, in the order GNOME checks;
/// the button's tooltip and the send path both ask this, so they never
/// disagree.
pub fn reaction_block(facts: &ReactionFacts) -> Option<&'static str> {
    reaction_block_reason(
        facts.is_draft,
        facts.is_reaction,
        facts.has_message_id,
        facts.list_has_action,
        facts.to_cc_count,
        facts.reply_all_recipient_count,
        facts.own_reaction_count,
    )
    .or({
        if facts.is_loaded {
            None
        } else {
            Some(trs!("Wait until the message finishes loading"))
        }
    })
    .or_else(|| encrypted_reaction_block(facts.is_encrypted))
}

/// Who a reaction goes to and how it is threaded.
#[derive(Clone, Debug)]
pub struct ReactionTarget<'a> {
    pub envelope: &'a Envelope,
    pub account_email: &'a str,
    pub sender_name: &'a str,
    pub account_display_name: &'a str,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    /// The address the reply planner chose to send from.
    pub from: &'a ReplyFrom,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
}

/// The reaction as a message: a plain-text line, the subject of the message
/// it answers, and the emoji marked for the engine.
pub fn build_reaction_draft(target: ReactionTarget<'_>, emoji: String) -> ComposeDraft {
    let ReactionTarget {
        envelope,
        account_email,
        sender_name,
        account_display_name,
        to,
        cc,
        from,
        in_reply_to,
        references,
    } = target;
    let decoded_subject = envelope.display_subject();
    let subject = if decoded_subject.is_empty() {
        tr!("Reaction")
    } else {
        decoded_subject
    };
    let reaction_name = reaction_from_display_name(sender_name, account_display_name);
    let (plain, _, _) = reaction_bodies(&reaction_name, account_email, &emoji);
    let mut draft = ComposeDraft {
        account_id: envelope.account_id,
        to,
        cc,
        bcc: Vec::new(),
        subject,
        body_text: plain,
        format: ComposeFormat::Plain,
        request_mdn: false,
        tracking_pixel_url: None,
        attachments: Vec::new(),
        inlines: Vec::new(),
        collect_outgoing_contacts: false,
        in_reply_to,
        references,
        thread_id: Some(envelope.thread_id),
        approve_contact_email: None,
        sign: false,
        encrypt: false,
        autocrypt_header: None,
        identity_id: None,
        custom_from: None,
        imap_draft: None,
        reaction_emoji: Some(emoji),
    };
    match from {
        ReplyFrom::AccountDefault => {}
        ReplyFrom::Identity(identity) => draft.identity_id = Some(*identity),
        ReplyFrom::Alias(email) => {
            draft.custom_from = Some(format_mailbox(Some(account_display_name), email));
        }
    }
    draft
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcedo_core::{AccountId, IdentityId};

    fn sendable() -> ReactionFacts {
        ReactionFacts {
            has_message_id: true,
            to_cc_count: 1,
            reply_all_recipient_count: 1,
            is_loaded: true,
            ..ReactionFacts::default()
        }
    }

    /// Each reason, and the order they win in when several hold.
    #[test]
    fn a_reaction_is_blocked_for_each_reason_in_order() {
        assert_eq!(reaction_block(&sendable()), None);
        let cases: [(&str, ReactionFacts); 9] = [
            (
                "You can't react to a draft",
                ReactionFacts {
                    is_draft: true,
                    is_reaction: true,
                    ..sendable()
                },
            ),
            (
                "You can't react to a reaction",
                ReactionFacts {
                    is_reaction: true,
                    list_has_action: true,
                    ..sendable()
                },
            ),
            (
                "This message can't be reacted to",
                ReactionFacts {
                    has_message_id: false,
                    ..sendable()
                },
            ),
            (
                "Reactions aren't available on mailing lists",
                ReactionFacts {
                    list_has_action: true,
                    ..sendable()
                },
            ),
            (
                "Too many recipients to react",
                ReactionFacts {
                    to_cc_count: 21,
                    ..sendable()
                },
            ),
            (
                "Nobody to send this reaction to",
                ReactionFacts {
                    reply_all_recipient_count: 0,
                    ..sendable()
                },
            ),
            (
                "You've already sent 20 reactions to this message",
                ReactionFacts {
                    own_reaction_count: 20,
                    ..sendable()
                },
            ),
            (
                "Wait until the message finishes loading",
                ReactionFacts {
                    is_loaded: false,
                    is_encrypted: true,
                    ..sendable()
                },
            ),
            (
                "You can't react to an encrypted message",
                ReactionFacts {
                    is_encrypted: true,
                    ..sendable()
                },
            ),
        ];
        for (reason, facts) in cases {
            assert_eq!(reaction_block(&facts), Some(reason), "{facts:?}");
        }
    }

    fn envelope() -> Envelope {
        let fixture = crate::mock_engine::MockFixture::standard(chrono::Utc::now());
        let mut envelope = fixture.envelopes[0].clone();
        envelope.account_id = AccountId(uuid::Uuid::from_u128(7));
        envelope.subject = "Lunch?".into();
        envelope
    }

    fn target<'a>(envelope: &'a Envelope, from: &'a ReplyFrom) -> ReactionTarget<'a> {
        ReactionTarget {
            envelope,
            account_email: "me@example.com",
            sender_name: "",
            account_display_name: "Me",
            to: vec!["them@example.com".into()],
            cc: Vec::new(),
            from,
            in_reply_to: Some("<a@x>".into()),
            references: Some("<a@x>".into()),
        }
    }

    #[test]
    fn the_draft_is_plain_text_marked_with_its_emoji_and_threaded() {
        let envelope = envelope();
        let draft =
            build_reaction_draft(target(&envelope, &ReplyFrom::AccountDefault), "👍".into());
        assert_eq!(draft.account_id, AccountId(uuid::Uuid::from_u128(7)));
        assert_eq!(draft.reaction_emoji.as_deref(), Some("👍"));
        assert_eq!(draft.subject, "Lunch?");
        assert_eq!(draft.body_text, "Me reacted 👍\n");
        assert_eq!(draft.format, ComposeFormat::Plain);
        assert_eq!(draft.in_reply_to.as_deref(), Some("<a@x>"));
        assert_eq!(draft.thread_id, Some(envelope.thread_id));
        assert!(!draft.sign && !draft.encrypt && draft.identity_id.is_none());
    }

    #[test]
    fn the_draft_goes_out_from_the_identity_or_alias_the_planner_chose() {
        let envelope = envelope();
        let from = ReplyFrom::Identity(IdentityId(uuid::Uuid::from_u128(3)));
        let draft = build_reaction_draft(target(&envelope, &from), "🎉".into());
        assert_eq!(
            draft.identity_id,
            Some(IdentityId(uuid::Uuid::from_u128(3)))
        );
        let from = ReplyFrom::Alias("shop@example.com".into());
        let draft = build_reaction_draft(target(&envelope, &from), "🎉".into());
        assert_eq!(draft.custom_from.as_deref(), Some("Me <shop@example.com>"));
        assert_eq!(draft.identity_id, None);
    }
}
