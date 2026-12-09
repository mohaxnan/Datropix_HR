-- SYNTHETIC rows for ONE tenant (T-0048), included by synthetic-seed.sql as app_user with psql
-- variable :n = tenant number (1..3). Ids of tenant-owned rows come from the database defaults
-- (column grants never include `id`, migration 0007). One transaction = one simulated request.

BEGIN;
SELECT set_config('app.tenant_id', '00000000-0000-4000-a000-' || lpad(:'n', 12, '0'), true) AS tenant \gset

-- Members: primary members of this tenant + every 5th user whose second tenant this is.
INSERT INTO user_memberships (tenant_id, user_id, status)
SELECT :'tenant'::uuid,
       ('00000000-0000-4000-b000-' || lpad(g::text, 12, '0'))::uuid,
       CASE WHEN g % 11 = 0 THEN 'suspended' ELSE 'active' END
FROM generate_series(1, 60) AS g
WHERE ((g - 1) % 3) + 1 = :n
   OR (g % 5 = 0 AND (g % 3) + 1 = :n);

-- Roles: everyone is an employee; every 4th member also hr.admin.
INSERT INTO membership_roles (tenant_id, membership_id, role_code)
SELECT m.tenant_id, m.id, r.code
FROM user_memberships AS m
CROSS JOIN (VALUES ('employee'), ('hr.admin')) AS r(code)
WHERE r.code = 'employee'
   OR right(m.user_id::text, 2)::int % 4 = 0;

-- Notes: 40 per member.
INSERT INTO demo_notes (tenant_id, author_membership_id, body)
SELECT m.tenant_id, m.id, 'Synthetic note ' || :n || '-' || i || ' by ' || right(m.user_id::text, 3)
FROM user_memberships AS m
CROSS JOIN generate_series(1, 40) AS i;

-- Jobs: the AFTER INSERT trigger (definer) writes one job_claims row per job.
-- run_at is FIXED and far in the future (year 2999): the seed stays deterministic (same
-- fingerprint every run) and no seeded job ever becomes due, so drill.sh can expect
-- jobs_claim = 0 on the seed whatever the calendar date is. A date-relative value (now() + x)
-- would also work but makes the job rows differ per run; a near date (e.g. 2027) silently
-- breaks the drill once the date passes (claude-qa finding on PR #52).
INSERT INTO jobs (tenant_id, kind, payload, run_at, max_attempts)
SELECT :'tenant'::uuid,
       CASE WHEN i % 2 = 0 THEN 'sync.pull' ELSE 'report.build' END,
       jsonb_build_object('synthetic', true, 'seq', i),
       timestamptz '2999-01-01 00:00:00+00' + i * interval '1 minute',
       CASE WHEN i % 2 = 0 THEN 1 ELSE 3 END
FROM generate_series(1, 25 * :n) AS i;
COMMIT;
