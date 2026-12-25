-- no-transaction
-- SQLite cannot alter a CHECK constraint, so rebuild `accounts` with the
-- savings kind and the parent-wallet column. Runs outside a transaction
-- so the foreign_keys pragma takes effect while legs still reference
-- the old table (the documented twelve-step table rebuild).
PRAGMA foreign_keys=OFF;
CREATE TABLE accounts_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL CHECK (kind IN ('wallet', 'external', 'equity', 'savings')),
    parent_account_id INTEGER REFERENCES accounts_new(id) ON DELETE RESTRICT,
    created_at TEXT NOT NULL,
    CHECK ((kind = 'savings') = (parent_account_id IS NOT NULL))
);
INSERT INTO accounts_new (id, name, kind, parent_account_id, created_at)
    SELECT id, name, kind, NULL, created_at FROM accounts;
DROP TABLE accounts;
ALTER TABLE accounts_new RENAME TO accounts;
PRAGMA foreign_keys=ON;
