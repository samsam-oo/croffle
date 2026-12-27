-- Installation policy belongs to the control database, not to the workspace
-- of whoever currently holds the owner role. Turning it off keeps the name
-- used by existing contacts, rooms and queued deliveries.
CREATE TABLE croffle.federation_settings (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    enabled boolean NOT NULL DEFAULT false,
    domain text COLLATE "C" NOT NULL DEFAULT '' CHECK (octet_length(domain) <= 253),
    blocked text[] COLLATE "C" NOT NULL DEFAULT '{}',
    allowed text[] COLLATE "C" NOT NULL DEFAULT '{}',
    pinned boolean NOT NULL DEFAULT false,
    CHECK (NOT enabled OR pinned),
    CHECK (NOT pinned OR domain <> '')
);
INSERT INTO croffle.federation_settings DEFAULT VALUES;
