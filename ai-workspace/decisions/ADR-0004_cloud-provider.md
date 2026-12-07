# ADR-0004 — Cloud provider (AWS vs Azure, Saudi region)

**Date:** 2026-12-07
**Status:** ACCEPTED — Owner approved 2026-12-07 ("موافق على توصياتك كلها")

## Constraint
Customer data and files must stay in Saudi Arabia (CONSTRAINTS §4, PDPL).

## To be filled by T-0002
Filled by claude-research on 2026-12-07. Full sourced comparison:
`reports/analysis/2026-12-07_cloud-provider.md`. All facts were checked on 2026-12-07.
"UNVERIFIED" means it could not be confirmed.

| Point | AWS (Saudi region) | Azure (Saudi Arabia East) |
|---|---|---|
| Region status | **Not live.** AWS targets December 2026, 3 AZs. It is absent from the AWS region list and from the price list published 2026-12-03. | **Preview**, Dammam, 3 AZs. Saudi prices published (effective 2026-11-01). |
| Managed PostgreSQL | RDS PostgreSQL 14–18, Multi-AZ, automated backups + point-in-time restore. KSA day-one availability UNVERIFIED. | Flexible server, PG 14–18. Point-in-time restore 7–35 days. HA needs General Purpose tier or higher. **Saudi Arabia East is not yet in Microsoft's PostgreSQL region table → UNVERIFIED.** |
| RLS | Works (community PostgreSQL) | Works (community PostgreSQL) |
| Object storage | S3 (it *is* the S3 API) | Blob Storage, **not S3-compatible** (needs an abstraction layer) |
| Keys / secrets | KMS + Secrets Manager (KSA UNVERIFIED) | Key Vault (Saudi prices published) |
| Containers | ECS/Fargate (KSA UNVERIFIED) | **Container Apps: no Saudi prices (demand-driven).** App Service or AKS have Saudi prices. |
| Queue | SQS, or a queue inside PostgreSQL | Service Bus, or a queue inside PostgreSQL |
| Monitoring | CloudWatch ($0.63/GB logs, UAE price) | Log Analytics ($3.29/GB after 5 GB free) |
| Email / SMS in KSA | No in-KSA email confirmed (SES is in UAE/Bahrain). SMS not researched. | No in-KSA email confirmed (ACS email has a UAE data location). SMS not researched. |
| Cost / month: staging | ~$156 (UAE prices as proxy; ~$103 if stopped off-hours) | ~$60 |
| Cost / month: pilot prod, DB HA | ~$311 | ~$572 |
| Cost / month: 10 companies, DB HA | ~$800 | ~$886 |
| Startup credits | Activate: $1k–5k self-funded; up to $200k via a provider Org ID | $1k + $4k self-serve; from $100k via an investor referral |
| KSA certifications (CST class, NCA CCC) | UNVERIFIED | UNVERIFIED |

For reference, these already hold CST Class C in KSA: Google Cloud Dammam (sold only through
CNTXT), Oracle (Jeddah + Riyadh), and Huawei. They matter if we sell to government entities later.

**Recommendation (claude-research): AWS Saudi region, conditional. Fallback: Azure Saudi Arabia East.**

Why AWS:
- Native S3, matching CONSTRAINTS §4.
- Fargate fits the API + 2 workers.
- Cheaper production with HA.
- Larger credits.

Decision gate: before the first staging deploy, confirm that AWS KSA is GA with RDS PostgreSQL
Multi-AZ, S3, KMS, ECS/Fargate, Secrets Manager and CloudWatch. If not, switch to Azure after
confirming PostgreSQL flexible server (zone-redundant HA) is GA in Saudi Arabia East.

Main risks:
- The AWS launch slips or is missing services.
- AWS KSA prices end up ~10% above the UAE proxy.
- KSA CST/NCA status is unknown on both providers.
- Email would leave KSA unless email bodies carry no personal data.

Open questions for the Owner:
1. Allow synthetic-data-only staging in AWS UAE until the KSA region opens?
2. Does Datropix itself need CST registration as a SaaS provider? This is a legal question.

## Decision
_(empty until Owner decides)_

## Decision (Owner, 2026-12-07)
1. Production: **AWS Saudi region**, once live with: RDS PostgreSQL Multi-AZ, S3, KMS, Fargate, Secrets Manager, CloudWatch. Check before the first production-like deploy.
2. Fallback: **Azure Saudi Arabia East** if AWS Saudi is not ready with those services when T-0014 needs it.
3. Until then **staging may run in AWS UAE (me-central-1) with SYNTHETIC data only** — no real personal data ever leaves KSA.
4. Open legal question (does Datropix need CST registration as a SaaS provider?) goes to the lawyer list with T-0003 (private); does not block Phase 1.
