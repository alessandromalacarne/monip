# Monip

Self-hosted HTTP API for a single-user double-entry ledger. Amounts are
integer cents (BRL by convention; there is one currency and no currency
field). A minimal web UI (token gate, dashboard, accounts, categories,
transaction entry) lives in `web/` and is served by the API server when
built; there is no CLI yet.

> Experimental: Monip is an experimental finance manager with no stable
> API or database format. Breaking changes may land without migrations —
> delete and recreate your database when upgrading.

## Run

```bash
cargo run
```

Requires these environment variables (only the first is mandatory):

| Variable                    | Required | Default                  | Meaning                                          |
| --------------------------- | -------- | ------------------------ | ------------------------------------------------ |
| `MONIP_TOKEN`               | yes      | —                        | Bearer token for `/api/*`                        |
| `MONIP_BIND`                | no       | `127.0.0.1:3000`         | Listen address                                   |
| `MONIP_DATABASE_URL`        | no       | `~/.config/monip/monip.db` | SQLite database URL (honours absolute `XDG_CONFIG_HOME`; with neither `XDG_CONFIG_HOME` nor `HOME` set to an absolute path and no `MONIP_DATABASE_URL`, the server refuses to start) |
| `MONIP_WEB_DIR`             | no       | `web/dist`               | Built web UI directory                           |
| `MONIP_PLUGGY_BASE_URL`     | no       | `https://api.pluggy.ai`  | Pluggy API base URL (server-side only; Pluggy credentials are supplied by the client per request — see Pluggy sync) |

The server refuses to start without a non-empty `MONIP_TOKEN`. The SQLite
file — and its parent directory, e.g. `~/.config/monip/` — is created if
missing, and the versioned migrations in `migrations/`
are applied on startup (tracked in `_sqlx_migrations`); a database whose
shape matches no supported version is rejected with recreate guidance.
A `./monip.db` from before this default existed is no longer opened —
move it into `~/.config/monip/` or point `MONIP_DATABASE_URL` at it.

## Web UI

Build the frontend once, then run the server as above; the UI is served
from the same origin at `/` (API-only mode when `MONIP_WEB_DIR` has no
`index.html`):

```bash
npm --prefix web install
npm --prefix web run build   # writes web/dist
cargo run
```

For frontend development, run the API on its default port in one terminal
and the Vite dev server in another. Vite proxies `/api` and `/health` to
`127.0.0.1:3000`:

```bash
cargo run                    # terminal 1
npm --prefix web run dev     # terminal 2 -> http://localhost:5173
```

The UI asks for the token on first load, stores it in `localStorage`
(key `monip:token`), and sends it as `Authorization: Bearer <token>` —
the same credential the API itself requires. Frontend checks:
`npm --prefix web run check`, `npm --prefix web run test`.

The Transactions page lists transfers ("R$ 45,90 · Wallet → Padaria")
and creates, edits, and deletes them through a simple
amount/from/to form (amounts typed as positive decimals such as `12,50`;
the two signed legs are built internally). The Operation page (`/operation`)
is a faster POS-style alternative: a full-screen terminal screen where
typed digits build the amount in cents (`1250` → `R$ 12,50`), then From and
To accounts are picked by tap or by searching their name, details are
optional, and Confirm operation creates the same transfer. Accounts and categories have
their own pages; deleting an account used by a transaction is refused,
and deleting a category clears it from transactions. The Pluggy page
(`/pluggy`) syncs bank transactions: pick a Pluggy `BANK` account in BRL
and the Monip wallet to import into, optionally set From/To dates
(blank keeps the server's 90-day default), and it shows the sync report
(created, duplicates, skips, and any name collisions). The page first
asks for Pluggy credentials (kept in browser storage); builds without
the `pluggy` feature hide the nav link and the page explains that
Pluggy is not enabled.

## Desktop app

`src-tauri/` is a Tauri 2 shell around the same server: it runs the Axum
app in-process on a random loopback port (UI embedded via the
`embed-web` feature), stores `monip.db` and a generated per-install
token in the platform app-data directory (`~/.local/share/com.alessandromalacarne.monip/`
on Linux), and opens a window with the token pre-injected — no login
prompt. The desktop database is separate from the server's
(`~/.config/monip/monip.db`); the two do not sync.

Build and run (needs the WebKitGTK 4.1 system libraries — `nix develop`
provides them):

```bash
npm --prefix web ci
npm --prefix web run build   # embedded into the desktop binary at compile time
cargo run -p monip-desktop
cargo test -p monip-desktop  # includes a launch smoke test (spawns Xvfb when headless)
```

Bundles (`.deb` and AppImage on Linux; artifacts land in
`target/release/bundle/`):

```bash
cargo install tauri-cli --locked   # or: npm install -g @tauri-apps/cli@^2
cargo tauri build
```

Windows and macOS are compile-checked in CI; packaging there lands in a
later slice.

## Checks

CI (`.github/workflows/ci.yml`) runs on pushes to `master` and on pull
requests: dependency audits (`cargo audit`, gated at high severity and
above — cargo-audit has no severity flag of its own; and
`npm audit --omit=dev --audit-level=high` for `web/`) plus the
[mido](https://github.com/alessandromalacarne/mido) guardrails ladder
(`.mido.toml`) per target — syntax → size → analysis → tests → coverage.
The mutation gate is waived in `.mido.toml`; reports land in `.mido/`
(gitignored) and are uploaded as CI artifacts.

Run the ladders locally:

```bash
nix develop  # cargo/rustfmt/clippy plus tokei, rust-code-analysis, cargo-llvm-cov, cargo-audit
mido --lang rust -p workspace --gate syntax --gate size --gate analysis --gate tests --gate coverage

npm --prefix web ci
mido --lang typescript -p web --gate syntax --gate size --gate analysis --gate tests --gate coverage
```

## Auth

Every `/api` route requires the token:

```
Authorization: Bearer <MONIP_TOKEN>
```

The scheme prefix is case-sensitive — only the exact `Bearer ` works.
`/health` is public and returns `{"status":"ok"}`.

> Warning: the token is sent as a bearer credential over whatever
> transport the bind address exposes. The default loopback bind keeps it
> on your machine. If you set `MONIP_BIND=0.0.0.0:3000` (or any public
> interface) without a TLS-terminating proxy in front, anyone who can
> reach the port can read or steal the token and then read and write
> your ledger. Do not expose it naked to a network.

## API sketch

- `GET/POST /api/accounts`, `GET/PUT/DELETE /api/accounts/{id}` —
  `kind` is `wallet`, `savings`, `external`, or `equity`. A `savings`
  account is a bucket inside a wallet and must carry
  `parent_account_id` of an existing wallet; other kinds must not
  carry one. Names are unique
  (case-sensitively: `Food` and `food` can coexist). Deleting an account
  used by a transaction returns `409`.
- `GET/POST /api/categories`, `GET/PUT/DELETE /api/categories/{id}` —
  flat categories (tags). Deleting a category clears it from transactions.
- `GET/POST /api/payment-methods`, `GET/PUT/DELETE /api/payment-methods/{id}` —
  a wallet account's way of paying or receiving: closed `kind` (`pix`,
  `credit_card`, `debit_card`, `cash`) plus a stored `identifier` (Pix chaves
  are masked by the server before storage, cards keep only the last 4 digits,
  cash has none) and `is_virtual` (cards only). Methods belong to wallet
  accounts; savings buckets inherit their parent wallet's. A transaction leg
  may reference one (`payment_method_id`); deleting a method clears the
  reference from its legs.
- `GET/POST /api/transactions`, `GET/PUT/DELETE /api/transactions/{id}` —
  a transfer between two accounts: exactly two legs on different accounts,
  signed `amount_cents`, non-zero, summing to zero. The payload also
  carries the transaction's `category_id` (`<id>|null`). `PUT` fully
  replaces date, description, category, and legs (leg ids change).
- `GET /api/dashboard?from=YYYY-MM-DD&to=YYYY-MM-DD` — account balances
  and `net_worth_cents` (wallet and savings accounts only) are all-time;
  `from`/`to` filter only `category_totals`, which sum the wallet- and
  savings-account legs of each category's transactions (wallet impact:
  spending appears negative, income positive, own-account moves zero).
- `POST /api/pluggy/accounts` and `POST /api/pluggy/sync` — Pluggy import
  (see below), only in builds compiled with the `pluggy` feature.
- `GET /api/features` — `{ "pluggy": true|false }`, whether this build
  includes Pluggy; the web UI hides the Pluggy page when it is `false`.

### Pluggy sync

Pluggy is gated by the Rust `pluggy` cargo feature (enabled by default):
build with `cargo build --no-default-features` to ship a server without
the Pluggy endpoints at all. In a build that includes it, Monip can import
transactions from a Pluggy connection. The server holds no Pluggy
credentials: the client sends its app `client_id`, `client_secret` and
connection `item_id` in the `credentials` field of each request, keeps
them in browser storage, and the server uses them only for that
request's upstream calls. For personal use, the free path is
[Meu Pluggy](https://meu.pluggy.ai): authorize Mercado Pago there, then in
the Pluggy dashboard (`Applications → your app → Demo`) connect the
`MeuPluggy` connector once and copy the resulting item id; use your app's
client id/secret (the secret expires after 180 days; rotate it in the
dashboard). The authorization lasts one year and must be renewed in
the dashboard — a renewal may give the connection a new item id, which
means entering the new item id on the Pluggy page (already-imported
transactions are not re-imported; dedup uses the institution's
`providerId` when present).

```
POST /api/pluggy/accounts {
  "credentials": { "client_id": "...", "client_secret": "...", "item_id": "..." }
}                            — Pluggy accounts of the item, with their Pluggy ids and types
POST /api/pluggy/sync {
  "credentials": { "client_id": "...", "client_secret": "...", "item_id": "..." },
  "wallet_account_id": 1,          — Monip wallet account to import into
  "pluggy_account_id": "<uuid>",   — Pluggy BANK account id (from above)
  "date_from": "2026-01-01",       — optional; default: start of the 90-day window ending at date_to
  "date_to":   "2026-03-31"        — optional; default: today
}
→ { "created": n, "duplicates": n, "skipped_pending": n,
    "skipped_no_counterparty": n, "skipped_unsupported": n,
    "skipped_name_collision": n,
    "name_collisions": [{ "name": "...", "account_id": 1, "kind": "wallet" }],
    "skipped": [{ "pluggy_id": "...", "provider_id": "...", "date": "...",
      "description": "...", "amount_cents": -1000, "currency_code": "BRL",
      "status": "PENDING", "reason": "pending", "counterparty": "..." }] }
```

Only `POSTED` transactions of `BANK` accounts are imported. Each becomes a
transaction with a wallet leg (signed amount) and an opposite leg on the
account the row resolves to. Resolution is description rule packs first
(`src/sync/rules.rs`: one ordered pack of prefix → target rows per
connector, e.g. Mercado Pago's `Dinheiro reservado <bucket>` lands on a
`savings` account named `<bucket>` inside the synced wallet, and
`Pix enviado <name>` / `Pagamento <merchant>` on an external account),
then the structured Pluggy counterparty (`paymentData` payer/receiver,
or merchant). Posted rows matching neither — including savings rows
whose amount sign contradicts the description — import against a
`Pluggy suspense` external account instead of being dropped, so the
wallet balance keeps every posted row; reclassify them by editing the
transaction afterwards. Every skipped row is also listed in `skipped`
with its Pluggy id, date, description, amount (when it converts to cents),
counterparty if derivable, and a `reason` (`pending`, `unknown_status`,
`unsupported_amount`, `invalid_date`, or `name_collision`); the
`skipped_*` counters are the per-reason totals of
that list. The list is returned only with that sync's response — it is
not stored. A savings name that an existing account that is not a savings
bucket of the synced wallet already uses is likewise skipped and counted,
and listed in `name_collisions` with that account's id and kind so the
collision can be resolved; the sync continues with the remaining rows. An
external counterparty whose name matches an existing non-external account
(a wallet, equity, or another wallet's bucket) instead imports under a
suffixed `<name> (external)` external account, reused by later rows and
syncs. Credit-card accounts are listed by
`/api/pluggy/accounts` but rejected by sync. Re-running a sync over the
same window is safe: duplicates are detected by Pluggy's `providerId`
(Open Finance) or transaction id and counted, not re-created. Categories
are never assigned by sync; tag the transaction manually afterwards.

Anchoring to the bank's own balance: every sync persists the Pluggy
balance it reported (`GET /api/pluggy/balances`), and the first sync of
a wallet with no prior transactions posts the implied opening
(Pluggy balance minus the imported wallet sum, against the
`Opening balance` equity account) inside the same import — the manual
`POST /api/pluggy/opening-balance` remains for wallets that already had
activity. Pluggy reports no per-bucket balance, so savings buckets are
anchored manually: `POST /api/pluggy/savings-adjustments`
`{wallet_account_id, date?, balances: [{account_id, balance_cents}]}`
posts one equity-backed adjustment per bucket whose computed balance
differs from the balance the bank app shows, and is a no-op when a
bucket already ties out. Bucket yield credited inside the bank and
bucket renames/merges move no wallet row, so they surface only through
these adjustments.

Errors are JSON `{"error": "..."}` with status `401` (unauthorized),
`404`, `409` (conflict), `422` (validation), or `500`.
