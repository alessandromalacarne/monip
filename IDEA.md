# Monip — open source finance app

## Core focus

- **Fast transaction entry.** Adding a transaction should be easy and quick.
- **Intuitive categorization.** Sorting transactions by account target and
  **category** should be at least intuitive and easy — it may take a little
  extra time.
  - Categories classify, sort and feed dashboards only; they are not ledger
    accounts.
  - Category assignment is manual in v1; drag and drop into a category is the
    interaction idea.
  - Auto-assignment by rules is a possible future feature, not built in v1.
- **Wallet-to-wallet design.** Money moves between wallets, modelled as
  double-entry: every transaction has exactly two **legs** (signed amounts that
  sum to zero), stored explicitly.
  - Credit card is a wallet with negative balance (debt); paying the bill is a
    normal wallet-to-wallet transfer.
- **Bank integration.** Connect with bank accounts where possible.
- **Export converter.** For banks that do not integrate, convert a bank export
  into one canonical format the app ingests (per-bank adapters). Compatibility
  with other banks' formats comes later.

## Ledger model (option 2)

- Every transaction has **legs**; each leg points to an **account** and has a
  signed amount in cents.
- Accounts are one of:
  - **real wallets** (checking, cash, credit card, ...): money the user owns or
    owes;
  - **external accounts** (counterparty / payee accounts, e.g. "Padaria"):
    the outside world counterpart of a movement;
  - **equity** (e.g. "Opening balances"): source of initial balances and
    adjustments.
- Categories are **tags** attached to the transaction for
  classification/reporting; no category accounts. Flat categories in v1
  (no hierarchy yet).
- Rules (future idea, not in v1): auto-assign account target (counterparty)
  and category from the description, with manual override.
- Single currency in v1: BRL, amounts stored as integer cents.
- Transactions support create / edit / hard delete in v1.

## Market

- **Brazilian-first.** Built for Brazilian banks and formats.
- Other countries only if expansion is needed later.

## Product shape

- **Self-hosted server with web UI.**
- Build order: **server first, then CLI**.
- **Single user for now**; multi-user/sync improved in the future.
- Simple config token for auth from day one.
- Bank integration for compatible banks via aggregator comes after file import
  (OFX/CSV/etc.) — v1 starts with file import only.

## Stack

- **Rust**
- **Axum** web framework, **SQLx** for persistence, **SQLite** for now.
- **SvelteKit** frontend in `web/` (static adapter, SPA mode), served by
  Axum from `MONIP_WEB_DIR` (default `web/dist`).
- Persistence modularized behind repository traits so switching to Postgres
  later is a localized change.
- Development environment on NixOS via `flake.nix` (cargo, rustc, rustfmt,
  clippy).
