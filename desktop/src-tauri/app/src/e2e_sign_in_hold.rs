//! Test-only hold for the demo's browser sign-in, which signs in at once:
//! when a run on mock data names a file in `ALCEDO_E2E_SIGN_IN_HOLD`, a fake
//! sign-in that would sign in waits while that file exists. `e2e/auth-banner.mjs`
//! creates it to keep the banner's sign-in waiting while the add-account
//! dialog starts its own, and deletes it to let both end (`e2e/run-e2e.sh`
//! names it).
//!
//! The module is compiled into debug builds only (`lib.rs`), so a release
//! binary has neither the switch nor the hold. `e2e/check-release.sh` proves
//! that.

use std::path::PathBuf;

/// Set by `e2e/run-e2e.sh`, nowhere else.
const HOLD_ENV: &str = "ALCEDO_E2E_SIGN_IN_HOLD";

/// The file whose presence holds the demo's sign-ins, or `None` when this
/// run is not that check.
pub fn hold_file() -> Option<PathBuf> {
    // Never on the real mail store: the switch works on mock data only.
    std::env::var_os("ALCEDO_MOCK")?;
    Some(PathBuf::from(std::env::var_os(HOLD_ENV)?))
}
