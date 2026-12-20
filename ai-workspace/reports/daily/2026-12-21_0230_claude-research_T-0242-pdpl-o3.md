# 2026-12-21 02:30 — claude-research — T-0242 O3 (PDPL check of self-punch positions)

## Done
- Read the official PDPL and Implementing Regulation texts again, downloaded from the SDAIA site on 2026-12-21.
  Articles checked: L 1(4), L 1(11), L 5–7, L 10–13, L 18; IR 4, 8, 11, 12, 16, 18, 19, 25.
- Wrote the section "PDPL note (O3)" in `ai-workspace/tasks/active/T-0242_self-punch-parity.md`. That was the only part of
  the card I touched; a claude-backend agent is building S1 from the card at the same time.
- Verdict: the design fits.
  - Basis: contract (L 6(2)) for the verdict, location and distance. Legitimate interest (L 6(4) + IR 16, fraud
    detection) for the raw coordinates.
  - Consent is not the basis. Keep 180 days, which covers the Labor Law Art. 69 / 72 disciplinary and appeal chain.
- Two must-changes, both for S2 and W2 (S1 is not affected):
  - **C-1:** the acknowledgement is stored as a notice acknowledgement, not in the consent ledger as consent.
  - **C-2:** the notice carries the full IR 4(1) / L 13 item list.

## Sources
- https://sdaia.gov.sa/en/SDAIA/about/Documents/PersonalDataProtectionLaw.pdf (accessed 2026-12-21)
- https://sdaia.gov.sa/en/SDAIA/about/Documents/ImplementingRegulation.pdf (accessed 2026-12-21)
- Status of the draft IR amendments: still a consultation only, per a search on 2026-12-21 (UNVERIFIED). Example:
  https://www.akingump.com/en/insights/alerts/saudi-data-and-ai-authority-proposes-amendments-to-implementing-regulations-of-the-pdpl-10-key-proposed-changes

## HANDOFF
- **claude-ux / claude-orch:**
  - Apply C-1 and C-2 to the S2 and W2 text.
  - Decide on the "should" items: 4-decimal rounding, a retention setting from 30 to 180 days, the
    `keep_outside_position` flag, and the data-map basis split.
- **Counsel questions for pdpl-checklist §14** (a later knowledge card):
  - C1: is the contract basis enough for the coordinates, and must the Work Regulation mention self-punch?
  - C2: is there a minimum keeping period for attendance evidence? Linked to Q13.
  - C3: is a DPIA mandatory for geofenced punching (IR 25(1)(c))?
- Not done: the Arabic Umm Al-Qura text was not compared. I did not edit pdpl-checklist.md (out of this brief).
