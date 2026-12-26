-- 0088 — T-0093 part 3: a kind on every invitation; the session door of membership deactivate.
--
-- user_invites  + kind: what accepting the invitation does. Today only 'member' (the accept door 0012 makes the
--               person a member of the company with the invite's roles). Card T-0264 adds a pre-hire kind (a person
--               who fills his own employee file before he starts); that migration widens the CHECK and, in the same
--               file, makes the accept door refuse (or handle) every kind other than 'member'. Until then the CHECK is
--               the guard: no other kind can be stored, so the door, which does not read the column, stays correct.
-- auth_revoke_membership_sessions(p_membership_id)  new door (membership deactivate): ends every live session of
--               that membership's user in the CURRENT tenant (`app.tenant_id`) only, and only while the membership
--               is not active. So it can only follow a deactivation (same transaction, the api writes the status
--               first), never reaches the person's other companies, and a later reactivation cannot bring an old
--               session back. Returns the count; no tenant context or an active membership = 0.
--
-- Works with the code of the release before it: a NOT NULL column with a constant default (no table rewrite,
-- every existing row reads 'member'), a CHECK every row passes, one column INSERT grant and a new function the old
-- code never calls. The old code never names the column and its inserts get the default. No row written, no new
-- permission (invites are sent with `platform.role.assign`, read with `platform.user.read`; deactivate needs
-- `platform.role.assign`; card T-0093 part 3). The kind is configuration, not personal data. The api and the worker
-- get the same INSERT right as on the other columns (0011).
--
-- Written by claude-backend (card T-0093 part 3; 0088 = the next free number: main ends at 0086, 0087 is the open
-- branch task/T-0254-s1, PR #700); claude-db sign-off pending.

ALTER TABLE user_invites
    ADD COLUMN kind text NOT NULL DEFAULT 'member'
        CONSTRAINT user_invites_kind CHECK (kind IN ('member'));

COMMENT ON COLUMN user_invites.kind IS
    'What accepting does: member = membership with role_codes (door auth_invite_accept). A new kind needs the door changed in the same migration.';

GRANT INSERT (kind) ON user_invites TO app_user, app_worker;

-- Membership deactivate ---------------------------------------------------------------------------

CREATE FUNCTION auth_revoke_membership_sessions(p_membership_id uuid)
RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $fn$
DECLARE
    v_tenant constant uuid := NULLIF(current_setting('app.tenant_id', true), '')::uuid;
    v_count integer;
BEGIN
    IF v_tenant IS NULL OR p_membership_id IS NULL THEN
        RETURN 0;
    END IF;
    UPDATE public.sessions AS s SET revoked_at = clock_timestamp()
    FROM public.user_memberships AS m
    WHERE m.tenant_id = v_tenant AND m.id = p_membership_id AND m.status <> 'active'
      AND s.tenant_id = v_tenant AND s.user_id = m.user_id AND s.revoked_at IS NULL;
    GET DIAGNOSTICS v_count = ROW_COUNT;
    RETURN v_count;
END
$fn$;
SELECT migration_assign_definer('auth_revoke_membership_sessions(uuid)', ARRAY['app_user']);
