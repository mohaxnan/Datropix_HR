-- Read-only check (T-0188): built-in approval requests whose facts are not those of their record.
-- Built-in requests start from their module, which writes its record and the request together.
--
-- Run by hand by an operator; the server never runs it and it changes nothing. One company at a time (the tables are
-- under FORCE ROW LEVEL SECURITY), with the app_migrator login, in a READ ONLY transaction (bash):
--
--   psql "$DATABASE_MIGRATOR_URL" -At -c 'SELECT id FROM tenants ORDER BY id' | while read -r company; do
--     psql "$DATABASE_MIGRATOR_URL" -v ON_ERROR_STOP=1 -v company="$company" <<'SQL'
--       \echo company :company
--       BEGIN READ ONLY;
--       SELECT set_config('app.tenant_id', :'company', true) \g /dev/null
--       \i backend/bins/api/ops/builtin_request_facts.sql
--       ROLLBACK;
--   SQL
--   done
--
-- No row = every built-in request says what its record says. A row shows ids, codes and the NAMES of the facts, never a
-- value. `finding`:
--   DIFFERENT_FACTS  the record of this request says something else for `fact_keys`, or the request has a fact its
--                    module does not send;
--   OTHER_REQUEST    the record exists but belongs to another request; `fact_keys` compares the two. Expected for a
--                    payroll run that was returned and sent again (T-0185: the older request stays as history);
--   NO_RECORD        no record of the module belongs to this request.
-- Not compared, because the record does not keep them: a loan's installment_share_bp, its band (T-0233b) and warnings
-- (the values of the request day), the legal entity names of a payroll run and its figures beside the totals (above half,
-- earlier salaries, outside the run), the legal entity names and the number of
-- people of an attendance sheet review, whether a changed day of a leave was in a locked pay run when the change was sent
-- (pay_may_differ), and the answers to extra form fields (f1, f2 …).
-- A payroll request sent before T-0185 has no gross_total / deduction_total: both are listed for it.
-- A loan request sent before T-0194 has no first_month, one before T-0279 S3 no monthly_amount (the largest installment of
-- the schedule as sent): that alone is not listed; a wrong value is.
-- A loan change keeps what its approver was shown in its own record (`payload.facts`, T-0193; older ones have none).
-- A leave of a private type version carries `leave_type_code` = 'private' (T-0178 R8, T-0248 s592-5): compared so.
-- A new built-in type must be added to `record` (test: permission_matrix.rs).
WITH record AS (
    SELECT 'loan' AS type_code, id, approval_request_id,
           jsonb_build_object('kind', kind, 'principal', principal, 'installment_count', installment_count,
                              'first_month', to_char(first_month, 'YYYY-MM'),
                              'monthly_amount', (SELECT max(i.amount) FROM loan_installments i
                                                 WHERE i.tenant_id = loans.tenant_id AND i.loan_id = loans.id
                                                   AND i.schedule_version = 1)) AS facts
    FROM loans
    UNION ALL
    SELECT 'loan_change', id, approval_request_id,
           coalesce(payload -> 'facts', '{}'::jsonb) || jsonb_build_object('kind', kind, 'loan_id', loan_id)
    FROM loan_change_requests
    UNION ALL
    SELECT 'eos_settlement', id, approval_request_id,
           -- T-0290 S-G: what somebody set by hand, each only when there is one. `calculation` holds the calculated amount only
           -- beside another one.
           jsonb_strip_nulls(jsonb_build_object(
               'termination_type', termination_type, 'service_days', service_days, 'net_amount', net_amount,
               'award_calculated', calculation -> 'award_calculated',
               'award_edited', CASE WHEN calculation ? 'award_calculated' THEN award_amount END,
               'award_below_calculated',
                   NULLIF(greatest((calculation ->> 'award_calculated')::bigint - award_amount, 0), 0),
               'leave_calculated', calculation -> 'leave_calculated',
               'leave_edited', CASE WHEN calculation ? 'leave_calculated' THEN leave_encashment END,
               'leave_below_calculated',
                   NULLIF(greatest((calculation ->> 'leave_calculated')::bigint - leave_encashment, 0), 0),
               -- T-0290 S-B: what a formula of the pay group gave where the rules pay more, and how many could not be worked out. The one of
               -- Art. 77 pays nothing while the amount of the contract is typed.
               'award_by_formula', (SELECT f -> 'amount' FROM jsonb_array_elements(coalesce(calculation -> 'formulas', '[]')) AS f
                   WHERE (f ->> 'raised')::boolean AND f ->> 'formula' IN ('AWARD', 'RESIGNATION_AWARD') LIMIT 1),
               'award_raised_to_rules', (SELECT f -> 'by_rules' FROM jsonb_array_elements(coalesce(calculation -> 'formulas', '[]')) AS f
                   WHERE (f ->> 'raised')::boolean AND f ->> 'formula' IN ('AWARD', 'RESIGNATION_AWARD') LIMIT 1),
               'leave_by_formula', (SELECT f -> 'amount' FROM jsonb_array_elements(coalesce(calculation -> 'formulas', '[]')) AS f
                   WHERE (f ->> 'raised')::boolean AND f ->> 'formula' IN ('LEAVE_BALANCE') LIMIT 1),
               'leave_raised_to_rules', (SELECT f -> 'by_rules' FROM jsonb_array_elements(coalesce(calculation -> 'formulas', '[]')) AS f
                   WHERE (f ->> 'raised')::boolean AND f ->> 'formula' IN ('LEAVE_BALANCE') LIMIT 1),
               'compensation_by_formula', (SELECT f -> 'amount' FROM jsonb_array_elements(coalesce(calculation -> 'formulas', '[]')) AS f
                   WHERE (f ->> 'raised')::boolean AND f ->> 'formula' IN ('ART_77') AND contract_compensation IS NULL LIMIT 1),
               'compensation_raised_to_rules', (SELECT f -> 'by_rules' FROM jsonb_array_elements(coalesce(calculation -> 'formulas', '[]')) AS f
                   WHERE (f ->> 'raised')::boolean AND f ->> 'formula' IN ('ART_77') AND contract_compensation IS NULL LIMIT 1),
               'formulas_not_worked_out', NULLIF((SELECT count(*) FROM jsonb_array_elements(coalesce(calculation -> 'formulas', '[]')) AS f
                   WHERE f ->> 'problem' IS NOT NULL AND NOT (f ->> 'formula' = 'ART_77' AND contract_compensation IS NOT NULL)), 0),
               'settlement_additions', NULLIF(additions_total, 0),
               -- T-0290 (0181): additions that are paid by hand outside it.
               'settlement_additions_outside', (SELECT sum(x.amount)::bigint FROM eos_settlement_entries AS x
                   WHERE x.tenant_id = s.tenant_id AND x.settlement_id = s.id AND x.payment_way = 'OUTSIDE_RUN'),
               'settlement_deductions', NULLIF(deductions_total, 0),
               -- T-0290: the changed attendance days of closed months, and those HR left out.
               'attendance_to_pay', NULLIF(attendance_to_pay, 0),
               'attendance_to_take', NULLIF(attendance_to_take, 0),
               'attendance_days_left_out', NULLIF(a.days, 0),
               'attendance_left_out_to_pay', NULLIF(a.to_pay, 0),
               'attendance_left_out_to_take', NULLIF(a.to_take, 0),
               -- T-0290 S-F1: the last salary, how many of its months HR left to a payroll run, and how many were skipped without a word.
               'salary_to_pay', NULLIF(salary_to_pay, 0),
               'salary_to_take', NULLIF(salary_to_take, 0),
               'salary_months_left_out', NULLIF((SELECT count(*) FROM jsonb_array_elements(coalesce(calculation -> 'salary', '[]')) AS o
                   WHERE o ->> 'decision' = 'LEAVE_OUT'), 0),
               'salary_months_skipped', NULLIF((SELECT count(*) FROM jsonb_array_elements(coalesce(calculation -> 'salary', '[]')) AS o
                   WHERE o ->> 'state' = 'SKIPPED' AND o ->> 'decision' IS NULL), 0),
               -- T-0326: the days of its dismissed attendance sheet, and the overtime that is in no amount (`settlement_sheets::facts_of`).
               'sheet_days_left_out', NULLIF(w.days, 0),
               'sheet_overtime_unpaid_minutes', NULLIF(w.of_months + CASE WHEN w.said THEN 0 ELSE w.of_sheet END, 0),
               -- T-0280 S7: the months before, as they were answered when it was sent.
               'earlier_months_paid_less', NULLIF(m.paid_less, 0),
               'earlier_months_in_settlement', NULLIF(m.in_settlement, 0),
               'earlier_months_paid_outside', NULLIF(m.paid_outside, 0)))
    FROM eos_settlements AS s
    CROSS JOIN LATERAL (
        SELECT coalesce(sum(greatest(e.known - e.paid, 0)), 0)::bigint AS paid_less,
               coalesce(sum(e.months) FILTER (WHERE e.paid IS NOT NULL), 0)::bigint AS in_settlement,
               coalesce(sum(e.months) FILTER (WHERE e.paid IS NULL), 0)::bigint AS paid_outside
        FROM (SELECT x.amount AS paid, count(*) AS months,
                     sum((SELECT p.amount FROM payroll_late_joiners AS p
                          WHERE p.tenant_id = j.tenant_id AND p.employee_id = j.employee_id AND p.month_start = j.month_start
                            AND p.decision = 'PAY' ORDER BY p.decided_at DESC, p.id DESC LIMIT 1)) AS known
              FROM payroll_late_joiners AS j
              JOIN eos_settlements AS o ON o.tenant_id = j.tenant_id AND o.id = j.settlement_id
              LEFT JOIN eos_settlement_entries AS x ON x.tenant_id = j.tenant_id AND x.id = j.settlement_entry_id
              WHERE j.tenant_id = s.tenant_id AND j.employee_id = s.employee_id AND (o.id = s.id OR o.status = 'CANCELLED')
                AND j.decided_at <= s.submitted_at AND (j.taken_back_at IS NULL OR j.taken_back_at > s.submitted_at)
              GROUP BY j.settlement_entry_id, x.amount) AS e) AS m
    CROSS JOIN LATERAL (
        SELECT count(*)::bigint AS days,
               coalesce(sum(greatest((l ->> 'amount')::bigint, 0)), 0)::bigint AS to_pay,
               coalesce(sum(greatest(-(l ->> 'amount')::bigint, 0)), 0)::bigint AS to_take
        FROM jsonb_array_elements(coalesce(s.calculation -> 'attendance', '[]')) AS l WHERE l ->> 'state' = 'LEFT_OUT') AS a
    -- As its sheet stood when it was sent: one that was decided later is said by the settlement itself.
    CROSS JOIN LATERAL (
        SELECT coalesce((n.left_out ->> 'days')::bigint, 0) AS days,
               coalesce((n.left_out ->> 'overtime_approved_minutes')::bigint + (n.left_out ->> 'overtime_waiting_minutes')::bigint, 0) AS of_sheet,
               q.of_months, q.said
        FROM (SELECT coalesce(sum((o ->> 'overtime_unpaid_minutes')::bigint), 0)::bigint AS of_months,
                     coalesce(bool_or(o ->> 'attendance' IN ('LEFT_OUT', 'NOT_REVIEWED', 'RECORDS')), false) AS said
              FROM jsonb_array_elements(coalesce(s.calculation -> 'salary', '[]')) AS o WHERE (o ->> 'counts')::boolean) AS q
        LEFT JOIN LATERAL (
            SELECT CASE WHEN x.last_day = s.last_working_day AND x.decided_at <= s.submitted_at THEN x.left_out END AS left_out
            FROM eos_settlement_sheets AS x WHERE x.tenant_id = s.tenant_id AND x.settlement_id = s.id
            ORDER BY x.asked_at DESC, x.id DESC LIMIT 1) AS n ON true) AS w
    UNION ALL
    SELECT 'payroll_run', id, approval_request_id,
           jsonb_build_object('month', to_char(period_start, 'YYYY-MM'), 'employee_count', employee_count,
                              'gross_total', gross_total, 'deduction_total', deduction_total, 'net_total', net_total)
    FROM payroll_runs
    UNION ALL
    SELECT 'leave', r.id, r.approval_request_id,
           jsonb_build_object('leave_type_code', CASE WHEN t.private THEN 'private' ELSE r.leave_type_code END,
                              -- T-0153: a leave whose dates were changed since was asked for with the days of its first version.
                              'days', coalesce((SELECT h.days FROM leave_requests h
                                                WHERE h.tenant_id = r.tenant_id AND h.history_of_leave_id = r.id
                                                ORDER BY h.decided_at LIMIT 1), r.days))
    FROM leave_requests r
    JOIN leave_types t ON t.tenant_id = r.tenant_id AND t.id = r.leave_type_id
    UNION ALL
    -- T-0153: dates, not hundredths (a half day is one date). Once approved, the row keeps the days that were applied: a holiday confirmed in
    -- between makes them differ from the request, and the difference is listed.
    SELECT 'leave_change', c.id, c.approval_request_id,
           jsonb_strip_nulls(jsonb_build_object(
               'leave_request_id', c.leave_request_id, 'kind', c.kind,
               'leave_type_code', CASE WHEN t.private THEN 'private' ELSE r.leave_type_code END,
               'days', (abs(c.days_change_x100) + 99) / 100, 'start_date', r.start_date,
               'end_date_before', c.end_date_before, 'end_date_after', c.end_date_after, 'return_date', c.return_date))
    FROM leave_changes c
    JOIN leave_requests r ON r.tenant_id = c.tenant_id AND r.id = c.leave_request_id
    JOIN leave_types t ON t.tenant_id = r.tenant_id AND t.id = r.leave_type_id
    UNION ALL
    SELECT 'attendance_correction', id, approval_request_id, jsonb_build_object('work_date', work_date)
    FROM time_corrections
    UNION ALL
    SELECT 'short_absence', id, approval_request_id,
           jsonb_strip_nulls(jsonb_build_object(
               'work_date', work_date, 'from_time', to_char(starts_at AT TIME ZONE 'Asia/Riyadh', 'HH24:MI'),
               'to_time', to_char(ends_at AT TIME ZONE 'Asia/Riyadh', 'HH24:MI'), 'minutes', minutes,
               'month_minutes', month_minutes, 'limit_minutes', limit_minutes))
    FROM time_short_absences
    UNION ALL
    SELECT 'overtime_request', id, approval_request_id,
           jsonb_strip_nulls(jsonb_build_object('work_date', work_date, 'minutes', minutes,
                                                'worked_minutes', worked_minutes))
    FROM time_overtime_requests
    UNION ALL
    SELECT 'business_trip', t.id, t.approval_request_id,
           jsonb_strip_nulls(jsonb_build_object(
               'city', c.name, 'first_day', t.first_day, 'last_day', t.last_day, 'days', t.last_day - t.first_day + 1,
               'allowances', nullif(concat_ws(',', CASE WHEN t.accommodation THEN 'ACCOMMODATION' END,
                                              CASE WHEN t.transport THEN 'TRANSPORT' END, CASE WHEN t.food THEN 'FOOD' END), '')))
    FROM payroll_trips t
    JOIN payroll_trip_cities c ON c.tenant_id = t.tenant_id AND c.id = t.city_id
    UNION ALL
    SELECT 'flight_ticket', id, approval_request_id,
           jsonb_build_object('ticket_year', year, 'ticket_count', family_members + 1, 'family_members', family_members)
    FROM payroll_ticket_requests
    UNION ALL
    SELECT 'letter', id, approval_request_id, jsonb_build_object('letter_type', letter_type, 'language', language)
    FROM hr_letters
    UNION ALL
    SELECT 'discipline_penalty', id, approval_request_id,
           jsonb_build_object('violation_code', violation_code, 'occurrence', occurrence, 'penalty_kind', penalty_kind,
                              'deduction_amount', deduction_amount)
    FROM discipline_violations
    UNION ALL
    SELECT 'violation_report', id, approval_request_id,
           jsonb_strip_nulls(jsonb_build_object('violation_code', violation_code, 'severity', severity))
    FROM discipline_reports
    UNION ALL
    SELECT 'custody_request', r.id, r.approval_request_id, jsonb_build_object('kind', r.kind, 'category', t.category)
    FROM custody_requests r
    JOIN custody_types t ON t.tenant_id = r.tenant_id AND t.id = r.type_id
    UNION ALL
    -- A phone binding request (T-0242 S3); a phone bound on its first request has no approval request.
    SELECT 'time.device_binding', id, approval_request_id,
           jsonb_strip_nulls(jsonb_build_object('platform', platform, 'label', label))
    FROM time_devices
    WHERE approval_request_id IS NOT NULL
    UNION ALL
    -- A monthly sheet sent for review (T-0244 S6): the record is the sheet, the request is kept by the version it
    -- reviewed. A sheet that was returned and confirmed again has one request per version.
    SELECT 'attendance_review', v.sheet_id, v.review_request_id,
           jsonb_build_object('month', to_char(s.month, 'YYYY-MM'))
    FROM time_sheet_versions v
    JOIN time_sheets s ON s.tenant_id = v.tenant_id AND s.id = v.sheet_id
    WHERE v.review_request_id IS NOT NULL
    UNION ALL
    -- The employee's own resignation request (T-0257 S1). Its reason stays on the record: it is never a fact.
    SELECT 'resignation', id, approval_request_id,
           jsonb_build_object('last_working_day', last_working_day,
                              'notice_required_days', notice_required_days, 'notice_given_days', notice_given_days,
                              'notice_shortfall_days', notice_shortfall_days)
    FROM resignation_requests
),
not_compared (type_code, fact_key) AS (
    VALUES ('loan', 'installment_share_bp'), ('loan', 'installment_share_band'), ('loan', 'warnings'),
           ('leave_change', 'pay_may_differ'),
           ('payroll_run', 'legal_entity_name_ar'), ('payroll_run', 'legal_entity_name_en'),
           ('payroll_run', 'left_out_people'), ('payroll_run', 'paid_net_total'),
           ('payroll_run', 'above_half_count'), ('payroll_run', 'above_half_total'),
           ('payroll_run', 'earlier_salary_people'), ('payroll_run', 'earlier_salary_total'),
           ('payroll_run', 'outside_run_people'), ('payroll_run', 'outside_run_total'),
           ('payroll_run', 'attendance_left_out_people'), ('payroll_run', 'attendance_left_out_days'),
           ('payroll_run', 'attendance_unconfirmed_people'), ('payroll_run', 'attendance_unconfirmed_sheets'),
           ('payroll_run', 'attendance_unconfirmed_overtime_minutes'), ('payroll_run', 'raises_without_past_count'),
           ('payroll_run', 'outside_run_excess_people'), ('payroll_run', 'outside_run_excess'),
           -- As they were when it was asked for: the hire date can be corrected, a run can be locked later.
           ('flight_ticket', 'hire_date'), ('flight_ticket', 'ticket_paid_this_year'),
           ('attendance_review', 'legal_entity_name_ar'), ('attendance_review', 'legal_entity_name_en'),
           ('attendance_review', 'employee_count'), ('attendance_review', 'pay_group_name_ar'),
           ('attendance_review', 'pay_group_name_en'), ('attendance_review', 'left_out'),
           ('attendance_review', 'days_with_punches')
),
builtin_request AS (
    SELECT r.id, r.entity_ref, r.facts, r.status, r.submitted_at, t.code AS type_code
    FROM approval_requests r
    JOIN approval_request_types t ON t.tenant_id = r.tenant_id AND t.id = r.request_type_id
    WHERE t.module IS NOT NULL OR t.code IN (SELECT type_code FROM record)
)
SELECT q.id AS request_id, q.type_code, q.status, q.submitted_at, coalesce(own.id, named.id) AS record_id,
       CASE WHEN own.id IS NOT NULL THEN 'DIFFERENT_FACTS'
            WHEN named.id IS NOT NULL THEN 'OTHER_REQUEST'
            ELSE 'NO_RECORD' END AS finding,
       compared.fact_keys
FROM builtin_request q
LEFT JOIN record own ON own.type_code = q.type_code AND own.approval_request_id = q.id
LEFT JOIN record named ON named.type_code = q.type_code AND named.id = q.entity_ref
CROSS JOIN LATERAL (
    SELECT ARRAY(
        SELECT k.fact_key
        FROM jsonb_object_keys(q.facts || coalesce(own.facts, named.facts)) AS k (fact_key)
        WHERE (q.facts -> k.fact_key) IS DISTINCT FROM (coalesce(own.facts, named.facts) -> k.fact_key)
          AND k.fact_key !~ '^f[0-9]+$'
          AND NOT (q.type_code = 'loan' AND k.fact_key IN ('first_month', 'monthly_amount')
                   AND NOT q.facts ? k.fact_key)
          AND (q.type_code, k.fact_key) NOT IN (SELECT n.type_code, n.fact_key FROM not_compared n)
        ORDER BY k.fact_key
    ) AS fact_keys
) AS compared
WHERE own.id IS NULL OR cardinality(compared.fact_keys) > 0
ORDER BY q.submitted_at, q.id;
