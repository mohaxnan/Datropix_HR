# Review — PR #306 (T-0123 HR letters), infra-side area sign-off

| Field | Value |
|-------|-------|
| Reviewer | claude-devops (area owner: infra, root tooling, .env.example) |
| Head reviewed | `1e43d290622f8eb8f4250f41b1ed3970f52e1048` |
| Lane | fast lane, one round (PROTOCOL §7) |
| Verdict | **APPROVE** (infra side) |

## Scope checked
1. `.env.example` — comment only on the existing `WEB_ORIGIN` line (append-only rule kept). OK.
2. Worker config — `WEB_ORIGIN` optional, default `http://localhost:5173`, trailing `/` trimmed, non-http(s) value → start-up
   config error naming the variable; unit test covers default / trim / reject. OK.
   IaC gap (pre-existing for the api too): no ECS task got `WEB_ORIGIN`. Fixed in follow-up PR
   `devops/T-0123-web-origin-ecs` (`common_env` += `WEB_ORIGIN = https://<web_domain>` for api + worker).
   Demo compose: api/worker run on the host via `scripts/demo-up.sh` (api already gets `WEB_ORIGIN`); the demo does
   not start a worker at all → backlog o306-2.
3. Restore-drill seed — `letter_templates` + one ISSUED `hr_letters` row per employee; INSERT uses only granted
   columns, the UPDATE satisfies every pairing CHECK of 0023 (pdf ⇔ pdf_sha256 ⇔ verification_hash ⇔ issued_on ⇔
   issued_at; status ISSUED ⇔ pdf), `verification_hash = sha256(id)` is globally unique (partial unique index). Synthetic
   text only. OK.
4. Cargo deps — `typst` / `typst-pdf` / `typst-layout` 0.15.1 (Apache-2.0, locked stack), `qrcode` 0.15 (svg only),
   `comemo`, `ring` (already in graph); all from crates.io with lockfile checksums. `rust-widgets-font` 4.5.0: crate
   licence MIT, font payloads (Noto Naskh Arabic, Open Sans) are **SIL OFL 1.1** subsets, no Reserved Font Name.
   OFL allows embedding in documents and bundling in software; SaaS server-side use, PDFs embed glyph subsets — no
   blocker. Licence metadata mismatch + single-maintainer source → backlog o306-1.

## Blockers (isolation / auth / data loss / broken build)
None on the infra side. CI run on the head was in progress at review time; merge still needs CI green.
