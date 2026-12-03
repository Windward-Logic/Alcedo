use super::text::inside_url;
use super::*;

#[test]
fn verification_code_in_sentence() {
    let result = extract_verification_code("", "Your verification code is 482193", None);
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "482193".to_string()
        })
    );
}

#[test]
fn subject_plus_body_own_line() {
    let result = extract_verification_code("GitHub verification code", "482193", None);
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "482193".to_string()
        })
    );
}

#[test]
fn code_with_colon() {
    let result = extract_verification_code("", "Your code is: 847291", None);
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "847291".to_string()
        })
    );
}

#[test]
fn html_only_body() {
    let result = extract_verification_code(
        "",
        "",
        Some("<p>Your verification code is <b>123456</b></p>"),
    );
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "123456".to_string()
        })
    );
}

#[test]
fn order_number_rejected() {
    assert!(extract_verification_code("", "Order #482193 shipped", None).is_none());
}

#[test]
fn phone_number_rejected() {
    assert!(extract_verification_code("", "Call 555-1212", None).is_none());
}

#[test]
fn year_rejected() {
    assert!(extract_verification_code("", "See you in 2024", None).is_none());
}

#[test]
fn encode_and_tracking_url_rejected() {
    let body = "The encode step failed https://tracking.example.com?id=123456";
    assert!(extract_verification_code("", body, None).is_none());
}

#[test]
fn nonbreaking_space_before_code_does_not_panic() {
    // Gmail HTML often uses U+00A0 between words. Slicing one byte past it panics.
    let body = "Your verification code is\u{a0}482193";
    let result = extract_verification_code("", body, None);
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "482193".to_string()
        })
    );
}

#[test]
fn url_after_nonbreaking_space_is_still_a_url() {
    let haystack = "See\u{a0}https://tracking.example.com?id=123456";
    let start = haystack.find("123456").unwrap();
    assert!(inside_url(haystack, start));
}

#[test]
fn linkedin_job_alert_tracking_token_rejected() {
    let subject = "Data Scientist role and 1 other job you may be interested in";
    let body = "Your job alert for Artificial Intelligence Engineer \
Manage your job alerts: https://www.linkedin.com/comm/jobs/alerts?trk=eml-email_job_alert_digest_01&eid=l66q7t-mv8fwjcd-72&otpToken=ODE2ZjQxMjhkODYwMzNhN2RmZGExZTZl \
View job: https://www.linkedin.com/comm/jobs/view/4478137018/?otpToken=ODE2ZjQxMjhkODYw";
    assert!(extract_verification_code(subject, body, None).is_none());
}

#[test]
fn otp_word_still_matches() {
    let result = extract_verification_code("", "Your OTP is 482193", None);
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "482193".to_string()
        })
    );
}

#[test]
fn alphanumeric_code() {
    let result = extract_verification_code("", "Your code is A1B2C3", None);
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "A1B2C3".to_string()
        })
    );
}

#[test]
fn date_like_without_lexical() {
    let result = extract_verification_code("Please confirm attendance", "20240115", None);
    assert!(result.is_none());
}

#[test]
fn empty_subject_and_body() {
    assert!(extract_verification_code("", "", None).is_none());
}

#[test]
fn format_code_display_six_digit() {
    assert_eq!(format_code_display("482193"), "482 193");
}

#[test]
fn format_code_display_eight_digit() {
    assert_eq!(format_code_display("12345678"), "1234 5678");
}

#[test]
fn format_code_display_other() {
    assert_eq!(format_code_display("A1B2C3"), "A1B2C3");
}

#[test]
fn spanish_verification_code() {
    let result = extract_verification_code("", "Tu código de verificación es 482193", None);
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "482193".to_string()
        })
    );
}

#[test]
fn cjk_verification_code() {
    let result = extract_verification_code("", "您的验证码是 482193", None);
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "482193".to_string()
        })
    );
}

#[test]
fn microsoft_style_code_after_branding() {
    let branding = "Microsoft account privacy and security notice. ".repeat(8);
    let body = format!("{branding} Your code is 482193");
    let result = extract_verification_code(
        "Your AJM Software Group LLC account verification code",
        &body,
        None,
    );
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "482193".to_string()
        })
    );
}

#[test]
fn greenhouse_security_code_html() {
    let result = extract_verification_code(
        "Security code for your application to Archera",
        "",
        Some(
            "<p>Copy and paste this code into the security code field on your application:</p><h1>EQq1Pmy3</h1><p>After you enter the code, resubmit your application.</p>",
        ),
    );
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "EQq1Pmy3".to_string()
        })
    );
}

#[test]
fn unitedhealth_access_code_plaintext() {
    let result = extract_verification_code(
        "Multifactor authentication access code",
        "To better secure your account with UnitedHealth Group, multifactor authentication is enabled. Please use the following access code to log in to your account. Access Code: +MYK7Ahy3u",
        None,
    );
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "+MYK7Ahy3u".to_string()
        })
    );
}

#[test]
fn unitedhealth_access_code_html() {
    let result = extract_verification_code(
        "Multifactor authentication access code",
        "",
        Some(
            "<p>To better secure your account with UnitedHealth Group, multifactor authentication is enabled. Please use the following access code to log in to your account.</p><p>Access Code:<br /><strong>+MYK7Ahy3u</strong></p>",
        ),
    );
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "+MYK7Ahy3u".to_string()
        })
    );
}

#[test]
fn mixed_code_length_12() {
    let result = extract_verification_code("Security code", "Your code is Abcdef123456", None);
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "Abcdef123456".to_string()
        })
    );
}

#[test]
fn mixed_code_length_13_rejected() {
    assert!(
        extract_verification_code("Security code", "Your code is Abcdefg123456", None).is_none()
    );
}

#[test]
fn plus_on_digits_stays_off_code() {
    let result = extract_verification_code("", "Your verification code is +482193", None);
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "482193".to_string()
        })
    );
    let result = extract_verification_code("", "Your verification code is +15551212", None);
    assert_eq!(
        result,
        Some(VerificationCode {
            code: "15551212".to_string()
        })
    );
}

#[test]
fn format_code_display_greenhouse_and_unitedhealth() {
    assert_eq!(format_code_display("EQq1Pmy3"), "EQq1Pmy3");
    assert_eq!(format_code_display("+MYK7Ahy3u"), "+MYK7Ahy3u");
    assert_eq!(format_code_display("482193"), "482 193");
}

// --- Slack confirmation emails (formats the scored detector missed) ---

const SLACK_BODY_COPY: &str = "Confirm your email address\n\n\
Here’s your confirmation code. You can copy it into the open browser window or click the link below to confirm this email address.\n\n\
7GX-4YG\n\n\
Confirm and Sign In [https://go.slack.com/get-started/enQtMTI3NTc4?e=redacted&i=default]\n\n\
If you didn’t request this email, there’s nothing to worry about — you can safely ignore it.";

const SLACK_BODY_SIGNUP: &str = "Confirm your email address\n\n\
Your confirmation code is below — enter it in the browser window where you’ve started signing up for Slack.\n\n\
WXY-H3V\n\n\
Questions about setting up Slack? Email us at help@slack.com\n\n\
If you didn’t request this email, there’s nothing to worry about — you can safely ignore it.";

fn code_of(subject: &str, text: &str) -> Option<String> {
    extract_verification_code(subject, text, None).map(|v| v.code)
}

#[test]
fn slack_confirmation_code_copy_variant() {
    assert_eq!(
        code_of("Slack confirmation code: 7GX-4YG", SLACK_BODY_COPY).as_deref(),
        Some("7GX4YG")
    );
}

#[test]
fn slack_confirmation_code_signup_variant() {
    assert_eq!(
        code_of("Slack confirmation code: WXY-H3V", SLACK_BODY_SIGNUP).as_deref(),
        Some("WXYH3V")
    );
}

#[test]
fn slack_subject_only_for_notifications() {
    // Notifications pass the subject and a short snippet.
    assert_eq!(
        code_of(
            "Slack confirmation code: Z8D-WHQ",
            "Confirm your email address"
        )
        .as_deref(),
        Some("Z8DWHQ")
    );
}

#[test]
fn slack_body_code_found_without_code_in_subject() {
    assert_eq!(
        code_of("Confirm your email address", SLACK_BODY_COPY).as_deref(),
        Some("7GX4YG")
    );
    assert_eq!(
        code_of("Confirm your email address", SLACK_BODY_SIGNUP).as_deref(),
        Some("WXYH3V")
    );
}

#[test]
fn slack_code_missed_by_scored_detector_alone() {
    let only_scored = VerificationCodeDetectors::empty().with(ScoredKeywordDetector);
    assert!(
        only_scored
            .detect("Slack confirmation code: 7GX-4YG", SLACK_BODY_COPY, None)
            .is_none()
    );
}

// --- Other formats the labelled and own-line detectors add ---

#[test]
fn grouped_digit_codes_copy_without_separator() {
    assert_eq!(
        code_of("", "Your verification code is 123-456").as_deref(),
        Some("123456")
    );
    assert_eq!(
        code_of("", "Your security code: 482 193").as_deref(),
        Some("482193")
    );
}

#[test]
fn labelled_code_survives_phone_and_link_nearby() {
    assert_eq!(
        code_of(
            "",
            "Your verification code is 482193. We will never call your phone to ask for it. https://example.com/help"
        )
        .as_deref(),
        Some("482193")
    );
    assert_eq!(
        code_of("", "In order to sign in, use this code: 482193").as_deref(),
        Some("482193")
    );
}

#[test]
fn subject_names_code_and_body_has_it_far_below() {
    let preamble = "Hi there, thanks for using Example. We are glad to have you. ".repeat(4);
    let body = format!("{preamble}\n\n482193\n\nThis expires soon.");
    assert_eq!(
        code_of("Sign in to Example", &body).as_deref(),
        Some("482193")
    );
}

#[test]
fn own_line_detector_needs_a_single_candidate() {
    let preamble = "Hi there, thanks for using Example. We are glad to have you. ".repeat(4);
    let body = format!("{preamble}\n\n482193\n\n739104\n");
    assert!(code_of("Sign in to Example", &body).is_none());
}

#[test]
fn promo_and_order_codes_stay_rejected() {
    assert!(code_of("Black Friday", "Use promo code SAVE2024X at checkout").is_none());
    assert!(code_of("Your order", "Your order code is 48219311 and ships today").is_none());
    assert!(code_of("Weekly news", "Code: SUMMER25 for 10% off").is_none());
}

// --- Receipt and booking references labelled "confirmation ID / number" ---

/// A bank's "Money Sent with Zelle" receipt, with made-up names and ids. Each
/// id sits on its own line under a "confirmation ID:" label.
const ZELLE_RECEIPT: &str = "You sent $120.00 to Jane Doe with Zelle on 12/01/2026, \
from your checking account ...0000.\n\n\
Recipient token:\n\njane.doe@example.com\n\n\
Bank confirmation ID:\n\n1234509876\n\n\
Zelle confirmation ID:\n\nABCDEFGH12JK\n\n\
Memo:\n\nMonthly rent.\n\n\
If you didn't make this transfer, contact us.";

#[test]
fn transaction_confirmation_id_is_not_a_verification_code() {
    let found = code_of(
        "Money Sent with Zelle from Your Bank Account",
        ZELLE_RECEIPT,
    );
    assert!(found.is_none(), "{found:?}");
    assert!(code_of("Your booking", "Confirmation number:\n\nAB12CD34EF").is_none());
}

#[test]
fn reference_id_is_not_a_code_when_the_subject_says_confirmation() {
    let found = code_of("Zelle payment confirmation", ZELLE_RECEIPT);
    assert!(found.is_none(), "{found:?}");
    let found = code_of(
        "Your booking confirmation",
        "Confirmation number:\n\nAB12CD34EF",
    );
    assert!(found.is_none(), "{found:?}");
}

#[test]
fn reference_label_spacing_and_abbreviations_are_recognised() {
    for body in [
        "Confirmation\u{a0}ID:\n\nAB12CD34EF",
        "Confirmation\nID:\n\nAB12CD34EF",
        "Confirmation  Number:\n\nAB12CD34EF",
        "Confirmation No.:\n\nAB12CD34EF",
        "Confirmation #\n\nAB12CD34EF",
    ] {
        let found = code_of("Your booking", body);
        assert!(found.is_none(), "{body:?} -> {found:?}");
    }
}

#[test]
fn booking_confirmation_number_is_not_a_code() {
    let found = code_of("Your stay", "Confirmation number: 482193\nCheck-in: 3 PM");
    assert!(found.is_none(), "{found:?}");
}

/// Heuristic: a "confirmation number" that expires after minutes or hours is
/// a one-time code, not a receipt reference.
#[test]
fn expiring_confirmation_number_is_a_code() {
    for expiry in ["It expires in 10 minutes.", "It is valid for 1 hour."] {
        let body = format!("Your confirmation number is 482193. {expiry}");
        assert_eq!(code_of("", &body).as_deref(), Some("482193"), "{expiry:?}");
    }
}

#[test]
fn expiry_date_after_a_booking_number_does_not_make_it_a_code() {
    for expiry in [
        "Visa ending 1234, expires 08/27",
        "Card expires August 2027",
        "Voucher valid for 2 nights",
    ] {
        let body = format!("Confirmation number: AB12CD34EF\n{expiry}");
        for subject in ["Your booking", "Your booking confirmation"] {
            let found = code_of(subject, &body);
            assert!(found.is_none(), "{subject:?} {expiry:?} -> {found:?}");
        }
    }
}

#[test]
fn confirmation_number_with_verify_wording_in_the_body_is_a_code() {
    let body = "Confirmation number: 482193\nEnter it to verify your email";
    assert_eq!(code_of("", body).as_deref(), Some("482193"));
}

/// Trade-off of the expiry heuristic: a clock time or a span of days does not
/// mark a one-time code, and a span of hours does, even on a receipt.
#[test]
fn expiry_heuristic_limits() {
    for expiry in ["It expires at 10:45 AM.", "It is valid for 7 days."] {
        let body = format!("Your confirmation number is 482193. {expiry}");
        let found = code_of("", &body);
        assert!(found.is_none(), "{expiry:?} -> {found:?}");
    }
    let receipt = "Confirmation number: AB12CD34EF\nParking valid for 2 hours";
    assert_eq!(
        code_of("Your booking", receipt).as_deref(),
        Some("AB12CD34EF")
    );
}

#[test]
fn generic_code_label_is_not_trusted_because_of_a_reference_label() {
    // Only the labelled detector: the scored one counts "Code:" itself.
    let labelled = VerificationCodeDetectors::empty().with(LabelledCodeDetector);
    let found = labelled.detect("Receipt", "Code:\nAB12CD34\nConfirmation number: 55", None);
    assert!(found.is_none(), "{found:?}");
}

#[test]
fn scored_detector_still_finds_confirmation_code_beside_a_confirmation_id() {
    let only_scored = VerificationCodeDetectors::empty().with(ScoredKeywordDetector);
    let body = "Confirmation ID: 1234509876\n\nYour confirmation code is 482193";
    let found = only_scored.detect("", body, None).map(|c| c.code);
    assert_eq!(found.as_deref(), Some("482193"));
}

// --- Names with a version or size number ("OAuth2", "SHA256") ---

#[test]
fn name_with_a_number_in_prose_is_not_a_code() {
    // A recruiter's job description: "authentication" sits right after OAuth2.
    let job_ad = "Solid understanding of RESTful API design, OAuth2/OIDC\n\
authentication, and enterprise integration patterns.";
    let found = code_of("Direct hire opportunity – Remote", job_ad);
    assert!(found.is_none(), "{found:?}");
    for body in [
        "Please verify the SHA256 checksum before installing.",
        "Basic authentication with Base64 encoded credentials.",
        "Your sign-in data is protected with AES256 encryption.",
        "Tools verify sha256 hashes on every build.",
        "Java17 verification tooling is required.",
    ] {
        let found = code_of("Weekly update", body);
        assert!(found.is_none(), "{body:?} -> {found:?}");
    }
}

/// Trade-off: the scored detector takes a letters-then-digits token only
/// when it stands on its own line. An unlabelled inline one is missed.
#[test]
fn letters_then_digits_code_needs_its_own_line_when_unlabelled() {
    let only_scored = VerificationCodeDetectors::empty().with(ScoredKeywordDetector);
    let own_line = only_scored.detect("", "Use this to verify your account:\n\nABCD12", None);
    assert_eq!(own_line.map(|c| c.code).as_deref(), Some("ABCD12"));
    let inline = only_scored.detect("", "Verify your account with ABCD12 today.", None);
    assert!(inline.is_none(), "{inline:?}");
}

#[test]
fn hyphenated_phone_number_is_not_a_grouped_code() {
    let labelled = VerificationCodeDetectors::empty().with(LabelledCodeDetector);
    let found = labelled.detect("", "Your verification code: 555-123-4567", None);
    assert!(found.is_none(), "{found:?}");
}

// --- Registry behaviour ---

struct Fixed(&'static str, bool, Option<&'static str>);

impl VerificationCodeDetector for Fixed {
    fn name(&self) -> &'static str {
        self.0
    }
    fn is_match(&self, _mail: &MailText) -> bool {
        self.1
    }
    fn extract(&self, _mail: &MailText) -> Option<VerificationCode> {
        self.2.map(|code| VerificationCode {
            code: code.to_string(),
        })
    }
}

#[test]
fn default_order() {
    assert_eq!(
        VerificationCodeDetectors::with_defaults().names(),
        ["labelled", "scored-keyword", "subject-own-line"]
    );
}

#[test]
fn first_matching_detector_wins() {
    let detectors = VerificationCodeDetectors::empty()
        .with(Fixed("skipped", false, Some("000000")))
        .with(Fixed("first", true, Some("111111")))
        .with(Fixed("second", true, Some("222222")));
    assert_eq!(
        detectors.detect("s", "b", None).map(|v| v.code).as_deref(),
        Some("111111")
    );
}

#[test]
fn match_without_code_falls_through() {
    let detectors = VerificationCodeDetectors::empty()
        .with(Fixed("empty", true, None))
        .with(Fixed("next", true, Some("222222")));
    assert_eq!(
        detectors.detect("s", "b", None).map(|v| v.code).as_deref(),
        Some("222222")
    );
}

#[test]
fn custom_detector_can_be_registered() {
    let mut detectors = VerificationCodeDetectors::with_defaults();
    detectors.register(Fixed("custom", true, Some("CUSTOM1")));
    assert_eq!(
        detectors
            .detect("Weekly news", "Nothing to see", None)
            .map(|v| v.code)
            .as_deref(),
        Some("CUSTOM1")
    );
}

#[test]
fn empty_registry_finds_nothing() {
    assert!(
        VerificationCodeDetectors::empty()
            .detect("Your code", "482193", None)
            .is_none()
    );
}
