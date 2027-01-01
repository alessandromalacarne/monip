-- Last Pluggy-reported balance per (wallet, Pluggy account), persisted at
-- sync time so later syncs can be anchored against the bank's own number
-- instead of only the sum of imported legs. Derived state: a row is
-- rewritten on every sync that reports a balance, and dropping it loses
-- nothing but the drift baseline.
CREATE TABLE pluggy_balances (
    wallet_account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    pluggy_account_id TEXT NOT NULL,
    balance_cents INTEGER NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (wallet_account_id, pluggy_account_id)
);
