use crate::Error;

/// Minimum quorum threshold in basis points (0%).
pub const MIN_QUORUM_BPS: u32 = 0;

/// Maximum quorum threshold in basis points (10,000 = 100%).
pub const MAX_QUORUM_BPS: u32 = 10_000;

/// Quorum calculations use the maximum possible basis-point denominator.
const BPS_DENOMINATOR: u128 = 10_000;

/// Validate that a quorum threshold is within the allowed basis-point range.
pub fn validate_quorum_bps(min_quorum_bps: u32) -> Result<(), Error> {
    if !(MIN_QUORUM_BPS..=MAX_QUORUM_BPS).contains(&min_quorum_bps) {
        return Err(Error::InvalidParam);
    }
    Ok(())
}

/// Compute the minimum number of votes required to meet quorum.
///
/// The threshold is rounded up so that a non-zero quorum requirement can
/// never be satisfied with fewer votes than the configured basis points.
pub fn quorum_threshold(total_supply: u64, min_quorum_bps: u32) -> u64 {
    let product = (total_supply as u128) * (min_quorum_bps as u128);
    let threshold = (product + (BPS_DENOMINATOR - 1)) / BPS_DENOMINATOR;
    threshold.min(u64::MAX as u128) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_rounds_up_for_fractional_supply() {
        assert_eq!(quorum_threshold(11, 4_545), 5);
        assert_eq!(quorum_threshold(3, 3_334), 2);
        assert_eq!(quorum_threshold(1, 1), 1);
    }

    #[test]
    fn threshold_handles_boundary_supply_values() {
        assert_eq!(quorum_threshold(0, 0), 0);
        assert_eq!(quorum_threshold(0, 10_000), 0);
        assert_eq!(quorum_threshold(7, 10_000), 7);
        assert_eq!(quorum_threshold(u64::MAX, 10_000), u64::MAX);
        assert_eq!(quorum_threshold(u64::MAX, 1), 1_844_674_407_370_956);
    }

    #[test]
    fn threshold_is_exact_at_whole_basis_point_boundaries() {
        assert_eq!(quorum_threshold(10_000, 1), 1);
        assert_eq!(quorum_threshold(20_000, 5_000), 10_000);
        assert_eq!(quorum_threshold(10_000, 0), 0);
    }

    #[test]
    fn quorum_bps_validation_enforces_min_and_max() {
        assert_eq!(validate_quorum_bps(MIN_QUORUM_BPS), Ok(()));
        assert_eq!(validate_quorum_bps(5_000), Ok(()));
        assert_eq!(validate_quorum_bps(MAX_QUORUM_BPS), Ok(()));
        assert_eq!(
            validate_quorum_bps(MAX_QUORUM_BPS + 1),
            Err(Error::InvalidParam)
        );
    }
}
