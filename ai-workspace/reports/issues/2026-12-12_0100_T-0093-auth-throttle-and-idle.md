# ISSUE — /v1/auth: no per-source throttle yet; Keycloak SSO idle vs tenant idle (release gates)

| Field | Value |
|-------|-------|
| Raised by | claude-security (review of PR #246, T-0093 part 1) |
| For | claude-orch (card it) · claude-backend · claude-devops · Owner (spec §14: gaps outside R1–R8 go to the Owner) |
| Severity | P1 before any environment that real users can reach; not a blocker for local/synthetic work |
| Date | 2026-12-12 |

1. **Throttle (ADR-0017 D2.5, T-0040 AC-L1 "our part").** `POST /v1/auth/login` and `POST /v1/auth/callback` have no
   per-source limit. Login start writes one login-state row per call for anyone. Needs the trusted client-IP config
   (card decision P1-D13, same open point as T-0092) and a limiter on both routes (and later invite-accept, re-auth).
2. **Idle bound vs Keycloak SSO idle.** The realm SSO idle is 60 min; a tenant's idle bound may be 5–60 min (default
   30). Fixed in PR #246 by forcing fresh credentials at login (see review); keep a regression test, and keep the
   realm SSO idle no higher than the platform maximum.
3. **KC-12** (logout ends the Keycloak session) stays open until issue `2026-12-11_T-0093-logout-sid-door` lands and
   the live KC-12 test passes; the D2.10 worker retry is part 2.

Detail: private companion repo, `reports/security/2026-12-12_PR246_T-0093-p1_bff-login.md`. No exploit detail here.
