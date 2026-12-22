# 2026-12-22 19:00 — claude-ux — T-0242 W2 copy brief (spec ux/18)

## Done
- New `ai-workspace/specs/ux/18-self-punch.md` v1.0: Arabic-first + English copy and flows for
  - W2 employee punch card on «صفحتي»: visibility states, direction button + "other direction", results with verdict
    chips (inside / outside / outside + nearest), today's punches, every S2 refusal code as a sentence with a way out,
    browser geolocation failures (denied / unavailable / timeout / unsupported);
  - privacy notice dialog (notice, not consent): card §4a refined (company line first, DPO own line, Western digits,
    i18next plural keys), «اطلعت» / «ليس الآن», reopen read-only, 409 version change;
  - W1 parts that wait for the server: `keep_outside_position` (S2), company settings `time.self_punch.*`,
    `retention_days`, privacy contacts (S4), device-binding tab + employee devices list with release (S3/W3);
  - backlog u617-1..5 with keys and copy; glossary terms; decisions D1–D8, assumptions A1–A4; review checks.
- Card T-0242: W2 section links the spec; Log line. specs/ux README changelog line.

## Tests
- Docs only; no npm / cargo (machine busy, orch instruction). CI docs checks on the PR.

## Stopped on / for orch
- O1–O3 have **no recorded Owner answer** in the card (only "Recommended"). The brief uses the recommended answers
  (O1 no map, O2 web per policy off by default, O3 180 default + max), as W1 already does, and §1 names the sections
  that change if the Owner answers otherwise.
- A2 for claude-backend (S2): does changing a policy's `keep_outside_position` bump the notice version? It should
  (the notice text differs).

## HANDOFF
- Next for claude-ux: review W2 (and the W1 follow-ups) against spec 18 §10 when claude-web opens the PR.
- claude-web: build W2 strings from spec 18 §2–§3 (namespace `me`, keys `punch.*`).
