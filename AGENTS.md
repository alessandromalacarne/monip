# AGENTS.md

Monip is a self-hosted, single-user double-entry ledger (Rust/Axum + SQLite API at repo root, SvelteKit 3/Svelte 5 static SPA in `web/`). See `README.md` for setup, environment variables, and API usage.

## Hard Rules

1. **Use fake/dummy data only in code, tests, docs, and examples.** Every wallet name, account name, counterparty, person/merchant name, transaction description, ID, credential, and amount in source files, tests, fixtures, comments, and documentation must be invented placeholder data — never real wallets, real names, real transactions, or real bank data — to prevent leaking personal financial information into git history.
2. **Never commit, log, store, or echo secrets or local databases.** Do not commit `monip.db` or print `MONIP_TOKEN` or `PluggyCredentials.client_secret` (keep the redacted `Debug` impl in `src/pluggy/mod.rs`) — exposing them grants full access to the ledger or upstream bank connection.
3. **Keep Pluggy upstream URLs server-side only.** Read the base URL only from `MONIP_PLUGGY_BASE_URL` in `src/config.rs`, never from client request bodies — otherwise callers can redirect server requests carrying their credentials to arbitrary URLs.
4. **Keep changes minimal and tightly scoped.** Make the smallest useful diff and do not refactor unrelated code, add unrequested features, or create speculative abstractions — smaller diffs reduce risk and stay within CI gates.
5. **Project rules override global preferences.** When a rule in this file conflicts with a global instruction or default habit, follow this file and note the conflict.

## Architecture & Module Map

- **Entry & HTTP wiring:** `src/main.rs` wires `Config`, `SqliteStore`, and optional `PluggySync` into `AppState`; `src/lib.rs` exports modules; `src/api.rs` builds the Axum router, `ApiJson<T>` extractor, `/health`, `/api/features`, and SPA fallback (`web/dist/index.html` when present).
- **Domain & store traits:** `src/account.rs`, `src/category.rs`, `src/transaction.rs`, and `src/dashboard.rs` hold domain types, validation, HTTP routers, and `async_trait` store traits (`AccountStore`, `CategoryStore`, `TransactionStore`). `src/validation.rs` provides `normalize_name` and `validate_date`; `src/error.rs` maps `StoreError` → `AppError` → `{"error": "..."}`.
- **Persistence:** `src/sqlite/` (`mod.rs`, `accounts.rs`, `categories.rs`, `transactions.rs`) implements the store traits on `sqlx::SqlitePool`. Versioned migrations live in `migrations/` (`0001_init.sql`, `0002_pluggy_import.sql`).
- **Pluggy feature (`pluggy`, enabled by default):** `src/pluggy/` (HTTP client + types) and `src/sync/` (import logic, mapping, HTTP routes) compile only behind `#[cfg(feature = "pluggy")]`.
- **Web UI (`web/`):** SvelteKit 3 + Svelte 5 + Vite 8 + Vitest 5 static SPA (`ssr = false`, `prerender = false` in `web/src/routes/+layout.ts`). API client is `web/src/lib/api.ts`; shared types are `web/src/lib/types.ts`; Vite proxies `/api` and `/health` to `127.0.0.1:3000`.
- **Tests:** Rust integration tests live in `tests/` with shared helpers in `tests/common/` (in-memory SQLite + absent `web_dir` fixture). Web tests live alongside source as `web/src/**/*.{test,spec}.{ts,js}`.

## Repo Conventions

- **Represent money as integer cents (`i64`).** One currency (BRL by convention) with no currency field — avoids floating-point rounding drift.
- **Preserve the double-entry invariant.** Every transaction has exactly two non-zero legs on different accounts summing to zero — required by `NewTransaction::normalized` and balance calculations.
- **Use `ApiJson<T>` and `#[serde(deny_unknown_fields)]` on request payloads.** Ensures invalid JSON or unknown fields return `422` via `AppError` instead of Axum's plain-text rejection.
- **Return errors via `AppError` as `{"error": "..."}`.** Mapping: `Validation` → `422`, `NotFound` → `404`, `Conflict` → `409`, `Unauthorized` → `401`, `Internal` → `500` (log details server-side, return generic message) — keeps error handling uniform and avoids leaking internals.
- **Keep auth prefix check case-sensitive.** Accept only exact `Authorization: Bearer <MONIP_TOKEN>` in `require_auth` (`src/api.rs`); leave `/health` public and return JSON `404` on unknown `/api/*` paths instead of the SPA shell — matches the documented auth and API contract.
- **Guard SQLite schema changes in `src/sqlite/mod.rs`.** Update `ensure_supported_shape` and `verify_supported_shape` alongside any migration — pre-migration databases use `IF NOT EXISTS` and would otherwise silently keep an incompatible shape.
- **Handle SQLite FK code `1811` explicitly.** `is_foreign_key_violation` in `src/sqlite/mod.rs` checks both `is_foreign_key_violation()` and extended code `"1811"` — SQLite reports `ON DELETE RESTRICT` failures under `1811` instead of `787`.
- **Gate all Pluggy code and tests behind `#[cfg(feature = "pluggy")]`.** Keep `--no-default-features` compiling cleanly — the server supports Pluggy-free builds and `/api/features` advertises `{ "pluggy": true|false }`.
- **Never drop Pluggy skip/collision details.** Every non-imported row must be recorded in `SyncReport.skipped` (and savings collisions in `name_collisions`) — `skipped` is not persisted, so the sync response is the only audit trail. An external counterparty colliding with a non-external account imports under a suffixed external account instead of being skipped.
- **Keep per-token caching in `web/src/routes/+layout.ts`.** Cache resolved `/api/features` answers per token and do not cache rejections — prevents transient failures from hiding the Pluggy nav mid-session while retrying failed loads.
- **Respect `extensions.objectformat=sha256`.** This repo uses SHA-256 Git object format; CI checkouts in `.github/workflows/checks.yml` require `GIT_DEFAULT_HASH=sha256` and `GIT_DEFAULT_OBJECT_FORMAT=sha256`.

## Quality Gates (`.mido.toml`)

CI (`.github/workflows/ci.yml` → `checks.yml`) runs dependency audits and the `mido` ladder (`syntax → size → analysis → tests → coverage`) for both `workspace` (Rust) and `web` (TypeScript/Svelte). See `.mido.toml` for thresholds (which apply to test files too; mutation gate is disabled).

- **Do not lower `.mido.toml` thresholds or change mutation config without agreement** — keeps CI quality gates consistent.
- **Check both feature modes when touching Pluggy or API wiring.** Verify both default (`--all-features`) and `--no-default-features` builds — catches missing `#[cfg(feature = "pluggy")]` gates.

## Commands

Use `nix develop` for `tokei`, `rust-code-analysis`, `cargo-llvm-cov`, `cargo-audit`, and `nodejs` (exports `LLVM_COV` / `LLVM_PROFDATA` from nix).

```bash
# Rust checks (mido ladder: syntax → size → analysis → tests → coverage)
mido --lang rust -p workspace --gate syntax --gate size --gate analysis --gate tests --gate coverage
cargo check --no-default-features
cargo test --no-default-features
cargo audit --color never   # CI fails on CVSS >= 7.0

# Web checks
npm --prefix web ci         # runs prepare (svelte-kit sync)
mido --lang typescript -p web --gate syntax --gate size --gate analysis --gate tests --gate coverage
npm --prefix web run check
npm --prefix web run test
npm --prefix web audit --omit=dev --audit-level=high

# Local run & frontend build
npm --prefix web run build  # outputs web/dist
MONIP_TOKEN=dummy-token cargo run
npm --prefix web run dev    # http://localhost:5173 (proxies to 127.0.0.1:3000)
```
