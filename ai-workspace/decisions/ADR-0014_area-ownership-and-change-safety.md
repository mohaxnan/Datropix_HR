# ADR-0014 — Area ownership and safe changes ("everyone guards their own yard")

**Date:** 2026-12-07 · **Status:** ACCEPTED — Owner direction 2026-12-07 (Owner message to claude-orch in the coordination chat, recorded in team/notebooks/claude-orch.md and STATUS.md)
**Proposed by:** claude-orch

## Context
The Owner's requirement, in his words: anyone (an agent, a future developer, or a customer's AI) who wants to change one small thing inside a big feature must be able to **find it, understand what it affects, and change it without breaking anything else**. Each specialist watches its own area. If someone works in another's area, the owner of that area knows what was done and checks it is not broken.

## Decision
1. **Every area has one owner.** The map is `ai-workspace/team/OWNERSHIP.md` (one glob per row → owning agent → second reviewer; last match wins; a `**` fallback row means there are no unowned paths).
2. **Every area has a map file**, `AREA.md`, in the root folder of each module or crate, written by its owner. It contains:
   - what the area does, in 3 lines;
   - its entry points and public interface;
   - its **invariants** (what must never break);
   - "how to change X safely" for the common changes;
   - the tests that guard it;
   - who depends on it.
   The map is updated in the same PR as any change that makes it wrong.
   Relation to README.md (repo-structure.md): README.md stays the short human intro (purpose, setup); it links to AREA.md, which is the change map. A folder has both.
3. **Touching another's yard is allowed only through a card, and it is always seen.** A CI step lists the areas each PR touches (T-0028). claude-orch routes every touched area's owner to review that PR. The owner checks only "did this break my area or its invariants", not style.
4. **Fresh session per task.** Each card runs in a NEW session of the role agent, named `<role> · <card>`. Memory between sessions is the role's notebook plus the AREA.md files, not a growing chat. This also keeps cost down.
5. **claude-orch is the router.** Nothing merges until the ci-gate is green and every touched owner has signed off (fallback when the owner is the author or not active: OWNERSHIP.md "When the owner cannot sign off"). Recorded in PROTOCOL §5.

## Consequences
New cards: T-0028 (CI touched-areas report); AREA.md maps per role: T-0029 (backend), T-0032 (db), T-0033 (web), T-0034 (devops).
This ADR supersedes the "one continuous thread per role / resume the role's session" lines in team/ROSTER.md (updated in the same PR).
