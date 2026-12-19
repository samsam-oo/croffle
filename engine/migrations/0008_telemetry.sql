-- Engine-wide choice about telemetry and crash reports. No row means the
-- question was never answered: reporting is enabled by default but nothing
-- is sent until a device answers. engine/src/telemetry.rs writes the single
-- row for an authenticated active device and re-reads it before every
-- report.
CREATE TABLE croffle.telemetry (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    enabled boolean NOT NULL,
    -- Device that answered last.
    answered_by bigint NOT NULL REFERENCES croffle.devices (id),
    answered_at timestamptz NOT NULL DEFAULT now()
);
