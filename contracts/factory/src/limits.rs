use soroban_sdk::{contracttype, Address, Env};

use drip_common::is_zero_address;

use crate::storage::DataKey;
use crate::{ttl, Error};

/// Per-token stream creation guardrails configured by the governor.
///
/// A zero `min_duration` disables the lower duration bound. `max_duration`
/// must be positive so open-ended streams cannot bypass the cap.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TokenLimits {
    pub min_deposit: i128,
    pub min_duration: u64,
    pub max_duration: u64,
}

/// Validate configured per-token guardrails before storing them.
pub fn validate_limits(limits: &TokenLimits) -> Result<(), Error> {
    if limits.min_deposit <= 0 {
        return Err(Error::InvalidLimits);
    }
    if limits.max_duration == 0 || limits.min_duration > limits.max_duration {
        return Err(Error::InvalidLimits);
    }
    Ok(())
}

/// Store the guardrails for `token`.
pub fn set_token_limits(
    env: &Env,
    token: &Address,
    limits: &TokenLimits,
) -> Result<(), Error> {
    if is_zero_address(env, token) {
        return Err(Error::InvalidToken);
    }
    validate_limits(limits)?;
    let key = DataKey::TokenLimits(token.clone());
    env.storage().persistent().set(&key, limits);
    env.storage()
        .persistent()
        .extend_ttl(&key, ttl::THRESHOLD, ttl::EXTEND_TO);
    Ok(())
}

/// Read the configured guardrails for `token`, if any.
pub fn get_token_limits(env: &Env, token: &Address) -> Option<TokenLimits> {
    let key = DataKey::TokenLimits(token.clone());
    let limits: Option<TokenLimits> = env.storage().persistent().get(&key);
    if limits.is_some() {
        env.storage()
            .persistent()
            .extend_ttl(&key, ttl::THRESHOLD, ttl::EXTEND_TO);
    }
    limits
}

/// Enforce a token's configured guardrails on a stream creation request.
pub fn validate_stream_limits(
    env: &Env,
    token: &Address,
    deposit: i128,
    start_time: u64,
    end_time: u64,
) -> Result<(), Error> {
    let Some(limits) = get_token_limits(env, token) else {
        return Ok(());
    };

    if deposit < limits.min_deposit {
        return Err(Error::InsufficientDeposit);
    }

    if end_time == 0 {
        return Err(Error::DurationExceedsMax);
    }

    let duration = end_time - start_time;
    if duration < limits.min_duration {
        return Err(Error::DurationTooShort);
    }
    if duration > limits.max_duration {
        return Err(Error::DurationExceedsMax);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DripFactory, DripFactoryClient};
    use soroban_sdk::testutils::Address as _;
    use soroban_sdk::BytesN;

    fn setup(env: &Env) -> (DripFactoryClient<'static>, Address) {
        env.mock_all_auths();
        let contract_id = env.register_contract(None, DripFactory);
        let client = DripFactoryClient::new(env, &contract_id);
        client.initialize(
            &BytesN::from_array(env, &[1u8; 32]),
            &Address::generate(env),
        );
        (client, contract_id)
    }

    #[test]
    fn below_minimum_deposit_is_rejected() {
        let env = Env::default();
        let (client, contract_id) = setup(&env);
        let token = Address::generate(&env);
        client.set_token_limits(&token, &1_000, &600, &7_200);

        let result = env.as_contract(&contract_id, || {
            validate_stream_limits(&env, &token, 999, 1_000, 4_600)
        });
        assert_eq!(result, Err(Error::InsufficientDeposit));
    }

    #[test]
    fn within_bounds_is_accepted() {
        let env = Env::default();
        let (client, contract_id) = setup(&env);
        let token = Address::generate(&env);
        client.set_token_limits(&token, &1_000, &600, &7_200);

        let result = env.as_contract(&contract_id, || {
            validate_stream_limits(&env, &token, 1_000, 1_000, 4_600)
        });
        assert_eq!(result, Ok(()));
        assert_eq!(
            client.token_limits(&token),
            Some(TokenLimits {
                min_deposit: 1_000,
                min_duration: 600,
                max_duration: 7_200,
            })
        );
    }

    #[test]
    fn above_maximum_duration_is_rejected() {
        let env = Env::default();
        let (client, contract_id) = setup(&env);
        let token = Address::generate(&env);
        client.set_token_limits(&token, &1_000, &600, &7_200);

        let result = env.as_contract(&contract_id, || {
            validate_stream_limits(&env, &token, 1_000, 1_000, 8_201)
        });
        assert_eq!(result, Err(Error::DurationExceedsMax));
    }

    #[test]
    fn below_minimum_duration_is_rejected() {
        let env = Env::default();
        let (client, contract_id) = setup(&env);
        let token = Address::generate(&env);
        client.set_token_limits(&token, &1_000, &600, &7_200);

        let result = env.as_contract(&contract_id, || {
            validate_stream_limits(&env, &token, 1_000, 1_000, 1_599)
        });
        assert_eq!(result, Err(Error::DurationTooShort));
    }

    #[test]
    fn open_ended_stream_is_rejected_when_max_duration_is_set() {
        let env = Env::default();
        let (client, contract_id) = setup(&env);
        let token = Address::generate(&env);
        client.set_token_limits(&token, &1_000, &600, &7_200);

        let result = env.as_contract(&contract_id, || {
            validate_stream_limits(&env, &token, 1_000, 1_000, 0)
        });
        assert_eq!(result, Err(Error::DurationExceedsMax));
    }

    #[test]
    fn invalid_limits_are_rejected() {
        let env = Env::default();
        let (client, _) = setup(&env);
        let token = Address::generate(&env);

        assert_eq!(
            client.try_set_token_limits(&token, &0, &600, &7_200),
            Err(Ok(Error::InvalidLimits))
        );
        assert_eq!(
            client.try_set_token_limits(&token, &1_000, &7_201, &7_200),
            Err(Ok(Error::InvalidLimits))
        );
        assert_eq!(
            client.try_set_token_limits(&token, &1_000, &600, &0),
            Err(Ok(Error::InvalidLimits))
        );
        assert_eq!(client.token_limits(&token), None);
    }
}
