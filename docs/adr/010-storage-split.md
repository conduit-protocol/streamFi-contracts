# 010 Mutable balances and immutable schedule metadata

Status: accepted (implemented in #942)

## Context

Issue #1047 asked to separate mutable stream balances from immutable schedule metadata in `contracts/stream/src/storage.rs`.

## Decision

The split is already in place:

- `DataKey::Metadata` holds the immutable fields: sender, token and `start_time`.
- `DataKey::State` holds the mutable fields.
- `save()` writes only `State` unless `start_time` changed.
- The legacy `DataKey::Config` key is still read as a fallback, so existing streams need no migration.

## Consequence

`resume()` moves `start_time`, so `Metadata` is rewritten on resume. Any future change that touches `start_time` has the same effect.

Closes #1047
