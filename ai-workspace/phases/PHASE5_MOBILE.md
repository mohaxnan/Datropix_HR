# PHASE 5 — MOBILE APP (React Native + Expo)

> Status: DRAFT — detailed when Phase 3B/3C are accepted (can start before payroll is done).
> Version 0.1 — 2026-12-07

## Objective
Employees, managers and HR do daily actions from the phone — role-based, not a copy of the website.

## Deliverables (planned)
| Role | Screens |
|------|---------|
| Employee | Attendance check-in/out, leave requests & balance, payslips, general requests |
| Manager | Approvals inbox, team reports |
| HR | Most daily operations (no heavy setup — payroll setup and integrations stay on web) |

Plus: login (+SSO), ar/en + RTL, Hijri dates, push notifications, offline queue for
attendance and forms (sync on reconnect, idempotent — no duplicates), generated API
client from the same OpenAPI contract.

## Acceptance gates
- [ ] Offline check-in → reconnect → exactly one record server-side
- [ ] Each role sees only its menu; backend still enforces permissions
- [ ] iOS + Android builds produced (EAS) and installed on real devices
- [ ] claude-qa review APPROVED

## Out of scope
QR/document scanning (Phase 6B), AI assistant (6C).
