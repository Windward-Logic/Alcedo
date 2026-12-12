use alcedo_core::{
    Account, AccountId, AuthMethod, IdentityId, OAuthProvider, SmtpEnvelopePolicy, UiCommand,
};
use uuid::Uuid;

use super::*;

const ACCOUNT: AccountId = AccountId(Uuid::from_u128(7));

fn account(email: &str) -> Account {
    let mut account = crate::mock::MockData::new()
        .accounts
        .into_iter()
        .next()
        .expect("a demo account");
    account.id = ACCOUNT;
    account.email = email.into();
    account
}

fn new_id() -> IdentityId {
    IdentityId(Uuid::from_u128(99))
}

#[test]
fn the_switch_counts_only_once_the_engine_said_the_policy() {
    let mut rows = FromAddressRows::new(&[]);
    rows.set_same_domain(true);
    assert!(!rows.is_changed(), "before the policy is known");
    assert!(rows.commands_for_save(ACCOUNT).is_empty());

    rows.policy_arrived(SmtpEnvelopePolicy::Mailbox);
    assert!(!rows.same_domain(), "the engine's policy is shown");
    rows.set_same_domain(true);
    assert!(rows.is_changed());
    rows.set_same_domain(false);
    assert!(!rows.is_changed(), "back as saved");
}

#[test]
fn catch_all_domains_compare_as_core_reads_them() {
    let mut rows = FromAddressRows::new(&["example.org".into()]);
    assert_eq!(rows.catch_all_text(), "example.org");
    rows.set_catch_all_text(" Example.org , ".into());
    assert!(!rows.is_changed(), "the same domain, written otherwise");
    rows.set_catch_all_text("example.org, mail.example.net".into());
    assert!(rows.is_changed());
}

#[test]
fn save_sends_the_policy_then_the_domains_and_takes_them_as_saved() {
    let mut rows = FromAddressRows::new(&[]);
    rows.policy_arrived(SmtpEnvelopePolicy::Mailbox);
    rows.set_same_domain(true);
    rows.set_catch_all_text("b.example, a.example".into());

    let commands = rows.commands_for_save(ACCOUNT);

    assert_eq!(commands.len(), 2);
    assert!(matches!(
        commands[0],
        UiCommand::SetSmtpEnvelopePolicy {
            account: ACCOUNT,
            same_domain_identity: true
        }
    ));
    match &commands[1] {
        UiCommand::SetCatchAllDomains { account, domains } => {
            assert_eq!(*account, ACCOUNT);
            assert_eq!(domains, &parse_catch_all_domains("b.example, a.example"));
        }
        other => panic!("expected the domains, got {other:?}"),
    }
    assert!(!rows.is_changed(), "sent counts as saved");
    assert!(rows.commands_for_save(ACCOUNT).is_empty());
}

#[test]
fn save_sends_only_what_changed() {
    let mut rows = FromAddressRows::new(&["a.example".into()]);
    rows.policy_arrived(SmtpEnvelopePolicy::SameDomainIdentity);
    rows.set_catch_all_text(String::new());
    let commands = rows.commands_for_save(ACCOUNT);
    assert_eq!(commands.len(), 1);
    assert!(
        matches!(&commands[0], UiCommand::SetCatchAllDomains { domains, .. } if domains.is_empty())
    );
}

#[test]
fn the_engines_answers_replace_what_the_rows_show() {
    let mut rows = FromAddressRows::new(&[]);
    rows.set_catch_all_text("typed.example".into());
    rows.domains_arrived(vec!["a.example".into(), "b.example".into()]);
    assert_eq!(rows.catch_all_text(), "a.example, b.example");
    assert!(!rows.is_changed());
    rows.policy_arrived(SmtpEnvelopePolicy::SameDomainIdentity);
    assert!(rows.same_domain());
    assert!(!rows.is_changed());
}

#[test]
fn a_from_address_is_trimmed_and_belongs_to_the_account() {
    let owner = account("carol@yahoo.com");
    let identity =
        identity_from_dialog(&owner, new_id(), "  Carol Work ", " carol.work@yahoo.com ")
            .expect("a good address");
    assert_eq!(identity.id, new_id());
    assert_eq!(identity.account_id, ACCOUNT);
    assert_eq!(identity.display_name, "Carol Work");
    assert_eq!(identity.email, "carol.work@yahoo.com");
}

#[test]
fn a_from_address_is_refused_in_gnomes_words() {
    let owner = account("carol@yahoo.com");
    let refused = |email: &str| identity_from_dialog(&owner, new_id(), "", email).unwrap_err();
    assert_eq!(refused("   "), "Email is required");
    assert_eq!(refused("carol.work"), "Email must contain @");
    assert_eq!(
        refused("Carol@Yahoo.com"),
        "This address is already the account address"
    );
    assert_eq!(refused("@yahoo.com"), "Email is invalid");
    assert_eq!(refused("carol@"), "Email is invalid");
}

#[test]
fn the_groups_words_follow_the_sign_in_method() {
    let google = from_addresses_detail(&AuthMethod::OAuth2 {
        provider: OAuthProvider::Google,
    });
    let microsoft = from_addresses_detail(&AuthMethod::OAuth2 {
        provider: OAuthProvider::Microsoft,
    });
    let password = from_addresses_detail(&AuthMethod::Password);
    assert!(google.contains("Gmail"));
    assert!(microsoft.contains("Outlook"));
    assert!(password.starts_with("Add extra addresses"));
}
