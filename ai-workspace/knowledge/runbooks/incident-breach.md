# Runbook — security incident and personal-data breach (PDPL)

Legal basis and sources: `knowledge/pdpl-checklist.md` §8 (rows on 72 h, processor notice, content, NCA,
draft "notify always"). This runbook is the operational side. It is not legal advice; open questions (Q8)
stay with the lawyer.

## Roles
| Who | Role in an incident |
|---|---|
| Owner (@mohmmed) | Incident lead. Decides on notices. Only person who files with SDAIA / tells customers |
| claude-devops | Technical lead: contain, collect evidence, restore |
| claude-security | Scope and root cause; checks the notice facts |
| claude-orch | Keeps the incident log and the timeline; opens follow-up cards |

## The clocks (start at the moment of AWARENESS — write that time down first)
| Situation | Who notifies whom | Deadline |
|---|---|---|
| Our own data as **controller** (our users, our staff) | Datropix → SDAIA (National Data Governance Platform) | **72 hours** |
| Tenant data — we are **processor** | Datropix → the tenant (controller) | **without undue delay**; internal target **24 h** (DPA, to confirm with lawyer — Q8) |
| Tenant data — the tenant is controller | Tenant → SDAIA within 72 h; we give them the facts below | their 72 h runs from their awareness — so our 24 h matters |
| Harm to people possible | Controller → affected people, simple language, with advice | without undue delay |
| Cyber incident in scope of NCA rules | → NCA, in addition (separate duty) | per NCA rules |

Draft regulation (pdpl-checklist §8, marked DRAFT) removes the harm threshold: plan to **notify every breach**.
A leaked connector session/key is a breach of that tenant's HR data (checklist §8, last row).

## Severity
- **S1** personal data confirmed or likely exposed/changed/destroyed, or any production secret leaked → all steps, clocks run.
- **S2** security control failed but no sign of data access (e.g. public bucket with no access log hits) → all steps; notice decision documented.
- **S3** staging only (synthetic data) → contain + fix; no notice (no real personal data there). Still logged.

## Steps
1. **Record** (minute 0): awareness time (UTC and Riyadh), who found it, how. Open an incident file in the
   PRIVATE repo (`incidents/YYYY-MM-DD-<slug>.md`) — never in this public repo, never with personal data in chat.
2. **Contain** (first hour), without destroying evidence:
   - Leaked key/secret → rotate it now (Secrets Manager new value + force new deployment); revoke sessions.
   - Database credential (any DB URL, the RDS master secret, or a host that held one) → rotate the RDS master
     secret (Secrets Manager "rotate now") **and** the three app DB URLs (`app/database-url`,
     `app/worker-database-url`, `app/migrator-database-url`: new role passwords, new secret values), then force a new
     deployment of api + worker. Same steps as the break-glass runbook's "afterwards" list.
   - Connector credential → disconnect the connector (deletes the stored session, CONSTRAINTS §5.18).
   - Compromised IAM principal → disable access keys / detach policies; do NOT delete the user yet.
   - Exposed bucket/endpoint → block public access / scale to 0.
3. **Preserve evidence**: CloudTrail (90-day event history + trail bucket), VPC flow logs, ALB/API/RDS logs.
   Raise log retention for the affected groups; snapshot the DB (manual snapshot, same region).
4. **Scope** (by hour 24): what data categories, which tenants, how many people, time window, still ongoing?
   Use audit log + CloudTrail + DB logs. Write "unknown" where unknown — late information is allowed with reasons.
5. **Notify** per the clock table. The notice holds (IR 24(1)): description, date/time of the incident and of discovery,
   data categories, number of people, risks, measures taken / planned, whether the people were told, contact point.
   Keep a copy of every notice sent and its time.
6. **Recover**: fix the cause, restore data if needed (`db-restore.md`), verify isolation (RLS) and secrets.
7. **Close** (within 14 days): post-incident review — timeline, root cause, what alerted (or why nothing did),
   new cards for fixes. Keep the incident file and notices (IR 24(2)-(3)).

## Timeline template (copy into the private incident file)
```
Awareness:          <UTC> / <Riyadh>   by <who>   via <alert / report / ...>
Contained:          <time>  how:
Tenants affected:   <count / ids in private file only>
People affected:    <number or estimate or unknown>
Data categories:    <e.g. names, salaries, national ID>
Processor notice:   <time sent to each tenant>      (target ≤ 24 h)
SDAIA notice:       <time filed / filed by tenant>  (≤ 72 h)
People notified:    <time, channel>
Closed:             <time>   review: <link>
```

## Practise
Tabletop exercise once before Phase 3 (real pilot data) and yearly after: pick a scenario
(leaked DB URL, tenant A sees tenant B's data, lost laptop with a dump) and walk these steps with a clock.
