# Monip

Self-hosted HTTP API for a single-user double-entry ledger. Amounts are
integer cents (BRL by convention; there is one currency and no currency
field). No web UI or CLI yet — this is the API-only server.

## Run

```bash
cargo run
```

Requires these environment variables (only the first is mandatory):

| Variable             | Required | Default             | Meaning                      |
| -------------------- | -------- | ------------------- | ---------------------------- |
| `MONIP_TOKEN`        | yes      | —                   | Bearer token for `/api/*`    |
| `MONIP_BIND`         | no       | `127.0.0.1:3000`    | Listen address               |
| `MONIP_DATABASE_URL` | no       | `sqlite://monip.db` | SQLite database URL          |
| `MONIP_WEB_DIR`      | no       | `web/dist`          | Built web UI directory       |

The server refuses to start without a non-empty `MONIP_TOKEN`. The SQLite
file is created if missing, and the schema in `migrations/0001_init.sql`
is applied (idempotently) on startup.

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
  `kind` is `wallet`, `external`, or `equity`. Names are unique
  (case-sensitively: `Food` and `food` can coexist). Deleting an account
  used by a transaction returns `409`.
- `GET/POST /api/categories`, `GET/PUT/DELETE /api/categories/{id}` —
  flat categories (tags). Deleting a category clears it from transactions.
- `GET/POST /api/transactions`, `GET/PUT/DELETE /api/transactions/{id}` —
  a transfer between two accounts: exactly two legs on different accounts,
  signed `amount_cents`, non-zero, summing to zero. The payload also
  carries the transaction's `category_id` (`<id>|null`). `PUT` fully
  replaces date, description, category, and legs (leg ids change).
- `GET /api/dashboard?from=YYYY-MM-DD&to=YYYY-MM-DD` — account balances
  and `net_worth_cents` (wallet accounts only) are all-time;
  `from`/`to` filter only `category_totals`, which sum the wallet-account
  legs of each category's transactions (wallet impact: spending appears
  negative, income positive, own-account moves zero).

Errors are JSON `{"error": "..."}` with status `401` (unauthorized),
`404`, `409` (conflict), `422` (validation), or `500`.
