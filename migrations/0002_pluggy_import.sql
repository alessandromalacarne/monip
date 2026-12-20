ALTER TABLE transactions ADD COLUMN source TEXT;
ALTER TABLE transactions ADD COLUMN external_id TEXT;

CREATE UNIQUE INDEX idx_transactions_source_external
    ON transactions(source, external_id) WHERE external_id IS NOT NULL;
