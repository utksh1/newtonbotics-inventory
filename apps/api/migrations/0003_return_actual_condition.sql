-- A locked return records the physical condition the admin actually finds, so accepted units
-- may shift between the working and damaged buckets. Only the accepted total stays bounded by
-- what the member submitted; the per-bucket ceilings from 0001 made that correction impossible.
ALTER TABLE return_entries DROP CONSTRAINT return_entries_check2;
ALTER TABLE return_entries DROP CONSTRAINT return_entries_check3;
ALTER TABLE return_entries ADD CONSTRAINT return_entries_accepted_total_check CHECK (
    accepted_working_quantity IS NULL
    OR accepted_working_quantity + accepted_damaged_quantity <= working_quantity + damaged_quantity
);
