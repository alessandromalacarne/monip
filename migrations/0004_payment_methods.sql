CREATE TABLE payment_methods (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('pix', 'credit_card', 'debit_card', 'cash')),
    identifier TEXT,
    is_virtual INTEGER NOT NULL DEFAULT 0 CHECK (is_virtual IN (0, 1)),
    created_at TEXT NOT NULL,
    CHECK (kind = 'cash' OR identifier IS NOT NULL),
    CHECK (kind <> 'cash' OR identifier IS NULL),
    CHECK (kind <> 'pix' OR length(identifier) > 0),
    CHECK (kind NOT IN ('credit_card', 'debit_card')
           OR identifier GLOB '[0-9][0-9][0-9][0-9]'),
    CHECK (is_virtual = 0 OR kind IN ('credit_card', 'debit_card'))
);

ALTER TABLE legs ADD COLUMN payment_method_id INTEGER
    REFERENCES payment_methods(id) ON DELETE SET NULL;

CREATE INDEX idx_payment_methods_account_id ON payment_methods(account_id);
CREATE UNIQUE INDEX idx_payment_methods_one_cash_per_account
    ON payment_methods(account_id) WHERE kind = 'cash';
CREATE INDEX idx_legs_payment_method_id ON legs(payment_method_id);
