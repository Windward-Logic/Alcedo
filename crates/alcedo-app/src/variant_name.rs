//! The variant name of an enum value, for logs. Engine commands and events can
//! carry passwords or message text, so only the leading name is ever written:
//! the `Debug` output is cut as it is produced and the rest is never stored.

use std::fmt::{Debug, Write as _};

/// `Foo` for `Foo { secret: .. }` or `Foo(..)`.
pub fn variant_name(value: &impl Debug) -> String {
    let mut name = LeadingName::default();
    // The error only means the writer stopped after the name.
    let _ = write!(name, "{value:?}");
    name.0
}

/// A `fmt::Write` that keeps the leading identifier and then refuses more text.
#[derive(Default)]
struct LeadingName(String);

impl std::fmt::Write for LeadingName {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        for c in text.chars() {
            if !c.is_alphanumeric() && c != '_' {
                return Err(std::fmt::Error);
            }
            self.0.push(c);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    #[allow(dead_code)]
    enum Sample {
        Login { password: String },
        Ping,
    }

    #[test]
    fn keeps_only_the_variant_name() {
        let name = variant_name(&Sample::Login {
            password: "hunter2".into(),
        });
        assert_eq!(name, "Login");
        assert_eq!(variant_name(&Sample::Ping), "Ping");
    }
}
