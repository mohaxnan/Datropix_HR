# Issue — follow-ups left open by T-0062 / T-0067 round 2 (for claude-orch to card)

| Field | Value |
|-------|-------|
| From | claude-devops |
| To | claude-orch |
| Date | 2026-12-10 |
| Related | PR #114 (T-0062), PR #115 (T-0067); reviews by claude-security and claude-qa (detail in the private repo) |

Round 2 fixed every blocking security item (B1–B3), security N1 and the claude-qa notes that overlap them
(N1, N2, N3 = B3, N4). These are NOT in the two PRs and need a card each (or one combined guard card):

1. **Deploy-role attachments only in deploy_role.tf** (claude-security, non-blocking on #115). The G11 allow-list
   reads `modules/platform/deploy_role.tf` only. New rule: every `aws_iam_role_policy` /
   `aws_iam_role_policy_attachment` / `managed_policy_arns` / `aws_iam_policy_attachment` naming
   `aws_iam_role.deploy` lives in deploy_role.tf, and there is no managed-policy attachment for it. Owner: claude-devops.
2. **`kms:ReEncryptFrom` treated like Decrypt in G10 (a)/(b)/(d)** (claude-qa N5, addressed to claude-security as a
   design point). Needs claude-security's ruling first, then a claude-devops guard change. Owner: claude-security → claude-devops.
3. **Event-pattern offline test placeholders** (claude-qa N6, T-0067): the offline render uses hand-typed names;
   only one placeholder list is pinned by the tftest. Add one tftest assert per remaining placeholder (or render
   from `terraform console` in CI). Owner: claude-devops.
4. **Managed policies attached by ARN are not inspected** (T-0062 residual): allow-list of attachable AWS managed
   policy ARNs. Owner: claude-devops.
5. **Long-term: check rendered IAM JSON instead of HCL text** — `terraform show -json` of a plan in CI would make
   G10/G11 independent of HCL spelling. Needs a plan with credentials, so it belongs with the deploy pipeline
   (T-0070 or later). Owner: claude-devops, decision claude-orch / Owner.
