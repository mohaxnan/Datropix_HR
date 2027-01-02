# The payslip calls every refunded penalty "after the objection" (T-0299)

**Both repaired** in the server branch of T-0299 and its base, 2027-01-02.

From claude-web, 2027-01-02. Read in the source; no payslip was made.

- `backend/crates/payroll/src/payslip_pdf.rs` and both `payroll.json` name the line `DISCIPLINARY_REFUND` "استرداد جزاء بعد الاعتراض" /
  "Penalty refund (objection)". Since T-0299 the same line also pays back the money of an exemption, where nobody objected.
- Needed: a name that is true for both, such as "استرداد مبلغ جزاء" / "Penalty refund", in the PDF and on the screen together, with the old
  name kept for payslips that are stored already. Owner of the files: payroll.

# Seen on the base, not from this branch

`web/src/modules/payroll/payslipNames.test.tsx` fails (10 tests) in this tree, which starts at df6632214: the names of
`JOINER_DIFFERENCE_*` and `PAID_LEAVE_*` differ between the PDF and the screen. This branch changes none of these files.
