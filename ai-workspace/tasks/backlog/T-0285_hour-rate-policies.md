# T-0285 — Hour rate policies: hours a day per group of employees

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | Named policies with the hours of a day, one of them the default |
| Role | claude-backend → claude-web |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Size | L |
| Depends on | T-0280 S3, ADR-0018 |
| Reviewer | claude-qa |
| Branch | — |
| Created / Started / Done | 2027-01-02 / — / — |
| Source | Build sheet of the pay group settings (private, with claude-orch) |

## Goal
A company with more than one length of working day can price an hour correctly for each group of employees. Today one number holds for the whole company
(`payroll.overtime_day_hours`). This is S5 of T-0280, written out as its own card because it changes pay.

## Scope
- In: policies with a name, hours a day, one default and their employees.
- In: the run, the estimate and the formula variable `hours_in_day` read the policy of the employee.
- In: web: first tab of the attendance policies page: table, form, employees of a policy, delete.
- Out: overtime rates by sort of day (T-0280 S3); working hours of the schedule (attendance).

## Contract draft
`HourPolicy { id, name_ar, name_en|null, hours_minutes, is_default, member_count, version }`; `hours_minutes` whole hours, 180 to 720.

| Call | What |
|---|---|
| `GET /v1/payroll/hour-policies` | all, with `may_change` |
| `POST /v1/payroll/hour-policies` | names, hours, `is_default`, `employee_ids[]` |
| `PUT /v1/payroll/hour-policies/{id}` | the same with `expected_version` |
| `DELETE /v1/payroll/hour-policies/{id}?expected_version=` | its employees go to the default policy; 409 `DEFAULT_POLICY` for the default |
| `GET /v1/payroll/hour-policies/{id}/members` | paged, search by name or number |

409 `NAME_TAKEN`, `HOURS_TAKEN`, `STALE_VERSION`. There is always exactly one default, and it holds everybody who was not placed elsewhere. An employee is in one
policy: adding him takes him out of the other, and the answer says out of which. Read `payroll.run.read`, change `payroll.component.manage`.

## Effect on pay
- The price of an hour is the base ÷ days ÷ hours. Fewer hours make an hour dearer, for overtime and for lateness alike.
- ADR-0018: overtime counts at most 8 hours, also when the policy says 12; lateness and early leave use the real day and never cost more than full wage ÷ 30 ÷ those hours.
- The first policy is made from the company's number of today, and everybody is in it: no amount changes on the day this arrives.
- A change reaches runs that were not sent, marked for a new calculation. A locked run keeps its hours, also after it is reopened.

## Files / areas
- backend: `payroll` (policies, run, estimate, formula variable), `tenancy` (the old setting becomes read only), migration, OpenAPI
- web: `modules/payroll/paySettings`, i18n

## Acceptance and tests
- [ ] One employee with a 6 hour policy and one with a 12 hour policy, same wage, two hours of overtime and one hour of lateness: amounts as worked out by hand in the test.
- [ ] With 12 hours the overtime equals that of 8 hours.
- [ ] After the migration, every run of the test company gives the same amounts as before.
- [ ] Two requests that make a default at the same moment leave one default.
- [ ] An employee is never in two policies; deleting a policy moves its employees to the default.
- [ ] A locked and reopened run keeps the old hours.
- [ ] Tenant isolation on both tables; rights on every call.

## Open questions
- The real day of lateness: the hours of the policy, or the hours of the employee's schedule on that day? ADR-0018 says the real hours of the day. Proposal: the schedule where there is one, else the policy.
- Should a new employee be placed by department by himself? Proposal: no, he starts in the default policy.

## Related
T-0280 S5, T-0251, ADR-0018
