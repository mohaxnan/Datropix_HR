-- 0096 — T-0264 S2: HR reviews what a new hire sent and publishes it into the employee file; the space's statuses
-- become final in the database (d720-1, d720-2) and deleting a draft closes its space (d720-3).
--
-- prehire_spaces  + accepted_sections   the parts HR accepted (publish writes only these);
--                 + edited_sections     the parts HR changed; HR's values of those parts are in
--                 + review_enc          ONE ciphertext bound to the row (ADR-0013), never shown to the new hire;
--                 + return_note_enc     HR's reason when the file was sent back to him (sealed: free text), and
--                 + returned_at         when; the space is OPEN again and he sees the reason;
--                 + published_at        when HR published the file (status HIRED through publish).
--                 A review exists only while HR has the file (not OPEN). SUBMITTED needs what was sent: the time,
--                 the person, his privacy acceptance and the submission (d720-2; the submission part is NOT VALID,
--                 see below).
-- prehire_spaces_forward  (trigger, d720-1) the statuses move only OPEN -> SUBMITTED -> OPEN (sent back), OPEN /
--                 SUBMITTED -> HIRED or CLOSED. While SUBMITTED, what he sent does not change. HIRED and CLOSED are
--                 final: nothing changes except that the draft link goes (the draft row is deleted) and the sealed
--                 contents may be emptied (the retention purge of s720-4, later).
-- employee_drafts_close_prehire  (trigger, d720-3) deleting a draft closes its live space and revokes the space's
--                 open invitations in the same statement, on every path (the people module already closes it first;
--                 this is the floor under every other path).
-- files_check_change  (0050 body + ONE more allowed move) publishing hands a new hire's paper to his employee file:
--                 owner_type `prehire_paper` -> `employee_hire_paper`, the SAME owner_id (the paper row), status unchanged
--                 and usable (QUARANTINED / CLEAN). Every other owner change is still refused ('a file stays with its
--                 record'); the unsent -> record move of 0050 is unchanged.
--
-- Works with the code of the release before it: new nullable or defaulted columns (no rewrite); the old code never
-- writes them and its writes keep every new CHECK and the trigger rules (it never moves a final row; it submits with
-- a time and a person). The submission part of the SUBMITTED check is NOT VALID because the S1 code could send a file
-- with nothing saved (papers only), which left `submission_enc` NULL; the S2 code always stores the submission, and
-- NOT VALID still checks every new write. No new table, no tenant row, no new permission. The api and the worker get
-- the same rights.
--
-- Written by claude-backend (card T-0264 S2; 0096 reserved by claude-orch (renumbered from 0097; 0093 merged, 0094 #747, 0095 #752)); claude-db
-- sign-off pending.

ALTER TABLE prehire_spaces
    ADD COLUMN accepted_sections text[] NOT NULL DEFAULT '{}',
    ADD COLUMN edited_sections   text[] NOT NULL DEFAULT '{}',
    ADD COLUMN review_enc        bytea
        CONSTRAINT prehire_spaces_review_enc_size CHECK (octet_length(review_enc) >= 29 AND octet_length(review_enc) <= 65536),
    ADD COLUMN return_note_enc   bytea
        CONSTRAINT prehire_spaces_return_note_size CHECK (octet_length(return_note_enc) >= 29
                                                          AND octet_length(return_note_enc) <= 8192),
    ADD COLUMN returned_at       timestamptz,
    ADD COLUMN published_at      timestamptz,
    ADD CONSTRAINT prehire_spaces_accepted_sections CHECK (accepted_sections <@ sections
                                                           AND array_position(accepted_sections, NULL) IS NULL),
    ADD CONSTRAINT prehire_spaces_edited_sections CHECK (edited_sections <@ sections
                                                         AND array_position(edited_sections, NULL) IS NULL),
    -- HR reviews only a file that was sent; sending it back (OPEN) drops the review.
    ADD CONSTRAINT prehire_spaces_review_state CHECK (status <> 'OPEN'
                                                      OR (cardinality(accepted_sections) = 0
                                                          AND cardinality(edited_sections) = 0 AND review_enc IS NULL)),
    ADD CONSTRAINT prehire_spaces_return_pair CHECK ((return_note_enc IS NULL) = (returned_at IS NULL)),
    ADD CONSTRAINT prehire_spaces_published CHECK (published_at IS NULL OR status = 'HIRED'),
    -- d720-2: a sent file has its time, its person and his privacy acceptance.
    ADD CONSTRAINT prehire_spaces_submitted CHECK (status <> 'SUBMITTED'
                                                   OR (submitted_at IS NOT NULL AND membership_id IS NOT NULL
                                                       AND privacy_accepted_at IS NOT NULL));
-- d720-2: ... and the submission itself (NOT VALID: see the header).
ALTER TABLE prehire_spaces
    ADD CONSTRAINT prehire_spaces_submitted_content CHECK (status <> 'SUBMITTED' OR submission_enc IS NOT NULL) NOT VALID;

COMMENT ON COLUMN prehire_spaces.review_enc IS
    'HR''s values of the edited_sections (sealed, ADR-0013). Never shown to the new hire; published instead of his values.';
COMMENT ON COLUMN prehire_spaces.return_note_enc IS
    'HR''s reason for sending the file back (sealed free text); shown to the new hire while the space is OPEN again.';

GRANT UPDATE (accepted_sections, edited_sections, review_enc, return_note_enc, returned_at, published_at)
    ON prehire_spaces TO app_user, app_worker;

-- d720-1: forward-only statuses, final rows frozen ------------------------------------------------------------

CREATE FUNCTION prehire_spaces_forward() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    -- What may still change on a final row: the draft link (to NULL) and the sealed contents (to NULL).
    v_purgeable constant text[] := ARRAY['draft_id', 'submission_enc', 'review_enc', 'return_note_enc', 'updated_at'];
BEGIN
    IF OLD.status IN ('HIRED', 'CLOSED') THEN
        IF NEW.status IS DISTINCT FROM OLD.status
           OR (NEW.draft_id IS DISTINCT FROM OLD.draft_id AND NEW.draft_id IS NOT NULL)
           OR (NEW.submission_enc IS DISTINCT FROM OLD.submission_enc AND NEW.submission_enc IS NOT NULL)
           OR (NEW.review_enc IS DISTINCT FROM OLD.review_enc AND NEW.review_enc IS NOT NULL)
           OR (NEW.return_note_enc IS DISTINCT FROM OLD.return_note_enc AND NEW.return_note_enc IS NOT NULL)
           OR (to_jsonb(NEW) - v_purgeable) IS DISTINCT FROM (to_jsonb(OLD) - v_purgeable) THEN
            RAISE EXCEPTION 'prehire_spaces: a hired or closed space does not change' USING ERRCODE = '42501';
        END IF;
        RETURN NEW;
    END IF;
    IF NOT (NEW.status = OLD.status
            OR (OLD.status = 'OPEN' AND NEW.status IN ('SUBMITTED', 'HIRED', 'CLOSED'))
            OR (OLD.status = 'SUBMITTED' AND NEW.status IN ('OPEN', 'HIRED', 'CLOSED'))) THEN
        RAISE EXCEPTION 'prehire_spaces: status % cannot become %', OLD.status, NEW.status USING ERRCODE = '42501';
    END IF;
    -- What he sent stays as sent while HR has it.
    IF OLD.status = 'SUBMITTED'
       AND (NEW.submission_enc, NEW.sections, NEW.field_codes, NEW.required_codes, NEW.membership_id,
            NEW.privacy_notice_version, NEW.privacy_accepted_at, NEW.submitted_at)
           IS DISTINCT FROM
           (OLD.submission_enc, OLD.sections, OLD.field_codes, OLD.required_codes, OLD.membership_id,
            OLD.privacy_notice_version, OLD.privacy_accepted_at, OLD.submitted_at) THEN
        RAISE EXCEPTION 'prehire_spaces: a sent file does not change' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION prehire_spaces_forward() FROM PUBLIC;
CREATE TRIGGER prehire_spaces_forward BEFORE UPDATE ON prehire_spaces
    FOR EACH ROW EXECUTE FUNCTION prehire_spaces_forward();

-- d720-3: deleting a draft closes its live space --------------------------------------------------------------
-- Runs as the role that deletes (app_user: discard / finish; app_worker: the clean job, which deletes only drafts
-- without a live space, so it changes nothing there). Both hold UPDATE (status, closed_at) on prehire_spaces and
-- UPDATE (revoked_at) on user_invites (0011, 0090). The person's sessions are ended by the people module on its own
-- paths; on any other path the CLOSED space already answers 404 on every route he can reach.

CREATE FUNCTION employee_drafts_close_prehire() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
BEGIN
    WITH closed AS (
        UPDATE public.prehire_spaces AS s SET status = 'CLOSED', closed_at = clock_timestamp()
        WHERE s.tenant_id = OLD.tenant_id AND s.draft_id = OLD.id AND s.status IN ('OPEN', 'SUBMITTED')
        RETURNING s.id
    )
    UPDATE public.user_invites AS i SET revoked_at = clock_timestamp()
    WHERE i.tenant_id = OLD.tenant_id AND i.prehire_space_id IN (SELECT c.id FROM closed AS c)
      AND i.accepted_at IS NULL AND i.revoked_at IS NULL;
    RETURN OLD;
END
$fn$;
REVOKE ALL ON FUNCTION employee_drafts_close_prehire() FROM PUBLIC;
CREATE TRIGGER employee_drafts_close_prehire BEFORE DELETE ON employee_drafts
    FOR EACH ROW EXECUTE FUNCTION employee_drafts_close_prehire();

-- files: a published paper goes to the employee file ------------------------------------------------------------
-- Same body as 0050 with `handed_over` added; everything else is unchanged.

CREATE OR REPLACE FUNCTION files_check_change() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    sent_with_record CONSTANT boolean := OLD.owner_type = 'unsent' AND NEW.owner_type <> 'unsent'
        AND NEW.status = OLD.status AND OLD.status IN ('QUARANTINED', 'CLEAN');
    handed_over CONSTANT boolean := OLD.owner_type = 'prehire_paper' AND NEW.owner_type = 'employee_hire_paper'
        AND NEW.owner_id = OLD.owner_id AND NEW.status = OLD.status AND OLD.status IN ('QUARANTINED', 'CLEAN');
BEGIN
    IF NEW.status IS DISTINCT FROM OLD.status AND NOT (
           (OLD.status = 'AWAITING_UPLOAD' AND NEW.status IN ('QUARANTINED', 'REMOVED'))
        OR (OLD.status = 'QUARANTINED' AND NEW.status IN ('CLEAN', 'INFECTED', 'SCAN_FAILED', 'REMOVED'))
        OR (OLD.status = 'SCAN_FAILED' AND NEW.status IN ('QUARANTINED', 'REMOVED'))
        OR (OLD.status IN ('CLEAN', 'INFECTED') AND NEW.status = 'REMOVED')) THEN
        RAISE EXCEPTION 'file status cannot move from % to %', OLD.status, NEW.status USING ERRCODE = '23514';
    END IF;
    IF (NEW.file_name, NEW.content_type, NEW.size_bytes, NEW.sha256, NEW.uploaded_by_membership_id, NEW.created_at)
       IS DISTINCT FROM (OLD.file_name, OLD.content_type, OLD.size_bytes, OLD.sha256, OLD.uploaded_by_membership_id,
        OLD.created_at) THEN
        RAISE EXCEPTION 'what was declared for a file cannot change' USING ERRCODE = '23514';
    END IF;
    IF (NEW.owner_type, NEW.owner_id) IS DISTINCT FROM (OLD.owner_type, OLD.owner_id)
       AND NOT sent_with_record AND NOT handed_over THEN
        RAISE EXCEPTION 'a file stays with its record' USING ERRCODE = '23514';
    END IF;
    IF OLD.purge_started_at IS NOT NULL AND NEW.purge_started_at IS DISTINCT FROM OLD.purge_started_at THEN
        RAISE EXCEPTION 'a started purge cannot be changed' USING ERRCODE = '23514';
    END IF;
    -- `retain_until` is the last day the bytes are kept (Saudi calendar day).
    IF OLD.purge_started_at IS NULL AND NEW.purge_started_at IS NOT NULL
       AND NEW.retain_until IS NOT NULL AND (now() AT TIME ZONE 'Asia/Riyadh')::date <= NEW.retain_until THEN
        RAISE EXCEPTION 'the file is still inside its retention period' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END
$fn$;
REVOKE ALL ON FUNCTION files_check_change() FROM PUBLIC;
