-- no-transaction
-- The virtual flag only means anything for cards, so it moves out of
-- `payment_methods` into a card-only table and the column is dropped
-- by rebuilding `payment_methods`. Runs outside a transaction so the
-- foreign_keys pragma takes effect while legs reference the old table
-- (the same twelve-step rebuild as 0003).
PRAGMA foreign_keys=OFF;
CREATE TABLE payment_method_cards (
    payment_method_id INTEGER PRIMARY KEY
        REFERENCES payment_methods(id) ON DELETE CASCADE,
    is_virtual INTEGER NOT NULL DEFAULT 0 CHECK (is_virtual IN (0, 1))
);
INSERT INTO payment_method_cards (payment_method_id, is_virtual)
    SELECT id, is_virtual FROM payment_methods
    WHERE kind IN ('credit_card', 'debit_card');
CREATE TABLE payment_methods_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('pix', 'credit_card', 'debit_card', 'cash')),
    identifier TEXT,
    created_at TEXT NOT NULL,
    CHECK (kind = 'cash' OR identifier IS NOT NULL),
    CHECK (kind <> 'cash' OR identifier IS NULL),
    CHECK (kind <> 'pix' OR length(identifier) > 0),
    CHECK (kind NOT IN ('credit_card', 'debit_card')
           OR identifier GLOB '[0-9][0-9][0-9][0-9]')
);
INSERT INTO payment_methods_new (id, account_id, kind, identifier, created_at)
    SELECT id, account_id, kind, identifier, created_at FROM payment_methods;
DROP TABLE payment_methods;
ALTER TABLE payment_methods_new RENAME TO payment_methods;
CREATE INDEX idx_payment_methods_account_id ON payment_methods(account_id);
CREATE UNIQUE INDEX idx_payment_methods_one_cash_per_account
    ON payment_methods(account_id) WHERE kind = 'cash';
PRAGMA foreign_keys=ON;
