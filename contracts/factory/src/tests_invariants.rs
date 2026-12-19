extern crate std;

use soroban_sdk::testutils::{Address as _, Ledger as _};
use soroban_sdk::token::{Client as TokenClient, StellarAssetClient};
use soroban_sdk::{Address, BytesN, Env};

use crate::storage::{self, Aggregate, DataKey};
use crate::{DripFactory, DripFactoryClient};
use drip_stream::{DripStream, DripStreamClient};
use token_vault::{TokenVault, TokenVaultClient};

fn create_token(env: &Env) -> Address {
    let admin = Address::generate(env);
    env.register_stellar_asset_contract_v2(admin).address()
}

fn mint(env: &Env, token: &Address, to: &Address, amount: i128) {
    StellarAssetClient::new(env, token).mint(to, &amount);
}

fn balance(env: &Env, token: &Address, who: &Address) -> i128 {
    TokenClient::new(env, token).balance(who)
}

fn setup_factory(env: &Env) -> (Address, DripFactoryClient<'static>) {
    let factory_id = env.register_contract(None, DripFactory);
    let factory = DripFactoryClient::new(env, &factory_id);
    factory.initialize(
        &BytesN::from_array(env, &[1u8; 32]),
        &Address::generate(env),
    );
    (factory_id, factory)
}

fn deploy_stream(
    env: &Env,
    sender: &Address,
    recipient: &Address,
    token: &Address,
    rate: i128,
    start: u64,
    duration: u64,
    deposit: i128,
) -> Address {
    let stream_addr = env.register_contract(None, DripStream);
    mint(env, token, &stream_addr, deposit);
    DripStreamClient::new(env, &stream_addr).initialize(
        sender,
        recipient,
        token,
        &rate,
        &start,
        &(start + duration),
        &false,
        &2_592_000,
        &false,
        &None,
    );
    stream_addr
}

fn register_stream(
    env: &Env,
    factory_id: &Address,
    stream_id: u64,
    stream_addr: &Address,
    sender: &Address,
    recipient: &Address,
    token: &Address,
) {
    env.as_contract(factory_id, || {
        let mut aggregate: Aggregate = env
            .storage()
            .instance()
            .get(&DataKey::Aggregate)
            .unwrap_or(Aggregate {
                total_supply: 0,
                active_streams: 0,
            });
        aggregate.total_supply += 1;
        aggregate.active_streams += 1;
        env.storage()
            .instance()
            .set(&DataKey::Aggregate, &aggregate);
        env.storage()
            .instance()
            .set(&DataKey::StreamCount, &(stream_id + 1));
        crate::cache_stream_count(env, stream_id + 1);
        env.storage()
            .persistent()
            .set(&DataKey::StreamLedger(stream_id), &env.ledger().sequence());
        env.storage()
            .persistent()
            .set(&DataKey::StreamAddr(stream_id), stream_addr);
        env.storage()
            .persistent()
            .set(&DataKey::IsKnownStream(stream_addr.clone()), &true);
        storage::increment_active_stream_count(env);
        crate::index::append_sender_index(env, sender, stream_id);
        crate::index::append_recipient_index(env, recipient, stream_id);
        crate::index::append_token_index(env, token, stream_addr);
    });
}

fn create_registered_stream(
    env: &Env,
    factory_id: &Address,
    stream_id: u64,
    sender: &Address,
    recipient: &Address,
    token: &Address,
    rate: i128,
    start: u64,
    duration: u64,
    deposit: i128,
) -> Address {
    let stream_addr = deploy_stream(
        env, sender, recipient, token, rate, start, duration, deposit,
    );
    register_stream(
        env,
        factory_id,
        stream_id,
        &stream_addr,
        sender,
        recipient,
        token,
    );
    stream_addr
}

fn active_count(env: &Env, factory_id: &Address) -> u64 {
    env.as_contract(factory_id, || storage::read_active_stream_count(env))
}

fn assert_vault_balanced(
    env: &Env,
    vault: &TokenVaultClient<'_>,
    vault_addr: &Address,
    token: &Address,
    owner: &Address,
    streams: &[Address],
) {
    let actual = balance(env, token, vault_addr);
    let depositor = vault.get_token_account_balance(&token.clone(), &owner.clone());
    let mut reserves = 0i128;
    for stream in streams.iter() {
        reserves += vault.stream_reserve(&stream.clone(), &token.clone());
    }
    let fees = vault.protocol_fee_balance(&token.clone());
    assert_eq!(actual, depositor + reserves + fees);

    let (solvent_actual, required) = vault.check_solvency(&token.clone());
    assert_eq!(solvent_actual, actual);
    assert!(solvent_actual >= required);
    assert_eq!(required, depositor);
}

#[test]
fn factory_counters_match_stream_states_across_lifecycle() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000_000);
    env.ledger().set_sequence_number(10);

    let (factory_id, factory) = setup_factory(&env);
    let token_a = create_token(&env);
    let token_b = create_token(&env);
    let sender = Address::generate(&env);
    let recipient1 = Address::generate(&env);
    let recipient2 = Address::generate(&env);
    let recipient3 = Address::generate(&env);
    let now = env.ledger().timestamp();

    let stream1 = create_registered_stream(
        &env,
        &factory_id,
        0,
        &sender,
        &recipient1,
        &token_a,
        100,
        now,
        3_600,
        360_000,
    );
    let stream2 = create_registered_stream(
        &env,
        &factory_id,
        1,
        &sender,
        &recipient2,
        &token_b,
        50,
        now,
        3_600,
        180_000,
    );
    let stream3 = create_registered_stream(
        &env,
        &factory_id,
        2,
        &sender,
        &recipient3,
        &token_a,
        75,
        now,
        3_600,
        270_000,
    );

    assert_eq!(factory.stream_count(), 3);
    assert_eq!(factory.aggregate().total_supply, 3);
    assert_eq!(factory.aggregate().active_streams, 3);
    assert_eq!(active_count(&env, &factory_id), 3);

    env.ledger().set_timestamp(now + 1_000);
    let withdrawn = DripStreamClient::new(&env, &stream1).withdraw(&40_000);
    assert_eq!(withdrawn, 40_000);
    assert_eq!(balance(&env, &token_a, &recipient1), 40_000);
    assert_eq!(factory.aggregate().total_supply, 3);
    assert_eq!(factory.aggregate().active_streams, 3);
    assert_eq!(active_count(&env, &factory_id), 3);

    let mut batch = soroban_sdk::Vec::new(&env);
    batch.push_back(stream2.clone());
    factory.cancel_batch_streams(&sender, &batch);
    assert!(DripStreamClient::new(&env, &stream2).info().is_cancelled());
    assert_eq!(factory.aggregate().total_supply, 3);
    assert_eq!(factory.aggregate().active_streams, 2);
    assert_eq!(active_count(&env, &factory_id), 2);

    DripStreamClient::new(&env, &stream3).cancel(&sender);
    factory.record_cancel(&stream3);
    factory.record_cancel(&stream2);

    assert!(!DripStreamClient::new(&env, &stream1).info().is_cancelled());
    assert!(DripStreamClient::new(&env, &stream3).info().is_cancelled());
    assert_eq!(factory.aggregate().total_supply, 3);
    assert_eq!(factory.aggregate().active_streams, 1);
    assert_eq!(active_count(&env, &factory_id), 1);

    let mut actual_active = 0u64;
    let mut actual_total = 0u64;
    for stream in [stream1, stream2, stream3].iter() {
        actual_total += 1;
        if !DripStreamClient::new(&env, stream).info().is_cancelled() {
            actual_active += 1;
        }
    }
    assert_eq!(factory.aggregate().total_supply, actual_total);
    assert_eq!(factory.aggregate().active_streams, actual_active);
    assert_eq!(active_count(&env, &factory_id), actual_active);
}

#[test]
fn vault_accounting_remains_balanced_across_stream_operations() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(2_000_000);
    env.ledger().set_sequence_number(20);

    let (factory_id, factory) = setup_factory(&env);
    let token_a = create_token(&env);
    let token_b = create_token(&env);
    let sender = Address::generate(&env);
    let owner = Address::generate(&env);
    let recipient1 = Address::generate(&env);
    let recipient2 = Address::generate(&env);
    let recipient3 = Address::generate(&env);
    let treasury = Address::generate(&env);
    let now = env.ledger().timestamp();

    let vault_addr = env.register_contract(None, TokenVault);
    let vault = TokenVaultClient::new(&env, &vault_addr);
    vault.initialize(&owner, &token_a, &2_000_000_000);
    vault.approve_token(&owner, &token_b, &true);

    mint(&env, &token_a, &owner, 10_000_000);
    mint(&env, &token_b, &owner, 10_000_000);

    let stream1 = create_registered_stream(
        &env,
        &factory_id,
        0,
        &sender,
        &recipient1,
        &token_a,
        100,
        now,
        3_600,
        360_000,
    );
    let stream2 = create_registered_stream(
        &env,
        &factory_id,
        1,
        &sender,
        &recipient2,
        &token_b,
        50,
        now,
        3_600,
        180_000,
    );
    let stream3 = create_registered_stream(
        &env,
        &factory_id,
        2,
        &sender,
        &recipient3,
        &token_a,
        75,
        now,
        3_600,
        270_000,
    );
    let streams = [stream1.clone(), stream2.clone(), stream3.clone()];

    vault.deposit_token(&owner, &token_a, &1_000_000);
    vault.deposit_token(&owner, &token_b, &500_000);
    assert_vault_balanced(&env, &vault, &vault_addr, &token_a, &owner, &streams);
    assert_vault_balanced(&env, &vault, &vault_addr, &token_b, &owner, &streams);

    for stream in streams.iter() {
        vault.authorize_stream(&owner, stream);
    }
    vault.reserve_for_stream(&stream1, &token_a, &owner, &200_000);
    vault.reserve_for_stream(&stream2, &token_b, &owner, &100_000);
    vault.reserve_for_stream(&stream3, &token_a, &owner, &50_000);
    assert_vault_balanced(&env, &vault, &vault_addr, &token_a, &owner, &streams);
    assert_vault_balanced(&env, &vault, &vault_addr, &token_b, &owner, &streams);

    let before_recipient1 = balance(&env, &token_a, &recipient1);
    vault.stream_withdraw(&stream1, &token_a, &recipient1, &40_000);
    assert_eq!(
        balance(&env, &token_a, &recipient1),
        before_recipient1 + 40_000
    );
    assert_eq!(vault.stream_reserve(&stream1, &token_a), 160_000);
    assert_vault_balanced(&env, &vault, &vault_addr, &token_a, &owner, &streams);

    vault.accrue_protocol_fee(&owner, &token_a, &owner, &12_000);
    vault.claim_protocol_fees(&owner, &token_a, &treasury, &5_000);
    assert_eq!(vault.protocol_fee_balance(&token_a), 7_000);
    assert_eq!(balance(&env, &token_a, &treasury), 5_000);
    assert_vault_balanced(&env, &vault, &vault_addr, &token_a, &owner, &streams);

    env.ledger().set_timestamp(now + 1_000);
    assert_eq!(
        DripStreamClient::new(&env, &stream1).withdraw(&40_000),
        40_000
    );
    let mut batch = soroban_sdk::Vec::new(&env);
    batch.push_back(stream2.clone());
    factory.cancel_batch_streams(&sender, &batch);
    DripStreamClient::new(&env, &stream3).cancel(&sender);
    factory.record_cancel(&stream3);

    assert_eq!(factory.aggregate().total_supply, 3);
    assert_eq!(factory.aggregate().active_streams, 1);
    assert_eq!(active_count(&env, &factory_id), 1);
    assert_vault_balanced(&env, &vault, &vault_addr, &token_a, &owner, &streams);
    assert_vault_balanced(&env, &vault, &vault_addr, &token_b, &owner, &streams);
}
