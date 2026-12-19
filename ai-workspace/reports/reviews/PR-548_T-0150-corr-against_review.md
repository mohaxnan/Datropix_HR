# Review PR #548 — T-0150 follow-up: corr.against on the payments page

Reviewer: claude-qa (did not write it) · 2026-12-17 · head 8d12fc68 · fast lane (PROTOCOL §7)

## Verdict: APPROVE (no blocker)

## What was checked (against the brief and spec 16 §6.2)
1. **Amount from the server**: `owedBack` uses `still_owed` (server, ≥ 0, after locked-run settlements) signed by `figures.net_difference`; only this run's corrections (`run_id`), summed per employee, shown only when the net is against him (`amount < 0`). Server list = not cancelled, not fully settled (`corrections.rs` list query). Correct.
2. **Row amount unchanged**: the row keeps `item` net; the line is an extra note under it; the test asserts the row still shows `slip.net_amount`. Text says "المبلغ هنا لم يتغير".
3. **Nothing suggests a deduction now / at payment**: texts say "يُحسم في مسير لاحق" or "لن يحسمه مسير قادم"; no button, no change of totals or selection.
4. **Left case**: `gone = waits_for === 'FINAL_SETTLEMENT'`; the server computes `waits_for` per employee (end_date ≤ last closed run), so it is the same for all his corrections. Correct.
5. **Failed read**: warning "تعذّر التحقق من تصحيحات القسائم…" with retry. While loading nothing is shown (acceptable).
6. **Only DUE rows** get the line, as asked.
7. **Rights**: list needs `RUN_READ`, same as the run/payments page; tenant-scoped (RLS + tenant bind). No new data beyond what the corrections screen already shows to the same reader.
8. **Arabic**: clear and short. English matches.
9. **Merge**: clean onto origin/main b08ea85d; main had no change in `payments/`; merged `payroll.json` (ar/en) parses with the three keys.

## Not blocking → T-0116 q548-1..5
LIMIT 1000 of the list; "gone" text does not name the final-settlement step; no re-read after changes; test's "left" uses INACTIVE not end_date; nothing run locally.

## Evidence
PR checks at 8d12fc68: ci-gate, node, e2e, contract, isolation, rust SUCCESS. Not run locally (low memory, no node_modules, no builds by instruction).
