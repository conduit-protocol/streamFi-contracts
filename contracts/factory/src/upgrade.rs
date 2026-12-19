use soroban_sdk::{Address, BytesN, Env, Vec};

use crate::storage::DataKey;
use crate::{events, Error};

/// One entry in the stream WASM version history (Issue #902).
///
/// Version numbers start at 1 and increase by one per governance-driven change
/// of the stream WASM hash.
#[soroban_sdk::contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WasmVersionInfo {
    /// One-based, monotonically increasing version number.
    pub version_number: u32,
    /// WASM hash that became the stream deployment hash at `deployed_at_ledger`.
    pub wasm_hash: BytesN<32>,
    /// Ledger sequence at which this hash was set. `0` marks a legacy entry
    /// (a factory initialised before version history was recorded) whose
    /// deployment ledger is unknown.
    pub deployed_at_ledger: u32,
}

fn is_zero_hash(env: &Env, hash: &BytesN<32>) -> bool {
    *hash == BytesN::from_array(env, &[0u8; 32])
}

fn load_history(env: &Env) -> Vec<WasmVersionInfo> {
    env.storage()
        .instance()
        .get(&DataKey::WasmVersionHistory)
        .unwrap_or(Vec::new(env))
}

/// Reject zero hashes and hashes already recorded in version history.
pub fn validate_new_wasm_hash(env: &Env, new_wasm_hash: &BytesN<32>) -> Result<(), Error> {
    if is_zero_hash(env, new_wasm_hash) {
        return Err(Error::InvalidWasmHash);
    }
    if load_history(env)
        .iter()
        .any(|entry| entry.wasm_hash == *new_wasm_hash)
    {
        return Err(Error::WasmHashAlreadyRegistered);
    }
    Ok(())
}

/// Records the first stream WASM version when the factory is initialised (Issue #902).
pub fn record_initial_wasm_version(env: &Env, wasm_hash: &BytesN<32>) {
    let mut history: Vec<WasmVersionInfo> = Vec::new(env);
    history.push_back(WasmVersionInfo {
        version_number: 1,
        wasm_hash: wasm_hash.clone(),
        deployed_at_ledger: env.ledger().sequence(),
    });
    env.storage()
        .instance()
        .set(&DataKey::WasmVersionHistory, &history);
}

/// Records a governance-driven change of the stream WASM hash (Issue #902).
///
/// Appends the new hash with the current ledger, then publishes one deprecation
/// notice for the version it supersedes. A factory initialised before version
/// history existed has no recorded versions, so the superseded hash is
/// backfilled as version 1 with `deployed_at_ledger = 0` before the new entry is
/// appended.
///
/// Callers must invoke this only when the hash actually changes; re-setting the
/// current hash records nothing. Hashes previously registered are rejected.
pub fn record_wasm_version_change(
    env: &Env,
    old_wasm_hash: &BytesN<32>,
    new_wasm_hash: &BytesN<32>,
) -> Result<(), Error> {
    let mut history = load_history(env);
    if history.is_empty() {
        history.push_back(WasmVersionInfo {
            version_number: 1,
            wasm_hash: old_wasm_hash.clone(),
            deployed_at_ledger: 0,
        });
    }

    if history
        .iter()
        .any(|entry| entry.wasm_hash == *new_wasm_hash)
    {
        return Err(Error::WasmHashAlreadyRegistered);
    }

    let superseded = history.get(history.len() - 1).unwrap();
    let new_version_number = superseded
        .version_number
        .checked_add(1)
        .ok_or(Error::ArithmeticOverflow)?;
    history.push_back(WasmVersionInfo {
        version_number: new_version_number,
        wasm_hash: new_wasm_hash.clone(),
        deployed_at_ledger: env.ledger().sequence(),
    });
    env.storage()
        .instance()
        .set(&DataKey::WasmVersionHistory, &history);

    events::wasm_version_deprecated(
        env,
        superseded.version_number,
        &superseded.wasm_hash,
        new_version_number,
    );
    Ok(())
}

/// Full stream WASM version history, oldest first (Issue #902).
///
/// The last entry matches the hash currently used for deployments. Returns an
/// empty vector only for a factory whose history has never been recorded and
/// that has not had its hash changed since.
pub fn wasm_version_history(env: &Env) -> Vec<WasmVersionInfo> {
    load_history(env)
}

/// Look up a registered WASM hash by its one-based version number.
pub fn get_wasm_hash_by_version(env: &Env, version: u32) -> Option<BytesN<32>> {
    load_history(env)
        .iter()
        .find(|entry| entry.version_number == version)
        .map(|entry| entry.wasm_hash)
}
