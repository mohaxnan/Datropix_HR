# VISION — Datropix HR

Source: the Owner's plan document (private repo) (2026-12-07).
This file is the English working summary for agents. If it ever disagrees with the
Owner's document, the Owner's document wins — file an issue.

---

## The idea

A cloud HR system for companies in Saudi Arabia — stronger and more stable than
today's options. Each company subscribes and gets its own space; its data is fully isolated
from every other company. Built with Claude Code; all code is owned and controlled by us.

## Who uses it

| Role | Web | Mobile |
|------|-----|--------|
| Employee | Self-service | Attendance, leave, payslip, requests |
| Manager | Team view, approvals | Approvals, team reports |
| HR staff | Everything daily + heavy setup | Most daily work |
| Company admin | Company settings, users, roles | — |
| Platform admin (us) | Tenant management | — |

Heavy configuration (payroll setup, integration setup) stays on the web only.

## Product pillars

1. **Core HR:** employees, attendance, leave, payroll.
2. **Mobile app:** role-based (not a copy of the website), offline-capable.
3. **AI assistant:** understands the request, navigates, highlights the right button
   (driver.js), pre-fills forms. The user always makes the final click. Same permissions
   as the user. Answers from the user guide only.
4. **Paper forms with QR:** the system issues a PDF (Typst) with a QR code holding a random
   ID. Filled paper is photographed (Expo + document scanner) or scanned (backend rxing)
   and filed automatically. AI pre-reads fields; a human confirms. Processing runs in a
   background queue. Useful for field sites, workers without smartphones, custody
   handover, external parties, disciplinary records, clearance, safety checklists.
   Elsewhere: digital on-screen signature.
5. **Saudi-first essentials from day one:** government integrations planned (Mudad,
   GOSI, Qiwa, Muqeem), audit log, offline mobile, Hijri + Gregorian, Arabic + English,
   PDPL compliance, SSO with Microsoft and Google for large companies.
6. **Migration from Jisr:** via the customer's API key with consent (never their password),
   read-only key preferred, not stored after migration. Excel import with AI column
   mapping as fallback. Summary (employee count, balances, salaries) approved by the
   customer before go-live. Free migration service done by our team.
   Legal review of Jisr API terms + lawyer consultation BEFORE building it.

## Stability philosophy

Stability comes from correct design and tests, not from the language alone:
tests for every feature (payroll first), CI gate on all tests, separate staging,
monitoring with alerts, daily DB backups.

## Strategy (ADR-0006, private)

- First company: a pilot manufacturing company. Target market: factories.
- Start as a companion to the company's existing HR system: connect it + ClickUp + Google Drive,
  show everything in one place, run our calculations side by side and compare.
- A company can switch modules to Datropix HR once results match. Then offer it to other companies.

## Name

Not decided. Checked so far: كوادر (taken — Kwadr), سند (competitor SANAD HR),
ركيزة (no HR product found; rakeeza.com / rakeeza.sa availability unconfirmed).
Unchecked candidates: بُنيان، صَرح، نَواة، دَوام، فَزعة، عَون، دَرب، رُكن، نَهج، Kadro، Corevo.
Check method: Google + "HR" → App Store / Google Play → domain (GoDaddy, nic.sa) →
Saudi Authority for Intellectual Property trademark database.
Until decided, the codename is **Datropix HR**; code identifiers must not hardcode a
product name (use config / a single constant).
