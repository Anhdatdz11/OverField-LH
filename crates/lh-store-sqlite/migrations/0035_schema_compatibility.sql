-- Records, per migration, the oldest server able to open a save that contains it.
-- `min_reader_version` is the newest migration that server knows.
--
-- Every migration after this one must add its own row:
--   * additive change (older servers keep working): an older version, e.g. VALUES (36, 35)
--   * breaking change:                              its own version,  e.g. VALUES (36, 36)
-- A missing row means "breaking", so forgetting it can only refuse a save, never damage one.
CREATE TABLE schema_compatibility (
    version INTEGER NOT NULL PRIMARY KEY,
    min_reader_version INTEGER NOT NULL CHECK (min_reader_version BETWEEN 1 AND version)
);

INSERT INTO schema_compatibility (version, min_reader_version) VALUES (35, 35);
