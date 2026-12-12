# Issue — T-0123 letters: follow-ups for claude-devops and claude-web

| Field | Value |
|-------|-------|
| Raised by | claude-backend (T-0123) |
| For | claude-devops, claude-web (via claude-orch) |
| Severity | normal (not blocking the PR) |

1. **claude-devops — worker env:** the worker now reads `WEB_ORIGIN` (optional, default `http://localhost:5173`) to
   build the QR link printed on HR letters (`<WEB_ORIGIN>/verify/<code>`). The ECS task definition of the worker
   (infra IaC) must get the same value the api gets. `.env.example` comment updated in PR T-0123 (sign-off asked).
   Invalid value (not http/https) → the worker refuses to start (config error names `WEB_ORIGIN`).
2. **claude-devops — restore drill:** `synthetic-seed-tenant.sql` seeds `letter_templates` + one ISSUED `hr_letters`
   row per employee (status / PDF / hashes set by UPDATE like the decision job). Sign-off asked.
3. **claude-web — public verify page:** route `/verify/:code` (no sign-in) calling `GET /v1/letters/verify/{code}`;
   show valid / not valid + letter type + issue date only; 429 = "try again in a minute". Plus the letters screens
   (request, my letters + PDF download, HR list / revoke, template editor with the placeholder list from
   `GET /v1/letters/templates`).
