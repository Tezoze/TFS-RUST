## What this changes

<!-- One or two sentences. -->

## Decompile reference

<!-- For gameplay changes: the C++ file and function this matches, e.g. cract.cc TCreature::Go. Write "n/a" otherwise. -->

## Parity scenario

<!-- The scenario added or updated in crates/tfs-rust-parity/scenarios/, or "n/a". -->

## Checklist

- [ ] `cargo fmt --all`
- [ ] `SQLX_OFFLINE=true cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `SQLX_OFFLINE=true cargo test --workspace`
