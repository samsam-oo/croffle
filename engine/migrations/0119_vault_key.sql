-- Only public derivation parameters, never key material. Version 1 is the
-- original workspace Vault key, so upgrading does not rewrite live files.
CREATE TABLE croffle.vault_key (
    singleton boolean PRIMARY KEY CHECK (singleton),
    version bigint NOT NULL,
    salt bytea NOT NULL,
    CHECK ((version = 1 AND octet_length(salt) = 0)
        OR (version > 1 AND octet_length(salt) = 32))
);

INSERT INTO croffle.vault_key (singleton, version, salt) VALUES (true, 1, '');
