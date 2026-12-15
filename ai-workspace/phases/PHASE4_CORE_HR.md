# PHASE 4 — CORE HR MODULES (in shadow mode next to the existing HR system)

> Strategy ADR-0006 (private): every module first runs IN PARALLEL with the source system using synced
> data (Phase 3), and produces a comparison report (our result vs the source system's) per employee per period.
> Differences are explained (our bug / source bug / rule difference) before any cutover.

> Status: DRAFT — detailed into cards when Phase 2 is accepted.
> Prerequisite: Phase 2 accepted · knowledge/saudi-labor-rules.md reviewed by Owner
> Version 0.1 — 2026-12-07
> Build order, slices and cards: [ROADMAP_CORE_HR.md](ROADMAP_CORE_HR.md) (2026-12-15)

## Objective
A company can run its full monthly HR cycle in the system.

## Module order (dependencies)
```
3A Employees ──┬──▶ 3B Attendance ──┐
               └──▶ 3C Leave ───────┴──▶ 3D Payroll
```

### 3A Employees
Profile (Arabic + English names), national ID / Iqama + expiry (Hijri/Gregorian), contract,
job, department/org structure, manager, documents (S3, Saudi region), status history.
Fields required later by GOSI/Mudad/Qiwa/Muqeem must exist now (from knowledge/gov-integrations.md).

### 3B Attendance
Shifts, check-in/out (web now, mobile in Phase 4), lateness/absence rules, corrections with approval.

### 3C Leave
Leave types & policies per company, balances & accrual per labor rules, requests,
manager/HR approval chain, Hijri/Gregorian calendars, holidays.

### 3D Payroll (highest risk — most tests)
Salary components, allowances, deductions, overtime, GOSI contributions, end-of-service
calculation, payroll run (draft → review → approve → lock), payslips (PDF), bank/WPS file
format prepared, every change audited, locked runs immutable.

### Shadow-mode priority (money/legal risk first)
1. Absence-deduction engine · 2. End-of-service settlement + letter · 3. Bank/IBAN change alert + review
4. Violations & disputes workflow · 5. One canonical employee identity across systems · 6. Document generation

### Scope additions from the reference map
- **Contracts** as a real entity: type, start/end, renewal, probation end → expiry alerts.
- **Document expiry tracking** (Iqama, passport, health certificate…) with renewal alerts — headline feature.
- **Pay groups** (مجموعات الرواتب) per company; history survives re-organization.
- **Loans & advances** (السلف): principal, remaining balance, installment schedule, auto-deduction in payroll.
- **Payroll output**: always a computed NET plus self-describing lines (proration/correction lines
  clearly labeled — never same-name lines told apart by hidden tags).
- **Absence → deduction** computed by the system, with a per-employee "punch-exempt" attribute
  (office/field/remote) and legal caps (verify in T-0006).
- **End-of-service settlement** with a precise termination-reason enum (each reason = different math),
  linked to the clearance request.
- **Requests on the approval engine** (from Phase 2): leave, loan, letter, business trip,
  exit/re-entry visa, asset, clearance, salary update.
- **Custody / assets** (العهد): asset types, holder, status, requests in all states.
- **Disciplinary / violations** (المخالفات والجزاءات): full lifecycle incl. employee dispute + reply.
- **Document generation** (Typst, Arabic): offer letters, resignation forms, investigation records,
  custody sheets, EOS settlement documents — templates per company. (Today: all done by hand.)
- **Proactive alerts engine**: expiries (iqama, health certificate, contracts), bank/IBAN changes,
  pending requests, loan status — delivered in-app + to ClickUp.
- **Reports & analytics**: standard HR reports (headcount, attendance, leave, payroll summary,
  expiries, EOS liability) + export to Excel; comparison reports vs the source system live here too.
- Recruitment/ATS: NOT in the Owner's plan — listed as a candidate for later; Owner decides.

## Acceptance gates
- [ ] Payroll test suite with real-world cases (proration, mid-month join/exit, unpaid leave,
      overtime, end-of-service) — expected values signed off by the Owner
- [ ] Money stored as integers (halalas) — no floating point anywhere
- [ ] Approved payroll runs cannot be edited, only reversed with audit
- [ ] Every module: isolation tests, permission tests, ar/en + RTL, Hijri display
- [ ] claude-qa review APPROVED per module

## Out of scope
Live government API integrations (Phase 6A), mobile (Phase 4).
