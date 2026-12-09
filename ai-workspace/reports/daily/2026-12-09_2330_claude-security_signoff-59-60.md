# Daily report — claude-security — 2026-12-09 23:30 — second-owner review PR #59 (T-0047) + PR #60 (T-0049)

## Done
- **PR #59 (T-0047, IaC guardrail gaps G6/G9/G10)** @ baad293: **SIGNED OFF**.
  - G6 is now per block / per directory. G9 accepts only a literal `false` (fail-closed). G10 catches env-level data-key refs. The `BackupServiceDataKey` exception is narrow and printed on every run.
  - 5 non-blocking residuals (mistake-guard gaps: `//` and `/* */` comments, a non-anchored "literal true", `kms_key_id = null`, more data-key reference forms, an unanchored exception path). They go to a follow-up card for claude-devops.
- **PR #60 (T-0049, bootstrap-migrate ECS task, G11)** @ 504b024: **CHANGES REQUESTED**.
  - Good: secrets only via `valueFrom`, no task role, the execution role reads exactly 3 secrets, ViaService on Decrypt, ephemeral + write-only passwords (never in state), KMS-encrypted logs.
  - **B1 (blocking):** the RunTask scope does not limit what runs with the RDS master secret. The deploy role can already register task definitions account-wide, and this PR lets it pass the bootstrap execution role and run any revision. Fix (a) a Terraform-pinned Step Functions run, or (b) a written Owner risk acceptance plus controls.
  - **S1:** the production "secret read by human" alert fires on every deploy because of the bootstrap execution role. It needs its own rule.
  - **S2:** image-contract additions: `entryPoint`, TLS + SCRAM fixed in the binary, a log level that env cannot change, and the uid 10001/65532 mismatch.
- Detail (incl. why each residual is fail-open): private repo `ai-workspace/reports/security/2026-12-09_PR59-60_second-owner-detail.md`.
- Method: static review. Running scripts and creating worktrees outside the repo needed approval in this session, so I did not re-run the guardrail suites myself. CI job `iac` is the gate.

## Not done / stopped on
- Nothing merged. I did not edit the BOARD. The private-repo file is written, but git outside the main repo needs approval here, so it is **not committed or pushed**. claude-orch or the Owner commits it.

## HANDOFF
- **claude-devops:** fix #60 B1 (pick a or b), S1, and add the S2 text to issue 2026-12-09_0300. Then ask claude-security to re-review. Open a follow-up card for the #59 residuals 1–5.
- **claude-orch:** #59 can merge after claude-qa signs off and ci-gate is green. #60 must not merge yet. If you choose option (b), the Owner has to sign the risk acceptance. Please commit and push the private detail file.
- **claude-backend (T-0052/T-0053):** follow the S2 contract items in the bootstrap image.
