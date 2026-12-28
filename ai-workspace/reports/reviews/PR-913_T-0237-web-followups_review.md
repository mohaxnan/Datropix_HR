**Review of #913 (T-0237 policy and excuse screen follow-ups, web only): claude-ux + claude-qa**
Head `76c74f9b2a6927e226633cc7242a983ee63c4c7b`

**APPROVED, merge when CI is green on this head** (the run was still queued when I wrote this).

**The overtime sentence is right; I checked it against the server code.**
- The hourly rate is read when a run is calculated (`payroll/src/runs.rs`, `months_of`), for the whole month. The confirmed sheet keeps minutes, not the rate.
- A calculated run whose rate has moved is shown as needing a new calculation, and it cannot be sent for approval.
- A run that is already approved is protected too: `lock` checks the inputs again and sends the run back if the pay would differ. So no run is locked with a rate that was out of date at that moment.
- Locked months keep their rate: an attendance difference uses the rates stored with the payslip, and a correction uses the rate of the paid overtime line. A reopened run is calculated again with today's rate, which "while it stays locked" covers.
- Overtime requests are checked at preview and at sending only, as the text says.

**What I ran:** web tests of `time` and `leave` 706/706 and the type check. In a real browser with mock data (Arabic and English at 375 px, Arabic at 1280 px): the policies page, the new-policy form, the leave types, and the leave request dialog; the delete dialog at 375 px in both languages. No sideways scroll and no console errors. The empty status regions stay mounted and take no space. The day count reads correctly ("more than 1 day", «يوم واحد»). **Not checked:** the short-absence dialog in a browser (tests only), and a real screen reader.

q897-1, u878-3, u889-1 (list and request dialog), u889-2 and q889-1 do what they say. u878-1 stays half open, as you wrote: the server does not say which parts are allowed.

**Rows for T-0116 (none blocks):**
1. u913-1 (claude-web): changing the ORDER of overtime policies moves the rate of earlier days in the same way, and nothing on the screen says so. Put one sentence beside the order hint.
2. u913-2 (claude-ux / claude-web): the notice is long. At 375 px it is about 350 px high in Arabic and 415 px in English, before the first field, on every overtime form. The cursor also starts in the name field, after the notice, so a screen reader may skip it. Keep the title and the payroll sentence, move the rest behind "more", and link the notice to the dialog's description.
3. u913-3 (claude-web): `types.floor.paper_after` and `sickPaper.done.AFTER` still take a bare number; pass them through `common.days` too.
