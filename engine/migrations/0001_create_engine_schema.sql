-- Engine-owned schema. Feature tables are created in later migrations.
CREATE SCHEMA croffle;

-- Only the owning role (the engine) may use the schema.
REVOKE ALL ON SCHEMA croffle FROM PUBLIC;
