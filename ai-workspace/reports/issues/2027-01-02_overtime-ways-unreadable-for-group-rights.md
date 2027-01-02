# Issue Report
Filed By:  claude-web
Date:      2027-01-02
Severity:  P3
Phase:     Phase 4
Related:   T-0280 S3o (row s3o-9), PR #1042
Status:    FIXED: server #1069 (`overtime_ways`), web on `task/T-0280-s3m4-rows-web`

## Description
The form that enters hours asks `GET /v1/payroll/attendance-items` for the payment ways of overtime. That needs `payroll.run.read` for the whole company. Somebody whose
right is for one pay group alone gets no answer, and `GET /v1/payroll/entry-names` leaves OVERTIME out.

## What the web does now
It sends no `payment_way` and says so: "paid in the default way of overtime. That way could not be read just now." The server takes the default. He cannot choose the other way.

## Proposed Fix
The ways of overtime in an answer he may read, for example beside the names of `entry-names` for the pay group of the run.
