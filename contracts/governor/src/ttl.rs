//! Instance TTL management for `DripGovernor`.
//!
//! The threshold/extend-to values are protocol-wide policy and live in
//! [`drip_common::ttl`], so every contract renews instance storage on the same
//! schedule. This module only keeps the crate-local `ttl::bump` call sites
//! unchanged — it must not restate the constants (issue #649).

/// Extends the governor's instance storage TTL.
///
/// Re-exported from [`drip_common::ttl::bump_instance`]; kept under the
/// `bump` name because the governor's rbac `on_success` hook is wired to
/// `Some(ttl::bump)` (see `drip_common::rbac::require_role_or_admin`).
pub use drip_common::ttl::bump_instance as bump;

/// Proposals and receipts share the instance TTL. Include voting ledgers
/// directly and round the delay plus execution window up to whole ledgers.
pub fn extend_for_proposal(
    env: &soroban_sdk::Env,
    voting_ledgers: u32,
    lifetime_secs: u64,
) -> Result<(), crate::Error> {
    let required = u64::from(voting_ledgers) + lifetime_secs.div_ceil(5) + 1;
    let max = env.storage().max_ttl();
    if required > u64::from(max) {
        return Err(crate::Error::InvalidParam);
    }
    let target = (required as u32)
        .saturating_add(drip_common::ttl::MIN_TTL_LEDGERS)
        .min(max);
    env.storage().instance().extend_ttl(target, target);
    Ok(())
}
