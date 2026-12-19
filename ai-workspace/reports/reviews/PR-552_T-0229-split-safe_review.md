# PR #552 review: T-0229 web, a split or move left half-way (q546-1, q546-2)

- Reviewer: claude-qa (independent; did not write it). Head 53178017 (origin/main merged in), ci-gate green.
- Lane: fast lane (PROTOCOL §7). Date 2026-12-19.

## Verdict round 1: CHANGES REQUESTED (1 blocker: wrong money). Not merged. (Round 2 below: APPROVE, merged.)

### Blocker

**q552-1: a chained split or move shows up as "half-way" in the first month, and "finish" there takes the amount a second time.**
`restOf` copies the whole old note into the later entry (`markedNote(entry.note, line)`), so the marks already in that note are carried on.
`halfMoves` then reads every `#xxxxxxxx` mark in a later entry as "came from this entry".

Steps (April, May and June runs all open; one employee; a typed deduction):
1. April: A = 1,000 SAR. Split, 300 stays: May gets B = 700 (note "from April #A"), A becomes 300 (note "to May #B"). Correct.
2. May page: move B whole to June (or split it). June gets C = 700 with note "from April #A / from May #B"; B is deleted (or lowered). Correct.
3. April page again: C carries `#A`, A does not name `#C` → `halfMoves` lists A as "still whole, rest in June". `finishPlan(A=300, C=700)` is null,
   so only "take the rest back" is offered: it deletes C → 700 SAR is in no month. With a split in step 2 (C = 300, B = 400),
   `finishPlan` gives `stays: null` and the default "finish" deletes A → 300 SAR is taken in no month.
   The April stops list also hides A's split/move button ("half here").

Fix idea (author's choice): the "from" mark must be read only from the line this move added (e.g. distinct `from#`/`to#` tokens and only the last
`from` token counts), or strip old marks when the note is copied; plus a test for A→B→C seen from A's month.

### Checked and fine
- A refused "finish" sends nothing: when the entry here changed since HR last chose (`changedSince`), the press only takes the new amount in.
- "Finish" and "take back" use the amounts as they are now (`finishPlan(entry, later)` on the current list; update carries `expected_version`
  of what HR saw; STALE_VERSION → list read again).
- Lost answer of the second step: the entry here then names the later one, so it is not found again and is not lowered twice.
- The later-runs read is only enabled with `payroll.run.manage` on an open run, filtered to the run's own legal entity; the server scopes by tenant.
- Link notes: entry notes are HR fields; the payslip PDF's `notes` are carry-forward reasons only, not entry notes (`payslip_pdf.rs` ~445).
  Not proven for every employee-facing screen (sampled `web/src/modules/me`).

### Backlog (T-0116)
- q552-2 Server: `DELETE` of a run entry has no version check (the web's "changed since" check is the only guard for the delete-whole path).
- q552-3 Lost answer of "finish" (update saved) + HR switches to "take back" and presses before the list is read again → the rest is deleted while
  here was already lowered: amount in no month. Narrow; disable the buttons until the reread after a non-STALE failure.
- q552-4 The link is only in the free-text note: if HR edits the mark line out of a lowered entry, it is found again and "take back" deletes the rest.
- q552-5 Not checked: nothing run locally (low memory: no build, no web tests); screens not seen; English texts not read. Proof = ci-gate at 53178017.

## Round 2 (head 73dcdeb0, origin/main c006ebbc merged in, ci-gate green): APPROVE, merged locally

- **q552-1 closed.** Links are now `#from-xxxxxxxx` / `#to-xxxxxxxx`; `restOf` drops every old link line and adds its one "from"; `halfMoves` reads
  only the rest's last "from" (`cameFrom`), `pointsTo` only "to" links. Walked by hand: A(Apr)→B(May) split, then B moved whole or split to C(Jun):
  from April, B came from A and A names B; C came from B, not in April → nothing listed. From May: C came from B, B names C (or B gone) → nothing.
  Each single step left half-way is still found on its own page. Tests "a rest that is split or moved again (q552-1)" cover both chains from both months.
- **Double-deduction case.** April left half-way (A whole) and its May rest B then split or moved: `MoveEntryDialog.submit` reads the earlier runs of
  the same entity, `unfinishedSource` finds A without a "to" for B → refused, month named, nothing sent (UI test asserts no entry changed). A failed
  read refuses too; with no runs list there is no target, so no send. April stays found half-way from the April page. No silent path found in the web
  (limits: first 200 runs only, and a hand-edited note → q552-6, q552-7).
- Rest of the round-1 list re-checked quickly: finish/take-back still from the amounts as they are now with `expected_version`; refused finish sends
  nothing; notes stay HR fields; the later/earlier runs are read only behind `payroll.run.manage`, same legal entity, server scopes by tenant.
- Merge: main had not moved since the PR merged it (merge-base = origin/main c006ebbc), so the merged tree is what ci-gate tested.
- Backlog: q552-6..8 in T-0116. Not run locally (low memory: no node_modules, no build); screens not seen.
