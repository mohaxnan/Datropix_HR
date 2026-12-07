# T-0002 — Cloud provider comparison: AWS vs Azure in a Saudi region

**Author:** claude-research · **Date:** 2026-12-07 · **Card:** T-0002 · **Feeds:** ADR-0004
**Goal (one line):** give the Owner a sourced, dated comparison of AWS vs Azure *inside Saudi Arabia*
so he can decide ADR-0004.

All sources accessed **2026-12-07** unless marked otherwise. `UNVERIFIED` = I could not confirm it
from a primary or reliable source today. Prices are list prices in USD, before tax and discounts.

---

## 0. Bottom line (read this if nothing else)

1. **Neither provider is fully ready in KSA today.**
   - **Azure "Saudi Arabia East" (Dammam, 3 AZs)** is listed by Microsoft as **preview** and has
     **Saudi prices published since 2026-11-01**. But two services we need are not confirmed there:
     Azure Container Apps (no Saudi prices; Microsoft says it is "demand-driven") and managed
     PostgreSQL (Saudi is missing from Microsoft's PostgreSQL region table, and there is no Saudi
     storage price for it).
   - **AWS Saudi region** is **not live**. AWS's region page and its price list (published
     2026-12-03) do not include it. AWS says it will launch in **December 2026** with 3 AZs. Its
     service list and prices are not published yet.
2. **Recommendation: AWS (Saudi region). This only holds if the region actually opens with the core
   services (§6). Azure Saudi Arabia East is the named fallback.**
   - AWS matches the locked stack natively: S3 is the "S3-compatible" API; Fargate runs our 3
     containers; Multi-AZ PostgreSQL is cheaper for small sizes.
   - AWS is cheaper at every size we modelled.
   - AWS startup credits are larger (up to $200k vs up to $100k).
3. **Monthly cost (rough):**

   | Size | AWS | Azure |
   |---|---|---|
   | Staging | ~$156 | ~$60 |
   | Pilot production (1 company, database HA) | ~$311 | ~$572 |
   | 10 companies (database HA) | ~$800 | ~$886 |

   The AWS figures use **UAE prices**, because Saudi prices do not exist yet. Azure staging is
   cheaper because one App Service plan can host all 3 containers.
4. **Blocker:** AWS KSA go-live and its day-one service list are not yet confirmed. Re-check before
   the first staging deploy (§6, decision gate).

---

## 1. Saudi region status (verified today)

| Provider | Region | Status on 2026-12-07 | Location | AZs | Sources |
|---|---|---|---|---|---|
| **AWS** | Saudi region (code not published) | **Not live.** AWS says "on track to launch in December 2026". The region page lists it only under "announced plans". The AWS price-list region index (publication 2026-12-03) has no Saudi region. The nearest live regions are me-central-1 (UAE) and me-south-1 (Bahrain). | KSA (city not stated by AWS) | 3 at launch (per AWS 2024 announcement, as reported) | [aboutamazon 2026-08-31](https://www.aboutamazon.com/news/aws/aws-cloud-region-saudi-arabia); [AWS Regions page](https://aws.amazon.com/about-aws/global-infrastructure/regions_az/); [AWS price list region index](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AmazonEC2/current/region_index.json); [alventara 2026-11-05](https://alventara.io/en/insights/aws-saudi-arabia-region) |
| **Azure** | Saudi Arabia East (`saudiarabiaeast`) | **Preview.** It is marked "coming soon / preview" in Microsoft's region list (page updated 2026-11-22), with the note "contact your Microsoft sales representative" about services. Microsoft had announced availability for November 2026. A third party says it opened in November 2026. Saudi retail prices exist with effective date 2026-11-01. | Dammam, Eastern Province | 3 | [MS regions list](https://learn.microsoft.com/en-us/azure/reliability/regions-list); [MS news 2026-08-31](https://news.microsoft.com/source/emea/2026/08/microsoft-announces-saudi-arabia-east-datacenter-region-will-be-available-in-november-2026/); [Lantern Systems 2026-11-30](https://www.lanternsystems.com/blog/saudi-cloud-regions-regulated-workloads); [Azure Retail Prices API](https://prices.azure.com/api/retail/prices) (filter `armRegionName eq 'saudiarabiaeast'`) |
| Google Cloud | Dammam `me-central2` | **Live** (opened late 2023, per a secondary source). KSA-billed customers **must buy through CNTXT** (Google's exclusive KSA reseller). Support also goes through CNTXT. | Dammam | UNVERIFIED | [Google Dammam access](https://docs.cloud.google.com/docs/dammam-region-access); [Google locations](https://cloud.google.com/about/locations); [burhanhumayun 2026-10-17](https://burhanhumayun.com/blog/cloud-providers-saudi-arabia/) |
| Oracle (OCI) | Jeddah `me-jeddah-1`; Riyadh `me-riyadh-1` | **Live.** Jeddah opened 2020-02-01. Riyadh opened 2024-07-31 and is hosted with center3 (stc). | Jeddah, Riyadh | **1 availability domain each** (3 fault domains) | [OCI Riyadh release note](https://docs.oracle.com/iaas/releasenotes/changes/45cb2bf5-290f-40fb-af89-b7b9455f35fe/index.htm); [OCI regions](https://docs.cloud.oracle.com/iaas/Content/General/Concepts/regions.htm) |
| Others (in-Kingdom) | Alibaba via SCCC (stc-led JV, Riyadh); Huawei Cloud (Riyadh, in an stc data center) | Live (secondary source) | Riyadh | Huawei 3 (secondary) | [burhanhumayun 2026-10-17](https://burhanhumayun.com/blog/cloud-providers-saudi-arabia/) |

**Saudi-sovereign / local-partner angle.**
- Under CST's cloud regulations, customers whose data is **Saudi Government Data** must use a
  **CST-registered** cloud provider. Registration classes are A (public data), B (adds confidential
  data) and C (adds secret / top-secret data). Customers are responsible for classifying their data.
  Sources: [Simmons & Simmons on CCRF](https://www.simmons-simmons.com/en/publications/ckoa7fjnm7xwt0985ocg0u0jy/cloud-computing-regulatory-framework-ccrf-in-saudi-arabia); [CST CCSP Regulations v2 PDF](https://cst.gov.sa/en/services/licensing/Documents/CCSPR2_En.pdf); class-to-data mapping per [Oracle Class C blog](https://blogs.oracle.com/cloud-infrastructure/post/oci-achieves-cst-class-c-in-saudi-arabia) and search summaries. The exact v4 mapping is **UNVERIFIED** (the CST registry page returned 404 today).
- **Datropix HR's data:** private-company HR data (the pilot company and future SaaS customers) is
  **non-government data**. It does not automatically trigger the government-data rule.
- **When it matters:** if we later sell to **government entities or semi-government companies**, the
  provider's CST class and the NCA CCC become **sales gates**. Local partners (CNTXT for Google;
  center3/stc for Oracle; stc for Huawei/Alibaba) already hold Class C (see §4).

---

## 2. Services needed, per provider, *in the Saudi region*

Workload: a Rust/Axum API, a background-jobs worker, a headless-browser worker (for connectors /
PDF checks), PostgreSQL with RLS, object storage for documents, keys, secrets, monitoring, email,
and a CDN for the React web app.

### 2.1 AWS — Saudi region (not live). What we know vs what we assume

| Need | AWS service | Saudi availability | Evidence |
|---|---|---|---|
| Managed PostgreSQL | RDS for PostgreSQL (Multi-AZ). Aurora PostgreSQL is optional. | **UNVERIFIED for KSA.** AWS has not published a day-one service list. Globally, RDS supports PG 14–18 (18.7 released 2026-11-26). Automated backups give point-in-time restore "to any point in time during the backup retention period". RLS works because it is community PostgreSQL. | [RDS PG release calendar](https://docs.aws.amazon.com/AmazonRDS/latest/PostgreSQLReleaseNotes/postgresql-release-calendar.html); [RDS backups](https://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/USER_WorkingWithAutomatedBackups.html). The 35-day max retention is **UNVERIFIED** (not on the fetched page). |
| Object storage (S3 API) | Amazon S3 | UNVERIFIED for KSA (S3 is normally a launch service; not confirmed) | [alventara](https://alventara.io/en/insights/aws-saudi-arabia-region): "AWS has not published … a list of the services" |
| Keys | AWS KMS | UNVERIFIED for KSA | same |
| Containers: API + 2 workers | ECS on Fargate (simplest); EKS if needed later. App Runner not assumed. | UNVERIFIED for KSA | same |
| Queue for background jobs | SQS, or a PostgreSQL-based queue (no extra service) | UNVERIFIED for KSA | same |
| Secrets | AWS Secrets Manager | UNVERIFIED for KSA | same |
| Monitoring / alerting | CloudWatch Logs + Alarms | UNVERIFIED for KSA | same |
| Email | Amazon SES | **Not known for KSA.** SES **is** priced in me-central-1 (UAE) ($0.00007 per email for the first 10M). | [AWS SES price list me-central-1](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AmazonSES/current/me-central-1/index.json) |
| CDN | CloudFront (global service) | Global; KSA edge locations UNVERIFIED | — |

### 2.2 Azure — Saudi Arabia East (preview). Verified from Microsoft's own price API and docs

Microsoft's rollout rule:
- **Foundational** services ship at region GA.
- **Mainstream** services ship within 90 days of GA in recommended regions.
- **Strategic** services ship based on demand.

Source: [Azure services by category, updated 2026-12-03](https://learn.microsoft.com/en-us/azure/reliability/availability-service-by-category).

The second column below says whether the service has Saudi Arabia East prices in the
[Azure Retail Prices API](https://prices.azure.com/api/retail/prices). I downloaded all 9,881
Saudi price rows today.

| Need | Azure service (category) | Saudi prices? | Notes |
|---|---|---|---|
| Managed PostgreSQL | Azure Database for PostgreSQL flexible server (**Mainstream**) | **Partly.** Compute prices exist (e.g. B1ms $0.022/h; General Purpose Ddsv5 $0.12725/vCore-h; backup $0.136/GB-mo). **No flexible-server storage price** for Saudi. | **Saudi Arabia East is absent** from Microsoft's PostgreSQL region table (page updated 2026-11-18). The service is therefore **UNVERIFIED** in Saudi. Elsewhere: PG 14–18 GA (18.6), PG 19 preview. PITR is supported with 7–35 days retention. Zone-redundant HA gives a 99.99% SLA. **HA is not supported on the Burstable tier** (needs General Purpose or higher, which drives cost). Sources: [overview](https://learn.microsoft.com/en-us/azure/postgresql/overview); [versions](https://learn.microsoft.com/en-us/azure/postgresql/configure-maintain/concepts-supported-versions); [reliability](https://learn.microsoft.com/en-us/azure/reliability/reliability-postgresql-flexible-server) |
| Object storage | Blob Storage (**Foundational**) | Yes. Hot LRS $0.02028/GB-mo | **Not S3-API compatible.** CONSTRAINTS §4 says "S3-compatible object storage". On Azure we would need a storage abstraction in the code or a gateway. This adds engineering risk. |
| Keys + secrets | Key Vault (**Foundational**) | Yes. $0.0396 per 10k operations; HSM keys priced | Covers both KMS and secrets. Managed HSM is Strategic. |
| Containers | **Container Apps (Strategic)** | **No Saudi prices.** It is priced in UAE North. | **Treat as NOT available in KSA today.** Alternatives that have Saudi prices: **App Service for Linux containers** (Mainstream; B2 $0.044/h, P0v3 $0.0955/h), **AKS** (Foundational; Standard tier $0.10/h control plane + VMs), Container Instances (Mainstream). |
| Queue | Service Bus (Foundational) or a PG-based queue | Yes (Standard $0.01344/h base) | — |
| Monitoring | Azure Monitor / Log Analytics (Mainstream) | Yes. First 5 GB ingestion free, then **$3.29/GB** | Logs cost about 5× CloudWatch's UAE price ($0.63/GB). |
| Container registry | ACR (Mainstream) | Yes. Basic $0.1666/day | — |
| Email | Azure Communication Services Email | **Not in-KSA.** Selectable data locations include **UAE**, but not KSA. | [Pulumi ACS EmailService data-location values](https://www.pulumi.com/docs/reference/pkg/azure/communication/emailservice/); [ACS privacy](https://learn.microsoft.com/en-us/azure/communication-services/concepts/privacy). Price **UNVERIFIED**. |
| CDN | Azure Front Door (global, non-regional) | n/a | Price **UNVERIFIED**; excluded from the estimate |

### 2.3 Gaps common to both
- **No in-KSA email** is confirmed on either provider. The nearest is UAE for both.
  - Mitigation: keep personal data **out of email bodies** (send "you have a new payslip — open the
    app" style notices). Payslips and documents stay in KSA storage behind login.
  - Otherwise, use a KSA-hosted email provider. Not researched (**UNVERIFIED**).
- **SMS:** not researched in depth. Saudi SMS sender-ID rules and local aggregators need a separate
  check (**UNVERIFIED**).
- **CDN:** both CDNs are global. The static React bundle holds no personal data, so serving it from
  global edges does not move customer data out of KSA. This is my reasoning, to be confirmed by
  claude-security.

---

## 3. Rough monthly cost

### 3.1 Assumptions (state them, then challenge them)

**Hours and pricing basis**
- 730 h/month. On-demand / pay-as-you-go. No reserved or savings-plan discounts. No tax. No support
  plan.
- **AWS prices = UAE `me-central-1`** (AWS price list, publication 2026-12-02/03), because Saudi
  prices do not exist yet.
  - Azure's Saudi prices run about **+10% over UAE North** (PG B1ms $0.022 vs $0.020; B2s $0.088 vs
    $0.079).
  - Expect AWS Saudi to be **~10% higher** than the AWS figures below (**assumption**).
- **Azure prices = Saudi Arabia East retail** (effective 2026-11-01). Exception: PostgreSQL storage
  uses the UAE North price ($0.138/GB-mo), because there is no Saudi price.

**Workload sizing**

| Item | Pilot (1 company, ~200 employees) | 10 companies (~2,000 employees) |
|---|---|---|
| Database size | ~20–50 GB | ~200 GB |
| Documents (object storage) | ~50 GB | ~500 GB |
| Emails per month | ~5k | ~50k |
| Logs per month | ~15 GB | ~50 GB |

**Container sizes**

| Container | Pilot | 10 companies |
|---|---|---|
| API | 2 × 0.5 vCPU / 1 GB | 3 × 1 vCPU / 2 GB |
| Jobs worker | 0.25 vCPU / 0.5 GB | 2 × 0.5 / 1 |
| Headless-browser worker | 1 vCPU / 2 GB | 2 × 1 / 2 |

**Database configuration**
- Pilot production uses **database HA (two zones)**, because payroll and HR data must not go down
  or be lost.
- Azure HA requires the General Purpose tier (2 vCore D2ds_v5). AWS can use Multi-AZ on db.t4g.
- At 10 companies both use a 2-vCPU / 8 GB class: AWS db.m7g.large vs Azure D2ds_v5.

**Not included:** WAF, NAT gateway, DR copy to a second region, a KSA email provider, and
egress beyond the free tiers.

### 3.2 AWS (UAE list prices as proxy)

| Line | Staging | Pilot prod | 10 companies |
|---|---|---|---|
| Fargate: vCPU $0.0526/h, GB $0.0058/h | $82 | $105 | $281 |
| Application Load Balancer ($0.028224/h + LCU $0.00896/h) | $27 | $34 | $47 |
| RDS PostgreSQL | t4g.micro Single-AZ + 20 GB: $17 | t4g.medium **Multi-AZ** ($0.152/h) + 50 GB ($0.279/GB): $125 | m7g.large **Multi-AZ** ($0.41/h) + 200 GB: $355 |
| S3 ($0.025/GB) + requests | $1 | $2 | $18 |
| KMS ($1/key) + Secrets Manager ($0.40/secret) | $6 | $9 | $13 |
| CloudWatch logs ($0.63/GB) + alarms ($0.10) | $4 | $12 | $41 |
| Public IPv4 ($0.005/h each) | $18 | $22 | $37 |
| ECR, SES, CloudFront | ~$1 | ~$2 | ~$10 |
| **Total / month** | **~$156** | **~$311** | **~$800** |

Options to cut cost:
- Staging can drop to **~$103** if its containers are stopped nights and weekends.
- Pilot without DB HA (Single-AZ t4g.medium) is about **$250**.

Source files:
[ECS](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AmazonECS/current/me-central-1/index.json),
[RDS](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AmazonRDS/current/me-central-1/index.json),
[S3](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AmazonS3/current/me-central-1/index.json),
[ELB](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AWSELB/current/me-central-1/index.json),
[KMS](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/awskms/current/me-central-1/index.json),
[Secrets Manager](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AWSSecretsManager/current/me-central-1/index.json),
[CloudWatch](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AmazonCloudWatch/current/me-central-1/index.json),
[VPC](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AmazonVPC/current/me-central-1/index.json),
[SES](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AmazonSES/current/me-central-1/index.json).
CloudFront free tier: **UNVERIFIED**.

### 3.3 Azure (Saudi Arabia East retail prices)

| Line | Staging | Pilot prod | 10 companies |
|---|---|---|---|
| App Service Linux (containers; one plan hosts all 3 apps) | B2 × 1: $32 | P0v3 × 2: $139 | P0v3 × 4: $279 |
| PostgreSQL flexible | B1ms + 32 GB: $20 | D2ds_v5 2 vCore **+ HA standby** ($0.2545/h × 2) + 64 GB × 2: $389 | same SKU + 200 GB × 2: $427 |
| Blob storage + operations | $1 | $2 | $15 |
| Key Vault | <$1 | $1 | $2 |
| Log Analytics (5 GB free, then $3.29/GB) | $0 | $33 | $148 |
| Container Registry Basic | $5 | $5 | $5 |
| Email (ACS, UAE location; price UNVERIFIED) | ~$1 | ~$2 | ~$10 |
| Front Door / CDN | excluded (UNVERIFIED) | excluded | excluded |
| **Total / month** | **~$60** | **~$572** | **~$886** |

Options to cut cost:
- Pilot **without** DB HA (Burstable B2ms, single server, 99.9% SLA) is about **$320**.

Caveats:
- App Service P0v3 vCPU/RAM sizing is **UNVERIFIED** (not fetched).
- Running the headless browser on App Service is **UNVERIFIED**. It may need AKS instead, which
  adds about $73 control plane + VMs.

### 3.4 Reading the numbers
- **Staging:** Azure is cheaper (~$60 vs ~$156), because one small App Service plan hosts all
  three containers, and there are no per-IP or load-balancer fees.
- **Production with HA:** AWS is cheaper (~$311 vs ~$572 pilot; ~$800 vs ~$886 at 10 companies),
  because AWS allows Multi-AZ on small burstable DB instances and its logs cost about 5× less.
- **At the 10-company size, costs are within ~10%.** Choose on fit and risk, not price.
- **Accuracy:** about ±30%. Re-run in each provider's calculator once AWS Saudi prices are published.

---

## 4. Compliance angle

| Topic | What applies to us | AWS | Azure | Sources |
|---|---|---|---|---|
| **PDPL data residency** | The SDAIA Data Transfer Regulation (in force since 2024-09-01) governs transfers abroad. A **draft amendment** to the Implementing Regulation (consultation 2026-10-06 to 2026-11-05) proposes a new Art. 23(2): the controller must **store personal data inside the Kingdom**, while transfers stay possible under the law. Final status **UNVERIFIED**. | KSA region needed for prod data (not live yet) | KSA region exists (preview) | [Clyde & Co 2026-10](https://www.clydeco.com/en/insights/2026/10/sdaia-publishes-draft-amendments-to-the-pdpl); [Baker McKenzie](https://insightplus.bakermckenzie.com/bm/data-technology/saudi-arabia-updates-data-transfer-regulations-and-introduces-the-first-set-of-standard-contractual-clauses) |
| **NCA CCC (CCC-2:2024)** | Applies to cloud providers **and cloud tenants**, mainly for government and critical-infrastructure work. Private-sector customers will increasingly ask for it in procurement. | KSA CCC status **UNVERIFIED**. AWS publishes UAE/Dubai attestations (DESC, IAR); none found for KSA. | KSA CCC status **UNVERIFIED** (no Microsoft KSA attestation found) | [NCA CCC-2:2024 PDF](https://cdn.nca.gov.sa/api/files/public/upload/6d5408a3-d8e6-4e96-963b-2c7198e5b7c2_CCC-2-2024-EN-.pdf); [AWS DESC](https://aws.amazon.com/compliance/desc_csp_security_standard/) |
| **CST cloud registration (Class A/B/C)** | Required for any provider hosting Saudi Government Data. **Datropix itself may need CST registration as a SaaS provider. This is a legal question: escalate to the Owner and a lawyer (UNVERIFIED).** | **UNVERIFIED** | **UNVERIFIED** | [CST CCSP Regs](https://cst.gov.sa/en/services/licensing/Documents/CCSPR2_En.pdf) |
| Who **does** hold CST Class C (for reference) | — | — | — | Google Cloud Dammam (Class C, based on NCA's ECC + CCC assessment): [Google KSA compliance](https://cloud.google.com/security/compliance/ksa). Oracle OCI: [Oracle blog](https://blogs.oracle.com/cloud-infrastructure/post/oci-achieves-cst-class-c-in-saudi-arabia). Huawei Cloud: [Huawei FAQ](https://www.huaweicloud.com/intl/en-us/securecenter/compliance/compliance-center/ksa-classc.html). |

**Action:** ask both account teams for written answers on three points: (1) the KSA region's
CST registration class, (2) NCA ECC/CCC attestation, and (3) the day-one service list. Neither has
published these yet.

---

## 5. Startup credit programs

| Program | Amount | Eligibility (summary) | Source |
|---|---|---|---|
| AWS Activate Founders | $1,000, up to $5,000 for selected startups | Self-funded, pre-Series B, founded < 10 years ago | [AWS credits](https://aws.amazon.com/startups/credits) |
| AWS Activate Portfolio | **Up to $200,000** | Needs an Org ID from an Activate Provider (accelerator, VC, angel) | same |
| Microsoft Azure startup credit offer | $1,000 (90 days) + $4,000 after business verification (180 days) | New to Azure; no investor needed | [MS for Startups changes](https://learn.microsoft.com/en-us/startups/changes-microsoft-for-startups) |
| Microsoft for Startups (investor track) | **Starts at $100,000** | Referral code from a Microsoft Investor Network member | same |
| Microsoft ISV Success | $5,000–$50,000 | B2B app, must publish to the Microsoft marketplace | same |

Notes:
- KSA-specific accelerators and programs (e.g. via MCIT, Monsha'at, or Garage) that hold AWS or
  Microsoft provider codes were not researched: **UNVERIFIED**.
- AWS credits usable in the new Saudi region: assumed yes, **UNVERIFIED**.

---

## 6. Recommendation

**Choose AWS (Saudi region) as the target provider, conditionally. Name Azure Saudi Arabia East as
the fallback.** Decide the gate on a date, not on hope.

### Reasons
1. **Stack fit.**
   - CONSTRAINTS §4 requires **S3-compatible** object storage. S3 is that API.
   - Azure Blob is not S3-compatible. It would need an abstraction layer or a gateway.
2. **Container model.**
   - ECS/Fargate runs our three containers (API, jobs worker, headless browser) natively, with
     per-task sizing.
   - On Azure KSA, the matching service (Container Apps) is not available. We would fall back to
     App Service or AKS. App Service fits the browser worker less well (UNVERIFIED); AKS needs more
     operations work.
3. **Production cost.**
   - With database HA, AWS is ~45% cheaper at pilot size (~$311 vs ~$572).
   - It is ~10% cheaper at 10 companies.
   - Logs are ~5× cheaper.
4. **Managed PostgreSQL certainty.**
   - RDS PostgreSQL is a long-established service.
   - On Azure, Saudi Arabia East is **not yet listed** for PostgreSQL flexible server.
5. **Credits.** AWS offers up to $200k (Portfolio) vs $100k (Microsoft investor track).

### Decision gate (proposed)
- **Before the first staging deploy:** confirm that the AWS Saudi region is GA **and** offers RDS
  PostgreSQL (Multi-AZ), S3, KMS, ECS/Fargate, Secrets Manager and CloudWatch.
- **If not:** switch to Azure Saudi Arabia East, after confirming PostgreSQL flexible server (with
  zone-redundant HA) is GA there.

### Risks of this recommendation
| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| The AWS KSA launch slips past December 2026, or opens without RDS, Fargate or Secrets Manager | Medium | Delays staging | No product code is planned until ADR-0007, so slack exists. Keep the app portable: containers, plain PostgreSQL, S3 API. Fallback is Azure. |
| AWS KSA prices are higher than the UAE proxy | High (likely ~10%) | Low–medium | Budget +10–15%. Re-run the estimate when prices publish. |
| The AWS KSA region lacks CST registration or NCA CCC at launch | Unknown | Blocks government-sector sales, not the pilot | Get written status from AWS. Google (CNTXT) and Oracle are Class C alternatives for a future government tier. |
| New-region capacity limits or quotas at launch | Medium | Some instance types unavailable | Use common instance families. Request quota increases early. |
| Email leaves KSA (SES only in the UAE / Bahrain) | Certain, unless we mitigate | PDPL transfer | Keep personal data out of email bodies, or use a KSA email provider (to research). |
| The PDPL "store in Kingdom" amendment is adopted | Medium | Staging, logs and backups must also stay in KSA | Keep **all** environments, logs and backups in the KSA region. |

### Interim option for the Owner (needs explicit approval)
Staging that contains **only synthetic data** (no customer or personal data, per QUALITY §D) could
run in AWS UAE `me-central-1` until the KSA region opens.
- This keeps development unblocked and does not move customer data out of KSA.
- **Owner decision. Not assumed here.**

---

## 7. Not verified (self-review list)

- AWS KSA region code, city, launch date and service list.
- AWS and Azure KSA CST class and NCA CCC attestations.
- Azure PostgreSQL flexible server GA in Saudi Arabia East.
- Azure App Service P0v3 sizing.
- Azure Front Door and ACS Email prices.
- CloudFront free tier.
- RDS 35-day maximum retention.
- KSA email and SMS providers.
- Final status of the PDPL draft amendment.
- Whether Datropix needs its own CST registration.
- KSA-specific credit-provider programs.
- Exchange rate: USD figures only. The SAR peg was not sourced here.
