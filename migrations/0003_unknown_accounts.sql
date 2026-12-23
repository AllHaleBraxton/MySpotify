-- What a MongoDB import does with accounts that match none here. Kept for a retry.
ALTER TABLE import_jobs ADD COLUMN unknown_accounts text
    CHECK (unknown_accounts IN ('refuse', 'create', 'mine'));
