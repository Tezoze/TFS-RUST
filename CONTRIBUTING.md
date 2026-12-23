# Contributing

Thanks for helping. This project has one firm rule: the server must behave like the
original 7.72 server. Please read this page before opening a pull request.

## Ground rules

1. **Match the decompile.** Gameplay changes follow the 7.72 server decompile. Cite
   the C++ file and function you ported in a comment, for example
   `// cract.cc TCreature::Go`. A change that deviates from it needs the maintainer's
   agreement first; open an issue to discuss it.
2. **Mechanics are shared.** Every client version runs the same mechanics. Only the
   network protocol differs, and features of later clients stay behind version checks.
   Do not take numbers from TFS 1.x.
3. **Prove it with a parity scenario.** Every parity fix adds or updates a scenario in
   `crates/tfs-rust-parity/scenarios/` that shows the server now matches the decompile.
4. **Rules in Rust, numbers and choices in `data/`.** Rust knows how a 7.72 rule works; a
   number or a list somebody may want to change is read from a file at the start. A script
   that covers an item, a spell or a rune always goes before the Rust rule, which then does
   nothing or runs when the script returns `false`. Rules of the engine that no server
   changes (paths, beats, spawn squares) stay in Rust.
5. **Small modules.** Put new work in a focused module instead of growing the large
   `game_world*` files, and leave unrelated code alone.
6. **No `unsafe`, no game logic on Tokio tasks.** The workspace forbids `unsafe`. All
   world state is touched only on the game thread.

## Before you push

```bash
cargo fmt --all
SQLX_OFFLINE=true cargo clippy --workspace --all-targets -- -D warnings
SQLX_OFFLINE=true cargo test --workspace
```

CI runs the same commands plus a LuaLS check of `data/`. A pull request is ready when
CI is green.

## Commits and pull requests

- Write each commit subject as one plain-English sentence that says what changed,
  for example "Match the 7.72 diagonal step wait after a floor change."
- Open pull requests against `main` and fill in the template.
- Never commit `config.lua`, `.env`, keys or anything under `reference/`.

## Reporting bugs

Use the issue templates. For a mechanics bug, say what the 7.72 server does and what
this server does, with the client version and steps to reproduce.
