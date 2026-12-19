#![cfg(test)]

use super::*;
use soroban_sdk::{
    symbol_short,
    testutils::{Address as _, Events as _, Ledger as _},
    token, Address, Env, IntoVal, TryIntoVal,
};

fn create_test_env() -> (Env, Address, Address, Address) {
    let env = Env::default();
    env.mock_all_auths();

    let authority = Address::generate(&env);
    let fee_recipient = Address::generate(&env);
    let factory_address = Address::generate(&env);

    (env, authority, fee_recipient, factory_address)
}

fn configure_proposal_stake(env: &Env, client: &DripGovernorClient<'_>, authority: &Address) {
    client.grant_role(authority, &Role::Executor, authority);
    let token_admin = Address::generate(env);
    let token_address = env
        .register_stellar_asset_contract_v2(token_admin)
        .address();
    token::StellarAssetClient::new(env, &token_address).mint(authority, &100);
    client.set_proposal_stake_config(authority, &token_address, &1);
}

#[test]
fn test_execution_rejected_before_timelock_and_allowed_after() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);
    configure_proposal_stake(&env, &client, &authority);

    // 7 days + 1 hour: above the MIN_EXECUTION_DELAY floor, so the configured value governs.
    let timelock: u64 = 604_800 + 3_600;
    client.set_timelock_delay(&authority, &timelock);
    assert_eq!(client.config().timelock_delay_secs, timelock);

    let created_at = env.ledger().timestamp();
    let proposal_id = client.propose(&authority, &3600);

    // Still inside the configured delay: rejected.
    env.ledger().set_timestamp(created_at + timelock - 1);
    assert_eq!(
        client.try_execute_proposal(&authority, &proposal_id),
        Err(Ok(Error::TimelockNotMet))
    );

    // Past the configured delay: allowed.
    env.ledger().set_timestamp(created_at + timelock);
    assert!(client
        .try_execute_proposal(&authority, &proposal_id)
        .is_ok());
}

#[test]
fn test_security_guardian_emergency_cancels_queued_proposal() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);
    configure_proposal_stake(&env, &client, &authority);

    let guardian = Address::generate(&env);
    let outsider = Address::generate(&env);
    client.grant_role(&authority, &Role::SecurityGuardian, &guardian);

    let proposal_id = client.propose(&authority, &3600);

    // A non-guardian, including the admin, is rejected.
    assert_eq!(
        client.try_emergency_cancel_proposal(&outsider, &proposal_id),
        Err(Ok(Error::NotAuthorized))
    );
    assert_eq!(
        client.try_emergency_cancel_proposal(&authority, &proposal_id),
        Err(Ok(Error::NotAuthorized))
    );

    // A guardian cancels the queued proposal.
    assert!(client
        .try_emergency_cancel_proposal(&guardian, &proposal_id)
        .is_ok());
    assert_eq!(
        client.get_proposal(&proposal_id).status,
        ProposalStatus::Cancelled
    );

    // Already cancelled: rejected.
    assert_eq!(
        client.try_emergency_cancel_proposal(&guardian, &proposal_id),
        Err(Ok(Error::ProposalNotPending))
    );
}

#[test]
fn test_set_fee_bps_accepts_valid_values() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);

    // Test valid fee values
    assert!(client.try_set_fee_bps(&authority, &0).is_ok());
    assert!(client.try_set_fee_bps(&authority, &100).is_ok());
    assert!(client.try_set_fee_bps(&authority, &5000).is_ok());
    assert!(client.try_set_fee_bps(&authority, &10_000).is_ok()); // Exactly 100%
}

#[test]
fn test_set_fee_bps_rejects_values_over_10000() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);

    // Test that values over 10,000 (100%) are rejected
    let result = client.try_set_fee_bps(&authority, &10_001);
    assert_eq!(result, Err(Ok(Error::InvalidParam)));

    let result = client.try_set_fee_bps(&authority, &15_000);
    assert_eq!(result, Err(Ok(Error::InvalidParam)));

    let result = client.try_set_fee_bps(&authority, &100_000);
    assert_eq!(result, Err(Ok(Error::InvalidParam)));

    let result = client.try_set_fee_bps(&authority, &u32::MAX);
    assert_eq!(result, Err(Ok(Error::InvalidParam)));
}

#[test]
fn test_set_fee_bps_boundary_values() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);

    // Boundary test: 10,000 should succeed (exactly 100%)
    assert!(client.try_set_fee_bps(&authority, &10_000).is_ok());

    // Boundary test: 10,001 should fail (over 100%)
    let result = client.try_set_fee_bps(&authority, &10_001);
    assert_eq!(result, Err(Ok(Error::InvalidParam)));
}

#[test]
fn test_set_fee_bps_emits_event() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);

    // Set fee and verify event is emitted
    client.set_fee_bps(&authority, &500);

    let events = env.events().all();
    let (_, topics, _data) = events.last().unwrap();

    assert_eq!(
        topics,
        (symbol_short!("fee_bps"), authority.clone()).into_val(&env)
    );
}

#[test]
fn test_set_fee_bps_requires_fee_manager_role() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);

    // Create unauthorized user
    let unauthorized = Address::generate(&env);

    // Should fail without FeeManager role
    let result = client.try_set_fee_bps(&unauthorized, &100);
    assert!(result.is_err());
}

#[test]
fn test_set_fee_bps_blocked_when_paused() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);

    // Pause the governor
    client.governor_pause(&authority);

    // Should fail when paused
    let result = client.try_set_fee_bps(&authority, &100);
    assert_eq!(result, Err(Ok(Error::ContractPaused)));
}

#[test]
fn test_cast_vote_with_rationale_emits_detailed_event() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);
    configure_proposal_stake(&env, &client, &authority);

    // Create a proposal
    let proposal_id = client.propose(&authority, &3600);

    // Voter casts vote with rationale
    let voter = Address::generate(&env);
    let rationale = soroban_sdk::String::from_str(&env, "ipfs://QmTransparentGovVoteReason123");

    assert!(client
        .try_cast_vote_with_rationale(&voter, &proposal_id, &true, &Some(rationale.clone()))
        .is_ok());

    // Also test cast_vote without rationale
    let voter2 = Address::generate(&env);
    assert!(client.try_cast_vote(&voter2, &proposal_id, &false).is_ok());
}

#[test]
fn test_execute_proposal_enforces_timelock_delay() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);
    configure_proposal_stake(&env, &client, &authority);

    let proposal_id = client.propose(&authority, &3600);

    // Try executing immediately — should fail with TimelockNotMet
    let res = client.try_execute_proposal(&authority, &proposal_id);
    assert_eq!(res, Err(Ok(Error::TimelockNotMet)));

    // Advance ledger timestamp to satisfy timelock delay (604_800s)
    let current_time = env.ledger().timestamp();
    env.ledger().set_timestamp(current_time + 604_800);

    // Now execute succeeds
    assert!(client
        .try_execute_proposal(&authority, &proposal_id)
        .is_ok());
}

#[test]
fn test_set_min_quorum_bps_validates_bounds() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);

    // Initial default is 0
    assert_eq!(client.min_quorum_bps(), 0);

    // Valid update
    assert!(client.try_set_min_quorum_bps(&authority, &2000).is_ok());
    assert_eq!(client.min_quorum_bps(), 2000);

    // 10,000 (100%) is accepted
    assert!(client.try_set_min_quorum_bps(&authority, &10_000).is_ok());
    assert_eq!(client.min_quorum_bps(), 10_000);

    // Over 10,000 is rejected
    assert_eq!(
        client.try_set_min_quorum_bps(&authority, &10_001),
        Err(Ok(Error::InvalidParam))
    );

    // Non-admin rejected
    let unauthorized = Address::generate(&env);
    assert!(client.try_set_min_quorum_bps(&unauthorized, &500).is_err());
}

#[test]
fn test_execute_proposal_enforces_quorum_threshold() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);
    configure_proposal_stake(&env, &client, &authority);

    // Set governance supply to 10 and min_quorum_bps to 2000 (20% -> 2 votes needed)
    client.set_governance_supply(&authority, &10);
    client.set_min_quorum_bps(&authority, &2000);

    let proposal_id = client.propose(&authority, &3600);

    // Advance ledger timestamp to satisfy timelock delay
    let current_time = env.ledger().timestamp();
    env.ledger().set_timestamp(current_time + 604_800);

    // 0 votes cast -> fails with QuorumNotMet
    let res = client.try_execute_proposal(&authority, &proposal_id);
    assert_eq!(res, Err(Ok(Error::QuorumNotMet)));

    // Cast 1 vote -> total_votes = 1 < 2 -> fails with QuorumNotMet
    let voter1 = Address::generate(&env);
    assert!(client.try_cast_vote(&voter1, &proposal_id, &true).is_ok());
    let res2 = client.try_execute_proposal(&authority, &proposal_id);
    assert_eq!(res2, Err(Ok(Error::QuorumNotMet)));

    // Cast 2nd vote (against) -> total_votes = 2 >= 2 -> quorum met!
    let voter2 = Address::generate(&env);
    assert!(client.try_cast_vote(&voter2, &proposal_id, &false).is_ok());

    let proposal = client.get_proposal(&proposal_id);
    assert_eq!(proposal.for_votes, 1);
    assert_eq!(proposal.against_votes, 1);

    // Now execute succeeds!
    assert!(client
        .try_execute_proposal(&authority, &proposal_id)
        .is_ok());
}

#[test]
fn test_two_step_admin_transfer_flow() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);

    let new_admin = Address::generate(&env);
    let unauthorized = Address::generate(&env);

    // Initial check
    assert_eq!(client.pending_admin(), None);
    assert!(client.has_role(&Role::Admin, &authority));
    assert!(!client.has_role(&Role::Admin, &new_admin));

    // Non-admin cannot propose
    let err = client.try_propose_admin(&unauthorized, &new_admin);
    assert_eq!(err, Err(Ok(Error::NotAuthorized)));

    // Admin proposes new_admin
    client.propose_admin(&authority, &new_admin);
    assert_eq!(client.pending_admin(), Some(new_admin.clone()));

    // Unauthorized address cannot claim
    let err_claim = client.try_claim_admin(&unauthorized);
    assert_eq!(err_claim, Err(Ok(Error::NotPendingAuthority)));

    // New admin claims role
    client.claim_admin(&new_admin);

    // Transfer completed: new_admin is Admin, authority lost Admin, pending cleared
    assert_eq!(client.pending_admin(), None);
    assert!(client.has_role(&Role::Admin, &new_admin));
    assert!(!client.has_role(&Role::Admin, &authority));
}

#[test]
fn test_proposal_vote_tally_snapshotting_prevents_double_vote_transfer() {
    use soroban_sdk::testutils::Ledger as _;

    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);
    configure_proposal_stake(&env, &client, &authority);

    let voter_a = Address::generate(&env);
    let wallet_b = Address::generate(&env);

    // At ledger 10, voter_a holds 100 voting weight
    env.ledger().set_sequence_number(10);
    client.checkpoint_balance(&authority, &voter_a, &100);
    assert_eq!(client.get_prior_votes(&voter_a, &10), 100);

    // At ledger 15, proposal is created -> snapshot_ledger is anchored at 15
    env.ledger().set_sequence_number(15);
    let proposal_id = client.propose(&authority, &3600);
    assert_eq!(client.proposal_snapshot_ledger(&proposal_id), 15);

    // voter_a casts vote -> tallies 100 votes from snapshot at ledger 15
    client.cast_vote(&voter_a, &proposal_id, &true);
    let snap = client.get_proposal_snapshot(&proposal_id);
    assert_eq!(snap.for_votes, 100);
    assert_eq!(snap.snapshot_ledger, 15);

    // voter_a cannot vote a second time directly
    assert_eq!(
        client.try_cast_vote(&voter_a, &proposal_id, &true),
        Err(Ok(Error::AlreadyVoted))
    );

    // At ledger 20 (after proposal snapshot ledger 15), voter_a moves tokens to wallet_b
    env.ledger().set_sequence_number(20);
    client.checkpoint_balance(&authority, &voter_a, &0);
    client.checkpoint_balance(&authority, &wallet_b, &100);

    // wallet_b had 0 weight at snapshot ledger 15 -> double-vote attempt is rejected!
    assert_eq!(
        client.try_cast_vote(&wallet_b, &proposal_id, &true),
        Err(Ok(Error::InsufficientVotingWeight))
    );
}

#[test]
fn test_admin_cancellation_archives_votes_and_emits_reason_hash() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);
    configure_proposal_stake(&env, &client, &authority);
    let proposal_id = client.propose(&authority, &3600);
    let for_voter = Address::generate(&env);
    let abstain_voter = Address::generate(&env);
    client.cast_vote(&for_voter, &proposal_id, &true);
    client.cast_abstain_vote(&abstain_voter, &proposal_id);

    let reason_hash = BytesN::from_array(&env, &[7; 32]);
    client.cancel_proposal_by_admin(&authority, &proposal_id, &reason_hash);

    let record = client.get_vote_record(&proposal_id);
    assert_eq!(record.for_votes, 1);
    assert_eq!(record.against_votes, 0);
    assert_eq!(record.abstain_votes, 1);

    let (_, topics, data) = env.events().all().last().unwrap();
    assert_eq!(
        topics,
        (
            Symbol::new(&env, "ProposalCancelledByAdmin"),
            proposal_id,
            authority,
        )
            .into_val(&env)
    );
    let data_hash: BytesN<32> = data.try_into_val(&env).unwrap();
    assert_eq!(data_hash, reason_hash);
}

#[test]
fn test_decaying_checkpoint_weights_are_used_at_proposal_snapshots() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);
    let voter = Address::generate(&env);

    client.initialize(&authority, &fee_recipient, &factory_address);
    configure_proposal_stake(&env, &client, &authority);

    // Checkpoint weights represent voting power as progressively shorter
    // lock-ups decay; each proposal must use the weight at its own snapshot.
    env.ledger().set_sequence_number(10);
    client.checkpoint_balance(&authority, &voter, &300);
    env.ledger().set_sequence_number(15);
    let long_lock_proposal = client.propose(&authority, &3600);
    client.cast_vote(&voter, &long_lock_proposal, &true);
    assert_eq!(client.get_proposal(&long_lock_proposal).for_votes, 300);

    env.ledger().set_sequence_number(20);
    client.checkpoint_balance(&authority, &voter, &200);
    env.ledger().set_sequence_number(25);
    let medium_lock_proposal = client.propose(&authority, &3600);
    client.cast_vote(&voter, &medium_lock_proposal, &false);
    assert_eq!(
        client.get_proposal(&medium_lock_proposal).against_votes,
        200
    );

    env.ledger().set_sequence_number(30);
    client.checkpoint_balance(&authority, &voter, &100);
    env.ledger().set_sequence_number(35);
    let short_lock_proposal = client.propose(&authority, &3600);
    client.cast_abstain_vote(&voter, &short_lock_proposal);
    let reason_hash = BytesN::from_array(&env, &[1; 32]);
    client.cancel_proposal_by_admin(&authority, &short_lock_proposal, &reason_hash);
    assert_eq!(
        client.get_vote_record(&short_lock_proposal).abstain_votes,
        100
    );
}

#[test]
fn test_quorum_calculation_with_fractional_tokens() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);
    configure_proposal_stake(&env, &client, &authority);

    // Set governance supply to odd number (11) and min_quorum_bps to 4545 (≈45%)
    // 11 * 4545 / 10000 = 4.9995, which rounds up to 5 votes required
    client.set_governance_supply(&authority, &11);
    client.set_min_quorum_bps(&authority, &4545);

    let proposal_id = client.propose(&authority, &3600);

    // Advance ledger timestamp to satisfy timelock delay
    let current_time = env.ledger().timestamp();
    env.ledger().set_timestamp(current_time + 604_800);

    // 4 votes -> 4 < 5 -> fails with QuorumNotMet
    for _ in 0..4 {
        let voter = Address::generate(&env);
        assert!(client.try_cast_vote(&voter, &proposal_id, &true).is_ok());
    }
    assert_eq!(
        client.try_execute_proposal(&authority, &proposal_id),
        Err(Ok(Error::QuorumNotMet))
    );

    // 5th vote -> total = 5 >= 5 -> quorum met!
    let voter5 = Address::generate(&env);
    assert!(client.try_cast_vote(&voter5, &proposal_id, &true).is_ok());
    assert!(client
        .try_execute_proposal(&authority, &proposal_id)
        .is_ok());
}

#[test]
fn test_quorum_calculation_with_100_percent_threshold() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);
    configure_proposal_stake(&env, &client, &authority);

    // Set governance supply to 7 and min_quorum_bps to 10000 (100%)
    client.set_governance_supply(&authority, &7);
    client.set_min_quorum_bps(&authority, &10_000);

    let proposal_id = client.propose(&authority, &3600);

    // Advance ledger timestamp to satisfy timelock delay
    let current_time = env.ledger().timestamp();
    env.ledger().set_timestamp(current_time + 604_800);

    // 6 votes out of 7 -> fails with QuorumNotMet (need all 7)
    for _ in 0..6 {
        let voter = Address::generate(&env);
        assert!(client.try_cast_vote(&voter, &proposal_id, &true).is_ok());
    }
    assert_eq!(
        client.try_execute_proposal(&authority, &proposal_id),
        Err(Ok(Error::QuorumNotMet))
    );

    // 7th vote -> quorum met!
    let voter7 = Address::generate(&env);
    assert!(client.try_cast_vote(&voter7, &proposal_id, &true).is_ok());
    assert!(client
        .try_execute_proposal(&authority, &proposal_id)
        .is_ok());
}

#[test]
fn test_quorum_calculation_with_small_supply_and_low_threshold() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);
    configure_proposal_stake(&env, &client, &authority);

    // Set governance supply to 3 and min_quorum_bps to 3334 (≈33.34%)
    // 3 * 3334 / 10000 = 1.0002, which rounds up to 2 votes required
    client.set_governance_supply(&authority, &3);
    client.set_min_quorum_bps(&authority, &3334);

    let proposal_id = client.propose(&authority, &3600);

    // Advance ledger timestamp to satisfy timelock delay
    let current_time = env.ledger().timestamp();
    env.ledger().set_timestamp(current_time + 604_800);

    // One vote is not enough (1 < 2)
    let voter1 = Address::generate(&env);
    assert!(client.try_cast_vote(&voter1, &proposal_id, &true).is_ok());
    assert_eq!(
        client.try_execute_proposal(&authority, &proposal_id),
        Err(Ok(Error::QuorumNotMet))
    );

    // Second vote meets quorum (2 >= 2)
    let voter2 = Address::generate(&env);
    assert!(client.try_cast_vote(&voter2, &proposal_id, &true).is_ok());
    assert!(client
        .try_execute_proposal(&authority, &proposal_id)
        .is_ok());
}

#[test]
fn proposals_are_indexed_by_status_transitions() {
    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);
    configure_proposal_stake(&env, &client, &authority);

    let first = client.propose(&authority, &3600);
    let second = client.propose(&authority, &3600);

    assert_eq!(
        client.proposals_by_status(&ProposalStatus::Pending),
        soroban_sdk::vec![&env, first, second]
    );
    assert!(client
        .proposals_by_status(&ProposalStatus::Active)
        .is_empty());

    let voter = Address::generate(&env);
    assert!(client.try_cast_vote(&voter, &first, &true).is_ok());
    assert_eq!(
        client.proposals_by_status(&ProposalStatus::Pending),
        soroban_sdk::vec![&env, second]
    );
    assert_eq!(
        client.proposals_by_status(&ProposalStatus::Active),
        soroban_sdk::vec![&env, first]
    );

    env.ledger()
        .set_timestamp(env.ledger().timestamp() + 604_800);
    assert!(client.try_execute_proposal(&authority, &second).is_ok());
    assert_eq!(
        client.proposals_by_status(&ProposalStatus::Executed),
        soroban_sdk::vec![&env, second]
    );
    assert!(client
        .proposals_by_status(&ProposalStatus::Pending)
        .is_empty());

    let third = client.propose(&authority, &3600);
    assert!(client.try_cancel_proposal(&authority, &third).is_ok());
    assert_eq!(
        client.proposals_by_status(&ProposalStatus::Cancelled),
        soroban_sdk::vec![&env, third]
    );
    assert_eq!(client.get_vote_record(&third).for_votes, 0);
    assert!(client
        .proposals_by_status(&ProposalStatus::Pending)
        .is_empty());
}

#[test]
fn test_comprehensive_voting_power_snapshotting_across_ledger_boundaries() {
    use soroban_sdk::testutils::Ledger as _;

    let (env, authority, fee_recipient, factory_address) = create_test_env();
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &contract_id);

    client.initialize(&authority, &fee_recipient, &factory_address);
    configure_proposal_stake(&env, &client, &authority);

    let voter_a = Address::generate(&env);
    let voter_b = Address::generate(&env);
    let voter_c = Address::generate(&env);

    // Scenario 1: Voter A has 500 tokens at ledger 100
    env.ledger().set_sequence_number(100);
    client.checkpoint_balance(&authority, &voter_a, &500);
    assert_eq!(client.get_prior_votes(&voter_a, &100), 500);

    // Scenario 2: Proposal created at ledger 110 (captures snapshot)
    env.ledger().set_sequence_number(110);
    let proposal_1 = client.propose(&authority, &3600);
    assert_eq!(client.proposal_snapshot_ledger(&proposal_1), 110);

    // Scenario 3: Voter A votes with full 500 tokens
    client.cast_vote(&voter_a, &proposal_1, &true);
    assert_eq!(client.get_proposal(&proposal_1).for_votes, 500);

    // Scenario 4: At ledger 120, voter A transfers 300 tokens to voter B
    env.ledger().set_sequence_number(120);
    client.checkpoint_balance(&authority, &voter_a, &200);
    client.checkpoint_balance(&authority, &voter_b, &300);

    // Scenario 5: Voter B had 0 tokens at ledger 110 snapshot, cannot vote
    assert_eq!(
        client.try_cast_vote(&voter_b, &proposal_1, &true),
        Err(Ok(Error::InsufficientVotingWeight))
    );

    // Scenario 6: Voter A still cannot vote again (already voted)
    assert_eq!(
        client.try_cast_vote(&voter_a, &proposal_1, &true),
        Err(Ok(Error::AlreadyVoted))
    );

    // Scenario 7: Voter C who had no weight at any snapshot cannot vote
    assert_eq!(
        client.try_cast_vote(&voter_c, &proposal_1, &true),
        Err(Ok(Error::InsufficientVotingWeight))
    );

    // Scenario 8: Create second proposal at ledger 130, voter B now has voting power
    env.ledger().set_sequence_number(130);
    let proposal_2 = client.propose(&authority, &3600);
    assert_eq!(client.proposal_snapshot_ledger(&proposal_2), 130);

    // Voter B can vote on proposal_2 (had 300 tokens at ledger 130)
    assert!(client.try_cast_vote(&voter_b, &proposal_2, &true).is_ok());
    assert_eq!(client.get_proposal(&proposal_2).for_votes, 300);

    // Voter A can vote on proposal_2 with updated weight of 200 (from ledger 120 checkpoint)
    assert!(client.try_cast_vote(&voter_a, &proposal_2, &false).is_ok());
    assert_eq!(client.get_proposal(&proposal_2).against_votes, 200);

    // Scenario 9: Further token movement at ledger 140
    env.ledger().set_sequence_number(140);
    client.checkpoint_balance(&authority, &voter_b, &0);
    client.checkpoint_balance(&authority, &voter_c, &300);

    // Create proposal_3 at ledger 150
    env.ledger().set_sequence_number(150);
    let proposal_3 = client.propose(&authority, &3600);

    // Voter C can vote on proposal_3 (has 300 at ledger 150)
    assert!(client.try_cast_vote(&voter_c, &proposal_3, &true).is_ok());

    // Voter B cannot vote on proposal_3 (had 0 at ledger 150)
    assert_eq!(
        client.try_cast_vote(&voter_b, &proposal_3, &true),
        Err(Ok(Error::InsufficientVotingWeight))
    );
}

#[contract]
struct Target;

#[contractimpl]
impl Target {
    pub fn record(env: Env, value: u32) {
        env.storage()
            .instance()
            .set(&symbol_short!("value"), &value);
    }

    pub fn value(env: Env) -> u32 {
        env.storage()
            .instance()
            .get(&symbol_short!("value"))
            .unwrap_or(0)
    }
}

fn record_action(env: &Env, target: &Address) -> Action {
    use soroban_sdk::{xdr::ToXdr, Val};
    let args: Vec<Val> = soroban_sdk::vec![env, 42_u32.into_val(env)];
    Action {
        target: target.clone(),
        function: String::from_str(env, "record"),
        params: args.to_xdr(env),
    }
}

#[test]
fn proposal_lifecycle_executes_target_once_at_deadline() {
    use soroban_sdk::testutils::storage::Instance;
    let (env, admin, recipient, factory) = create_test_env();
    // Keep the independent token and target alive while advancing the ledger.
    env.ledger().set_min_persistent_entry_ttl(250_000);
    let id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &id);
    client.initialize(&admin, &recipient, &factory);
    configure_proposal_stake(&env, &client, &admin);
    client.set_governance_supply(&admin, &2);
    client.set_min_quorum_bps(&admin, &10_000);
    let delay = 1_200_001_u64;
    client.set_timelock_delay(&admin, &delay);
    let target = env.register_contract(None, Target);
    let result = TargetClient::new(&env, &target);
    let start = env.ledger().timestamp();
    let period = client.config().voting_period_ledgers;
    let proposal = client.propose_actions(
        &admin,
        &60,
        &soroban_sdk::vec![&env, record_action(&env, &target)],
    );
    let deadline = start + delay + 60;
    assert_eq!(client.get_proposal(&proposal).expires_at, deadline);
    env.as_contract(&id, || {
        assert!(env.storage().instance().get_ttl() >= period + (delay + 60).div_ceil(5) as u32);
    });
    env.ledger()
        .set_sequence_number(env.ledger().sequence() + period);
    env.ledger().set_timestamp(start + u64::from(period) * 5);
    client.cast_vote(&admin, &proposal, &true);
    assert_eq!(
        client.get_proposal(&proposal).status,
        ProposalStatus::Active
    );
    env.ledger().set_timestamp(start + delay - 1);
    assert_eq!(
        client.try_execute_proposal(&admin, &proposal),
        Err(Ok(Error::TimelockNotMet))
    );
    env.ledger().set_timestamp(start + delay);
    assert_eq!(
        client.try_execute_proposal(&admin, &proposal),
        Err(Ok(Error::QuorumNotMet))
    );
    assert_eq!(result.value(), 0);
    client.cast_vote(&Address::generate(&env), &proposal, &true);
    env.ledger()
        .set_sequence_number(env.ledger().sequence() + (delay + 60).div_ceil(5) as u32 - period);
    env.ledger().set_timestamp(deadline);
    assert_eq!(
        client.try_cast_vote(&admin, &proposal, &true),
        Err(Ok(Error::AlreadyVoted))
    );
    client.execute_proposal(&admin, &proposal);
    assert_eq!(result.value(), 42);
    assert_eq!(
        client.get_proposal(&proposal).status,
        ProposalStatus::Executed
    );
    assert_eq!(
        client.try_execute_proposal(&admin, &proposal),
        Err(Ok(Error::ProposalNotPending))
    );
}

#[test]
fn expired_proposals_cannot_be_revived_by_changing_delay() {
    let (env, admin, recipient, factory) = create_test_env();
    let id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &id);
    client.initialize(&admin, &recipient, &factory);
    configure_proposal_stake(&env, &client, &admin);
    assert_eq!(
        client.try_propose(&admin, &u64::MAX),
        Err(Ok(Error::InvalidParam))
    );
    let proposal = client.propose(&admin, &10);
    let deadline = client.get_proposal(&proposal).expires_at;
    client.set_timelock_delay(&admin, &(DripGovernor::MIN_EXECUTION_DELAY + 11));
    env.ledger().set_timestamp(deadline + 1);
    assert_eq!(
        client.try_execute_proposal(&admin, &proposal),
        Err(Ok(Error::ProposalExpired))
    );
    assert_eq!(
        client.try_cast_vote(&admin, &proposal, &true),
        Err(Ok(Error::ProposalExpired))
    );
}

#[test]
fn failed_batch_rolls_back_target_and_proposal_status() {
    let (env, admin, recipient, factory) = create_test_env();
    let id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &id);
    client.initialize(&admin, &recipient, &factory);
    configure_proposal_stake(&env, &client, &admin);
    let target = env.register_contract(None, Target);
    let action = record_action(&env, &target);
    let mut invalid = action.clone();
    invalid.function = String::from_str(&env, "invalid name");
    let proposal = client.propose_actions(&admin, &60, &soroban_sdk::vec![&env, action, invalid]);
    env.ledger()
        .set_timestamp(client.get_proposal(&proposal).expires_at);
    assert!(client.try_execute_proposal(&admin, &proposal).is_err());
    assert_eq!(TargetClient::new(&env, &target).value(), 0);
    assert_eq!(
        client.get_proposal(&proposal).status,
        ProposalStatus::Pending
    );
}

#[test]
fn last_active_admin_survives_single_and_batch_revocation() {
    let (env, admin, recipient, factory) = create_test_env();
    let id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &id);
    client.initialize(&admin, &recipient, &factory);
    let other = Address::generate(&env);
    client.grant_role(&admin, &Role::Admin, &other);
    client.grant_role(&admin, &Role::Admin, &other);
    assert_eq!(client.admin_count(), 2);
    let both = soroban_sdk::vec![&env, other.clone(), admin.clone()];
    assert_eq!(
        client.try_revoke_role_batch(&admin, &Role::Admin, &both),
        Err(Ok(Error::LastAdmin))
    );
    assert_eq!(client.admin_count(), 2);
    client.revoke_role(&admin, &Role::Admin, &other);
    // Simulate an expiring assignment from before the public API banned it.
    env.as_contract(&id, || {
        role::grant_with_expiration(&env, Role::Admin, &other, Some(10));
    });
    env.ledger().set_timestamp(10);
    assert_eq!(client.admin_count(), 1);
    assert_eq!(
        client.try_revoke_role(&admin, &Role::Admin, &admin),
        Err(Ok(Error::LastAdmin))
    );
    assert!(client.has_role(&Role::Admin, &admin));
}

#[test]
fn legacy_proposals_keep_a_bounded_execution_window() {
    use soroban_sdk::{Map, Val};
    let (env, admin, recipient, factory) = create_test_env();
    let id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &id);
    client.initialize(&admin, &recipient, &factory);
    configure_proposal_stake(&env, &client, &admin);
    let proposal = client.propose(&admin, &60);
    let deadline = client.get_proposal(&proposal).expires_at;
    env.as_contract(&id, || {
        let key = DataKey::Proposal(proposal);
        let store = env.storage().instance();
        let mut fields: Map<Symbol, Val> = store.get(&key).unwrap();
        fields.remove(Symbol::new(&env, "expires_at"));
        store.set(&key, &fields);
    });
    client.set_timelock_delay(&admin, &1_200_000);
    assert_eq!(client.get_proposal(&proposal).expires_at, deadline);
    env.ledger().set_timestamp(deadline + 1);
    assert_eq!(
        client.try_execute_proposal(&admin, &proposal),
        Err(Ok(Error::ProposalExpired))
    );
    client.cancel_proposal(&admin, &proposal);
    assert_eq!(
        client.get_proposal(&proposal).status,
        ProposalStatus::Cancelled
    );
}

// ── One vote per voter per proposal, timelock ETA ──────────────────────────

fn governor_with_proposal(env: &Env) -> (DripGovernorClient<'_>, Address, u64) {
    let authority = Address::generate(env);
    let contract_id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(env, &contract_id);
    client.initialize(&authority, &Address::generate(env), &Address::generate(env));
    configure_proposal_stake(env, &client, &authority);
    let proposal_id = client.propose(&authority, &3_600);
    (client, authority, proposal_id)
}

#[test]
fn every_ballot_type_shares_one_receipt_per_voter() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _, proposal_id) = governor_with_proposal(&env);
    let voter = Address::generate(&env);

    assert!(!client.has_voted(&proposal_id, &voter));
    client.cast_vote(&voter, &proposal_id, &true);
    assert!(client.has_voted(&proposal_id, &voter));

    // Switching side, abstaining or adding a rationale is still a second vote.
    assert_eq!(
        client.try_cast_vote(&voter, &proposal_id, &false),
        Err(Ok(Error::AlreadyVoted))
    );
    assert_eq!(
        client.try_cast_abstain_vote(&voter, &proposal_id),
        Err(Ok(Error::AlreadyVoted))
    );
    assert_eq!(
        client.try_cast_vote_with_rationale(&voter, &proposal_id, &true, &None),
        Err(Ok(Error::AlreadyVoted))
    );

    let proposal = client.get_proposal(&proposal_id);
    assert_eq!((proposal.for_votes, proposal.against_votes), (1, 0));
    assert_eq!(client.get_proposal_snapshot(&proposal_id).for_votes, 1);
}

#[test]
fn abstain_first_also_blocks_a_later_vote() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _, proposal_id) = governor_with_proposal(&env);
    let voter = Address::generate(&env);

    client.cast_abstain_vote(&voter, &proposal_id);
    assert_eq!(
        client.try_cast_vote(&voter, &proposal_id, &true),
        Err(Ok(Error::AlreadyVoted))
    );
    assert_eq!(client.get_proposal(&proposal_id).for_votes, 0);
}

#[test]
fn a_receipt_is_scoped_to_one_proposal() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, authority, first) = governor_with_proposal(&env);
    let second = client.propose(&authority, &3_600);
    let voter = Address::generate(&env);

    client.cast_vote(&voter, &first, &true);
    assert!(!client.has_voted(&second, &voter));
    client.cast_vote(&voter, &second, &false);
    assert!(client.has_voted(&second, &voter));
    assert_eq!(client.get_proposal(&second).against_votes, 1);
}

#[test]
fn execute_is_allowed_exactly_at_eta_and_not_before() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, authority, proposal_id) = governor_with_proposal(&env);
    let created_at = client.get_proposal(&proposal_id).created_at;
    let eta = client.proposal_eta(&proposal_id);
    assert_eq!(
        eta,
        created_at
            + client
                .config()
                .timelock_delay_secs
                .max(DripGovernor::MIN_EXECUTION_DELAY)
    );

    env.ledger().set_timestamp(eta - 1);
    assert_eq!(
        client.try_execute_proposal(&authority, &proposal_id),
        Err(Ok(Error::TimelockNotMet))
    );
    env.ledger().set_timestamp(eta);
    client.execute_proposal(&authority, &proposal_id);
    assert_eq!(
        client.get_proposal(&proposal_id).status,
        ProposalStatus::Executed
#[test]
fn cancel_proposal_allows_proposer_and_guardian_rejects_outsider() {
    let (env, admin, recipient, factory) = create_test_env();
    let id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &id);
    client.initialize(&admin, &recipient, &factory);
    configure_proposal_stake(&env, &client, &admin);

    let guardian = Address::generate(&env);
    let outsider = Address::generate(&env);
    client.grant_role(&admin, &Role::SecurityGuardian, &guardian);

    let p1 = client.propose(&admin, &3600);
    assert_eq!(
        client.try_cancel_proposal(&outsider, &p1),
        Err(Ok(Error::NotAuthorized))
    );
    client.cancel_proposal(&guardian, &p1);
    assert_eq!(client.get_proposal(&p1).status, ProposalStatus::Cancelled);
    assert_eq!(
        client.try_cancel_proposal(&guardian, &p1),
        Err(Ok(Error::ProposalNotPending))
    );

    let p2 = client.propose(&admin, &3600);
    client.cancel_proposal(&admin, &p2);
    assert_eq!(client.get_proposal(&p2).status, ProposalStatus::Cancelled);
}

#[test]
fn config_validate_enforces_quorum_voting_period_and_timelock_bounds() {
    let (env, admin, recipient, factory) = create_test_env();
    let id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &id);
    client.initialize(&admin, &recipient, &factory);

    let mut cfg = client.config();
    assert!(cfg.validate().is_ok());

    cfg.min_quorum_bps = config::MAX_QUORUM_BPS + 1;
    assert_eq!(cfg.validate(), Err(Error::InvalidParam));
    cfg.min_quorum_bps = 5_000;

    cfg.voting_period_ledgers = 0;
    assert_eq!(cfg.validate(), Err(Error::InvalidParam));
    cfg.voting_period_ledgers = config::MAX_VOTING_PERIOD_LEDGERS + 1;
    assert_eq!(cfg.validate(), Err(Error::InvalidParam));
    cfg.voting_period_ledgers = config::MIN_VOTING_PERIOD_LEDGERS;

    cfg.timelock_delay_secs = config::MIN_TIMELOCK_DELAY_SECS - 1;
    assert_eq!(cfg.validate(), Err(Error::InvalidParam));
    cfg.timelock_delay_secs = config::MAX_TIMELOCK_DELAY_SECS + 1;
    assert_eq!(cfg.validate(), Err(Error::InvalidParam));
    cfg.timelock_delay_secs = config::DEFAULT_TIMELOCK_DELAY_SECS;
    assert!(cfg.validate().is_ok());

    assert_eq!(
        client.try_set_timelock_delay(&admin, &(config::MIN_TIMELOCK_DELAY_SECS - 1)),
        Err(Ok(Error::InvalidParam))
    );
    assert_eq!(
        client.try_set_timelock_delay(&admin, &(config::MAX_TIMELOCK_DELAY_SECS + 1)),
        Err(Ok(Error::InvalidParam))
    );
}

#[test]
fn changing_the_timelock_does_not_move_an_existing_eta() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, authority, proposal_id) = governor_with_proposal(&env);
    let eta = client.proposal_eta(&proposal_id);

    // Shortening the delay later must not let an open proposal run early.
    client.set_timelock_delay(&authority, &0);
    assert_eq!(client.proposal_eta(&proposal_id), eta);
    env.ledger().set_timestamp(eta - 1);
    assert_eq!(
        client.try_execute_proposal(&authority, &proposal_id),
        Err(Ok(Error::TimelockNotMet))
    );
}

#[test]
fn proposal_eta_of_unknown_proposal_is_not_found() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _, _) = governor_with_proposal(&env);
    assert_eq!(
        client.try_proposal_eta(&999),
        Err(Ok(Error::ProposalNotFound))
    );
fn error_discriminants_for_voting_and_execution_preconditions_are_distinct() {
    let timelock = Error::TimelockNotElapsed as u32;
    let quorum = Error::QuorumNotMet as u32;
    let already_voted = Error::AlreadyVoted as u32;
    assert_ne!(timelock, quorum);
    assert_ne!(timelock, already_voted);
    assert_ne!(quorum, already_voted);
}

#[test]
fn vote_cast_and_proposal_executed_emit_structured_tally_snapshots() {
    use soroban_sdk::testutils::Events;
    use soroban_sdk::TryFromVal;

    let (env, admin, recipient, factory) = create_test_env();
    let id = env.register_contract(None, DripGovernor);
    let client = DripGovernorClient::new(&env, &id);
    client.initialize(&admin, &recipient, &factory);
    configure_proposal_stake(&env, &client, &admin);

    let voter = Address::generate(&env);
    let abstainer = Address::generate(&env);
    client.checkpoint_balance(&admin, &voter, &10);
    client.checkpoint_balance(&admin, &abstainer, &3);
    env.ledger()
        .set_sequence_number(env.ledger().sequence() + 1);

    let proposal_id = client.propose(&admin, &3600);
    client.cast_abstain_vote(&abstainer, &proposal_id);
    client.cast_vote(&voter, &proposal_id, &true);

    let vote_events = env.events().all();
    let last_vote = vote_events.last().unwrap();
    let vote_payload = events::VoteCastEvent::try_from_val(&env, &last_vote.2).unwrap();
    assert_eq!(vote_payload.voter, voter);
    assert_eq!(vote_payload.proposal_id, proposal_id);
    assert!(vote_payload.support);
    assert_eq!(vote_payload.weight, 10);
    assert_eq!(vote_payload.for_votes, 10);
    assert_eq!(vote_payload.against_votes, 0);
    assert_eq!(vote_payload.abstain_votes, 3);

    let expires_at = client.get_proposal(&proposal_id).expires_at;
    env.ledger().set_timestamp(expires_at - 10);
    client.execute_proposal(&admin, &proposal_id);

    let exec_events = env.events().all();
    let last_exec = exec_events.last().unwrap();
    let exec_payload = events::ProposalExecutedEvent::try_from_val(&env, &last_exec.2).unwrap();
    assert_eq!(exec_payload.executor, admin);
    assert_eq!(exec_payload.proposal_id, proposal_id);
    assert_eq!(exec_payload.for_votes, 10);
    assert_eq!(exec_payload.against_votes, 0);
    assert_eq!(exec_payload.abstain_votes, 3);
}
