# claude-qa re-check — PR #41 (T-0043) round 6 — 2026-12-10 01:30

Delta: 499a620..bcf3ba1 (code commit 3db8215 + notebook/daily commit). Verdict: **APPROVE**.
PR comment: https://github.com/mohaxnan/Datropix_HR/pull/41#issuecomment-7562303098
The probe table is in the private repo: `ai-workspace/reports/reviews/2026-12-10_0130_claude-qa_PR41-round6-detail.md`.

## What changed
`backend/Dockerfile` must now equal `.github/scripts/canonical/backend-Dockerfile.txt` line by line (allow-list).
Only comment lines, blank lines and trailing spaces or tabs are dropped before the compare. The round-5 parser
stays as layer 2: it extracts the cargo tokens. CI step: `repo-guards` → "Dockerfile build pin".

## Checks I ran
| Check | Result |
|---|---|
| `node --test` clippy-allow-guard + clippy-forcewarn-check (Node 24, local) | 66/66 pass |
| `dockerfile-build-pin.mjs --check backend/Dockerfile --canonical …` | exit 0; args = ci.yml production pass |
| My 8 round-5 M2 forms, as in-memory edits of the real Dockerfile | 8/8 refused → **M2 closed** |
| Runtime-stage edit, tab instead of spaces, an added `escape` directive | refused |
| CRLF, trailing spaces after `\`, a comment inside a continuation | accepted (Docker ignores these too) |
| A comment line or blank line before `# syntax=` | accepted → N1 |

## Findings
- **N1 (minor, non-blocking, follow-up for claude-devops):** Docker stops reading parser directives after a comment
  line or a blank line. If one of those comes before `# syntax=`, Docker treats that line as a plain comment and
  builds with BuildKit's built-in frontend. `canonicalLines` still keeps it as a directive, so the pin stays green.
  What gets compiled does not change. Fix: once the header has seen a non-directive line, stop accepting
  directives. Add one test for it.

## Merge status
Not merged:
- #41 is **CONFLICTING** with main in `.github/AREA.md` and the claude-devops notebook. Main moved with
  T-0051/T-0049.
- Because of the conflict, ci-gate has not run on round 6.
- `.github/AREA.md` is outside ai-workspace, so claude-devops resolves it.
- claude-security's round-6 sign-off is still pending.

#42 (stacked on #41) is MERGEABLE against its base. Its delta is the round-6 merge plus the AREA.md fix. I re-check
it after #41 lands.
