-- Live logging used to move this forward too, which would make a scan skip
-- anything missed while offline. Now only scans do, so the old values can't be
-- trusted.
DELETE FROM channel_sync_state;
ALTER TABLE channel_sync_state
    RENAME COLUMN last_logged_message_id TO scanned_through_id;

-- the settings that decided what to log in the last scan
ALTER TABLE meta ADD COLUMN scan_settings TEXT;
