# Build vs reuse — license, governance and fit check (T-0101)

> Author: claude-research · Card: `tasks/review/T-0101_build-vs-reuse-license-check.md` · Reviewer: claude-orch + Owner; claude-security for §2
> File name date follows the brief (Owner direction 2026-12-12). **Access date of every source below: 2026-12-10** (this machine's clock).
> Method: this session had **no WebSearch/WebFetch** (permission not granted). Every fact below was read
> directly from the project's **official GitHub repository** through the GitHub API (`gh api`): LICENSE files,
> their git history, release tags, the official docs sources inside the repo (Keycloak docs are AsciiDoc in
> `keycloak/keycloak/docs/`), and the CNCF landscape source file (`cncf/landscape/landscape.yml`).
> Anything that needs a non-GitHub page (AWS docs, vendor pricing pages, blogs) is marked **UNVERIFIED**.
> Not legal advice: license readings are a researcher's summary; T-0003 (lawyer) remains the legal gate.

## ملخص للمالك (عربي)
- **Keycloak اختيار سليم ترخيصياً**: Apache-2.0 منذ البداية بدون أي تغيير ترخيص، ومشروع **CNCF Incubating منذ 2023-04-10** — أي أن الملكية عند مؤسسة محايدة لا عند شركة. نقدر نعدّله ونبيعه SaaS بدون نشر كودنا.
- **Zitadel غيّر ترخيصه** من Apache-2.0 إلى **AGPL-3.0** في 2025-04-02 (إصدار v3) — هذا بالضبط الخطر الذي يريد المالك تجنّبه. **n8n** غيّر من Apache+Commons Clause إلى رخصة "Sustainable Use" (2022-03-17) التي **تمنع** بيعه كخدمة. **MinIO** المستودع المفتوح أُعلن "لم يعد مُصاناً" (2025-12). **Camunda 8** صار Camunda License 1.0 (غير مفتوح للإنتاج).
- آمنة ومؤسسية: **Cedar** (CNCF Sandbox 2025-10-08)، **OpenFGA** (CNCF Incubating 2025-10-28)، **Casbin** (انتقل إلى **Apache Software Foundation – Incubating**، 2026).
- Keycloak 26.8.2 يغطي: Organizations (تعدد شركات داخل realm واحد)، ترجمة عربية + اتجاه RTL في صفحة الدخول، TOTP، WebAuthn/Passkeys، رموز استرداد، ربط Google وMicrosoft، قفل الحساب، سياسات كلمة المرور (Argon2)، Admin API، و**SCIM** (مدعوم في 26.8). يحتاج تقريباً 1.25GB ذاكرة لكل نسخة، و1 vCPU لكل 15 دخول/ثانية.
- **تعارض يحتاج قرار المالك**: Keycloak خادم Java، و CONSTRAINTS §4 تمنع أي لغة خلفية غير Rust (الاستثناء الوحيد browser-runner) وأي اعتماد كبير جديد بدون ADR وموافقة المالك. يلزم ADR جديد (انظر §4).

---

## 1. License and governance table

"SaaS w/o publishing?" = can we modify it and sell it as a hosted service without publishing our own code.
Permissive (MIT/Apache/BSD) = yes. GPL/LGPL = yes for pure SaaS (no network clause), but obligations start the
moment we ship binaries. AGPL = **no** (§13 network clause covers modified versions offered over a network).
Source-available (BSL, Sustainable Use, proprietary) = **no / needs a commercial deal**.

| Project | Core license (repo, today) | Who controls it | Past relicensing / open-core split | SaaS w/o publishing? |
|---|---|---|---|---|
| **Keycloak** | Apache-2.0 [K1] | **CNCF Incubating**, accepted + incubating 2023-04-10 [C1]; Red Hat sells a supported build (UNVERIFIED, vendor page not read) | None found: repo license is Apache-2.0; latest release 26.8.2 (2026-11-05) [K1] | **Yes** |
| **Ory Kratos** (+Hydra) | Apache-2.0 [O1] | Ory Corp (company). Hydra is listed in the CNCF landscape as a **non-CNCF** member product, no project level [C1] | Open-core: README advertises the **Ory Enterprise License (OEL)** with "enterprise features that are not available in the open source" builds and CVE-fix builds [O2]. Latest OSS release v26.2.0 (2026-03-20); last push 2026-07-29 [O1] | Yes (OSS part); fixes/features increasingly in OEL |
| **Zitadel** | **AGPL-3.0** [Z1] | ZITADEL (company); in CNCF landscape as a non-CNCF product [C1] | **Apache-2.0 → AGPL-3.0 on 2025-04-02**, commit "chore!: Introduce ZITADEL v3 (#9645)", message line "chore(license): change from Apache to AGPL" [Z2]; LICENSE before that commit = Apache-2.0 [Z3] | **No** (AGPL) |
| **Authentik** | MIT for core + client JS; `authentik/enterprise/` under its own license; `website/` CC BY-SA 4.0 [A1] | Authentik Security / founder (copyright "Jens Langhammer"); listed in CNCF landscape, no project level [A1][C1] | Open-core split (enterprise directory) [A1] | Yes (MIT core only) |
| **Amazon Cognito** | Proprietary managed service | AWS | n/a — the risk is **lock-in**, not relicensing. Commonly reported: password hashes cannot be exported; migration = "user migration" Lambda trigger (lazy) or CSV import + forced reset — **UNVERIFIED** (AWS docs not readable this session). KSA-region availability **UNVERIFIED** (see cloud report 2026-12-07). Also falls close to CONSTRAINTS §4 "hosted BaaS holding customer data". | n/a (not software we run) |
| **Cedar** | Apache-2.0 [CE1] | AWS-started; **CNCF Sandbox, accepted 2025-10-08** [C1] | None found | **Yes** |
| **OpenFGA** | Apache-2.0 [F1] | **CNCF Incubating** (sandbox 2022-09-14, incubating 2025-10-28) [C1] | None found | **Yes** |
| **Casbin** (Go + casbin-rs) | Apache-2.0 [CB1] | **Apache Software Foundation, Incubating** — repos now `apache/casbin`, `apache/casbin-rs`; DISCLAIMER: "Apache Casbin (Incubating) is an effort undergoing incubation at the ASF" [CB2]; LICENSE commit "complete ASF license cleanup" 2026-07-24 [CB3] | Always Apache-2.0 (initial commit 2017-04-08) [CB3] | **Yes** |
| **Refine** | MIT, © Refine Development Inc. [R1] | Company | Paid enterprise edition — UNVERIFIED (vendor page). Note: last push 2026-09-10, last core release 5.0.12 on 2026-04-02 [R1] — activity has slowed | Yes |
| **react-admin** | MIT, © Marmelab [RA1] | Marmelab (company) | Paid "Enterprise Edition" modules — UNVERIFIED (vendor page). Active: v5.15.8 2026-12-07 [RA1] | Yes (core) |
| **Frappe HR (hrms) / ERPNext** | **GPL-3.0** [FR1]; Frappe framework = MIT [FR2] | Frappe Technologies (company) | None found | Legally yes for pure SaaS (GPL has no network clause); **but** Python/Frappe stack — useful as a feature/rules reference only |
| **Odoo CE** | **LGPL-3.0** [OD1] | Odoo SA (company); Enterprise edition proprietary (UNVERIFIED, vendor page) | **AGPL-3.0 → LGPL-3.0 on 2015-09-08**, commit "[LEGAL] Switch to LGPLv3 License" [OD2]; LICENSE before = AGPL-3.0 [OD3] | Yes legally; Python stack — reference only |
| **Temporal** | MIT, © Temporal Technologies [T1]; Rust SDK `temporalio/sdk-rust` MIT, v1.4.0 2026-12-07 [T2] | Temporal Technologies (company; CNCF *member*, not a CNCF project) [C1] | None found | Yes |
| **n8n** | **Sustainable Use License** ("fair-code", not open source) + `.ee.` files under n8n Enterprise License [N1] | n8n GmbH (company) | **Apache-2.0 + Commons Clause → Sustainable Use License on 2022-03-17** (commit "Change to the Sustainable Use License #2932") [N2]; Enterprise License added 2022-08-29 [N2] | **No** — "You may use or modify the software only for your own internal business purposes" [N1] |

**Reading for the Owner's rule** (permissive + foundation = cannot be relicensed on us): only **Keycloak (CNCF)**,
**OpenFGA (CNCF)**, **Cedar (CNCF)** and **Casbin (ASF)** pass both tests. A foundation owns the trademark and the
project process, so a single company cannot relicense future versions; even then, already-released Apache-2.0
code stays Apache-2.0 forever (we could fork). Company-owned MIT/Apache projects (Temporal, Refine, react-admin,
Ory, Authentik core) pass the license test but not the governance test — Zitadel, n8n, MinIO and Camunda (§3)
are the real examples of what can happen.

## 2. Keycloak specifics for Datropix HR

Version checked: **26.8.2** (latest release, 2026-11-05) [K1]. All doc facts are from the docs sources at tag 26.8.2.

| Need | Finding | Source |
|---|---|---|
| **Multi-tenant in one realm (Organizations)** | Feature `ORGANIZATION` "Organization support within realms" is `Type.DEFAULT` (supported, on by default). Docs: "It enables multi-tenancy within a realm"; capabilities: manage members, hierarchical groups per organization, invitation links, onboarding via identity brokering, **identity providers shared across organizations** (new in 26.8), identity-first login with org-specific steps, org claims in tokens. Docs also say "For now, it provides some of the **core** capabilities" — no per-organization roles or per-organization themes are listed (absence, not a documented limit → treat as UNVERIFIED limit). Fits our split: **tenant = our `tenant` row ↔ Keycloak organization; roles/permissions stay in our Rust `access` crate**. | [K2] [K3] [K4] |
| **Arabic + RTL login** | `messages_ar.properties` ships for login, account, admin and email themes (login file = 500 lines), under `resources-community` (community-maintained translations — quality to be checked by claude-ux). Default login theme `keycloak.v2` (feature `LOGIN_V2`, default) sets `dir="rtl"` from `locale.rtl` when internationalization is on. Custom branding: FreeMarker themes; community **Keycloakify** (MIT, v11.16.4 2026-10-21) lets us build the login pages in React. | [K5] [K6] [K7] [KY1] |
| **TOTP / WebAuthn / passkeys / recovery codes** | Features `WEB_AUTHN`, `PASSKEYS`, `RECOVERY_CODES` are all `Type.DEFAULT`. Login templates include `login-config-totp.ftl`, `login-otp.ftl`, `webauthn-register.ftl`, `login-passkeys-conditional-authenticate.ftl`, `login-recovery-authn-code-*.ftl`. Docs: `otp-policies.adoc`, `webauthn.adoc`, `passkeys.adoc`, `recovery-codes.adoc`. | [K3] [K6] |
| **Entra ID / Google brokering** | Built-in social providers include **google** and **microsoft** (plus generic OIDC/SAML brokers). ADR-0016's rule "link by issuer + subject, never e-mail" must be re-checked against Keycloak's first-broker-login flow configuration (claude-security). | [K8] |
| **Lockout** | Brute-force detection: modes "Lockout permanently", "Lockout temporarily" (max login failures, wait increment, strategy), mixed. 26.8: "Login failures now stored in the database". | [K9] [K10] |
| **Password policy** | Policies: HashAlgorithm (**argon2 = default for non-FIPS**, pbkdf2-sha512 default for FIPS), hashing iterations, length/digits/upper/lower/special, not username, not email, regex, expire, not recently used (count and days), **password blacklist**, maximum authentication age. | [K11] |
| **Admin API / audit / provisioning** | Admin REST API (26.8 adds Admin API v2 preview, protocol-mapper allow-list); **SCIM API — supported in 26.8**; "Invite users automatically with workflows"; client secret rotation supported. Events/admin events for our audit feed: docs exist (not re-read this session → UNVERIFIED detail). | [K10] |
| **Resource needs** | Base memory per pod (realm caches + 10,000 sessions) **1250 MB**; heap = 70% of container limit + ~300 MB non-heap; **1 vCPU per 15 password logins/s** (tested to 300/s); 1 vCPU per 120 client-credential grants/s; 1 vCPU per 120 refresh/s; **+150% CPU headroom**. DB (Aurora PostgreSQL): per 100 login/logout/refresh per s → 1400 write IOPS, 0.35–0.7 vCPU. PostgreSQL is a supported DB (`db=postgres`). For our size (one pilot, hundreds of users) 2 small pods + a separate Postgres database is enough — our own estimate, to be load-tested. | [K12] [K13] |
| **KSA self-hosting** | It is ordinary software we run ourselves (container image, operator; 26.8 adds multi-cluster v2 supported, Helm operator install experimental) → runs on AWS KSA / Azure Saudi East like our own services; no data leaves our account. Inference, not a vendor statement. | [K10] |
| **Runtime** | Java server (build targets Java 17 bytecode, `maven.compiler.release` 17); runtime JDK is inside the official image (exact JDK version UNVERIFIED). | [K14] |

Design notes for claude-security / claude-db (not decisions):
1. Keycloak keeps its own tables (users, e-mails, password hashes, MFA secrets). They are outside our RLS model
   and outside ADR-0013 field encryption → needs its own DB, own non-superuser role, encrypted storage, backup and
   PDPL coverage (deletion ledger ADR-0013 A1.8 must also cover Keycloak users).
2. Realm-per-tenant vs Organizations: Organizations is the vendor's supported path for "many companies, one realm";
   realm-per-tenant scales worse (UNVERIFIED — no official number found).
3. ADR-0002 A2 + ADR-0013 A1 (accepted 2026-12-12 for own identity tables, T-0091) and ADR-0016 (SSO design) need
   an amendment or supersession once the Keycloak ADR is written.

## 3. Other generic parts of the plan — is there a mature permissive component?

| Need | Best permissive option(s) | License / governance / last release | Avoid (why) | Recommendation |
|---|---|---|---|---|
| **Approvals engine** | (a) Own small state machine in Postgres on our existing job queue (ADR-0010); (b) **Temporal** — MIT, company, server v1.32.3 2026-12-07, Rust SDK MIT v1.4.0 [T1][T2] (Rust SDK maturity UNVERIFIED); (c) **Conductor OSS** Apache-2.0, v3.34.11 2026-12-09 [W1]; (d) **Operaton** (community fork of Camunda 7) Apache-2.0 v2.2.2 2026-11-20 [W2]; Flowable Apache-2.0 8.0.0 [W3] | see cell | **Camunda 8**: Zeebe/Operate/Tasklist under "Camunda License Version 1.0" [W4]; **Restate**: BSL 1.1 [W5] | HR approvals (leave, payroll sign-off) are short, human-paced chains → (a) is enough and keeps audit + RLS in one place. Temporal only if long-running cross-system sagas appear (Phase 3 connectors). All Java engines (c–d) hit the same §4 language rule as Keycloak. |
| **Admin screens** | **TanStack Table** MIT [W6]; **react-admin** MIT core [RA1]; **Refine** MIT [R1] | company-owned | react-admin uses MUI by default (clashes with locked shadcn/ui) — UNVERIFIED detail | Use TanStack Table + shadcn data-table pattern (already our UI stack); Refine is headless but slowing down (§1). |
| **Notifications** | E-mail: **lettre** (Rust) MIT, v0.11.26 2026-12-09 [W7]; in-app/web push via our own table + job queue | — | **Novu**: MIT outside `enterprise/packages`, which is "Novu Proprietary Software License … solely for your internal operations … may not … provide commercial hosting services" [W8] | Build thin: notifications table + job queue + lettre (+ SES/SMTP). No mature foundation-governed product found. |
| **File storage** | Managed S3 in KSA region (locked stack); Rust client **object_store** — Apache-2.0, **Apache Software Foundation** (`apache/arrow-rs-object-store`), v0.14.2 2026-09-15 [W9]; self-host option **SeaweedFS** Apache-2.0, 4.57 2026-12-07 [W10] | — | **MinIO**: AGPL-3.0, repo **archived**, README "THIS REPOSITORY IS NO LONGER MAINTAINED" (maintenance-mode note 2025-12-03) [W11]; **Garage** AGPL-3.0 [W12] | object_store (ASF) over managed S3; SeaweedFS only for local/dev or a non-AWS fallback. |
| **PDF generation** | **Typst** Apache-2.0, v0.15.1 2026-07-17 [W13] (already locked in CONSTRAINTS §4) | company-led (Typst GmbH, UNVERIFIED) | — | Keep Typst, embedded as a crate. Arabic shaping quality to be proven by a test PDF (claude-web/backend card). |

## 4. Rule check — CONFLICT WARNING

```
WARNING: CONFLICT DETECTED
This instruction conflicts with: CONSTRAINTS.md §4 (LOCKED TECH STACK) — "Any other backend language or
framework … (sole exception: browser-runner per ADR-0011)" and "A new major dependency (framework-level)";
also decisions ADR-0002 A2 + ADR-0013 A1 (ACCEPTED 2026-12-12: own global identity tables) and ADR-0016.
Reason: Keycloak is a Java server that would hold identity data; that is a second non-Rust server component
and supersedes accepted identity ADRs.
Recommended action: claude-orch writes a new ADR (identity provider = Keycloak, scope, data placement in KSA,
PDPL, backup/deletion ledger, upgrade policy) + CONSTRAINTS §4 exception, both approved in writing by the Owner,
before any Keycloak build card starts. This research does not block on it.
Requires Owner's explicit written approval to proceed.
```

## 5. Not verified in this session (to check with web access)
- Amazon Cognito: hash export, migration trigger, KSA-region availability (AWS docs / regional services list).
- Vendor enterprise-edition terms: Refine, react-admin EE, Odoo Enterprise, Red Hat build of Keycloak.
- CLAs (relicensing power) for Ory, Zitadel, Temporal, n8n.
- Keycloak realm-per-tenant scale limits; event/admin-event detail; runtime JDK version.
- Temporal Rust SDK production status.

## Sources (all accessed 2026-12-10, read via GitHub API)
- [C1] CNCF landscape source: https://github.com/cncf/landscape/blob/master/landscape.yml (entries Keycloak, OpenFGA, Cedar, ORY Hydra, Zitadel, authentik, Temporal)
- [K1] https://github.com/keycloak/keycloak (license Apache-2.0; release https://github.com/keycloak/keycloak/releases/tag/26.8.2)
- [K2] https://github.com/keycloak/keycloak/blob/26.8.2/docs/documentation/server_admin/topics/organizations/intro.adoc
- [K3] https://github.com/keycloak/keycloak/blob/26.8.2/common/src/main/java/org/keycloak/common/Profile.java
- [K4] https://github.com/keycloak/keycloak/tree/26.8.2/docs/documentation/server_admin/topics/organizations
- [K5] https://github.com/keycloak/keycloak/blob/26.8.2/themes/src/main/resources-community/theme/base/login/messages/messages_ar.properties
- [K6] https://github.com/keycloak/keycloak/tree/26.8.2/themes/src/main/resources/theme/keycloak.v2/login
- [K7] https://github.com/keycloak/keycloak/blob/26.8.2/themes/src/main/resources/theme/keycloak.v2/login/template.ftl (line 28)
- [K8] https://github.com/keycloak/keycloak/tree/26.8.2/services/src/main/java/org/keycloak/social
- [K9] https://github.com/keycloak/keycloak/blob/26.8.2/docs/documentation/server_admin/topics/threat/brute-force.adoc
- [K10] https://github.com/keycloak/keycloak/blob/26.8.2/docs/documentation/release_notes/topics/26_8_0.adoc
- [K11] https://github.com/keycloak/keycloak/blob/26.8.2/docs/documentation/server_admin/topics/authentication/password-policies.adoc
- [K12] https://github.com/keycloak/keycloak/blob/26.8.2/docs/guides/high-availability/partials/concepts/perf_recommendations.adoc
- [K13] https://github.com/keycloak/keycloak/blob/26.8.2/docs/guides/server/db.adoc
- [K14] https://github.com/keycloak/keycloak/blob/26.8.2/pom.xml
- [KY1] https://github.com/keycloakify/keycloakify
- [O1] https://github.com/ory/kratos · https://github.com/ory/hydra
- [O2] https://github.com/ory/kratos/blob/master/README.md ("Enterprise License" section)
- [Z1] https://github.com/zitadel/zitadel/blob/main/LICENSE
- [Z2] https://github.com/zitadel/zitadel/commit/07ce3b6905 (2025-04-02)
- [Z3] https://github.com/zitadel/zitadel/blob/cd44213e99/LICENSE
- [A1] https://github.com/goauthentik/authentik/blob/main/LICENSE (release version/2026.11.0, 2026-12-03)
- [CE1] https://github.com/cedar-policy/cedar
- [F1] https://github.com/openfga/openfga (v1.23.1, 2026-12-10)
- [CB1] https://github.com/apache/casbin · https://github.com/apache/casbin-rs
- [CB2] https://github.com/apache/casbin/blob/master/DISCLAIMER
- [CB3] https://github.com/apache/casbin/commits/master/LICENSE
- [R1] https://github.com/refinedev/refine/blob/main/LICENSE
- [RA1] https://github.com/marmelab/react-admin/blob/master/LICENSE.md
- [FR1] https://github.com/frappe/hrms/blob/develop/license.txt · https://github.com/frappe/erpnext
- [FR2] https://github.com/frappe/frappe
- [OD1] https://github.com/odoo/odoo/blob/master/LICENSE
- [OD2] https://github.com/odoo/odoo/commit/a3732aef6e (2015-09-08)
- [OD3] https://github.com/odoo/odoo/blob/0bd4545348/LICENSE
- [T1] https://github.com/temporalio/temporal/blob/main/LICENSE
- [T2] https://github.com/temporalio/sdk-rust
- [N1] https://github.com/n8n-io/n8n/blob/master/LICENSE.md
- [N2] https://github.com/n8n-io/n8n/commits/master/LICENSE.md (521cf51e7c 2022-03-17; 3939d52851 2022-08-29); pre-change text: https://github.com/n8n-io/n8n/blob/a253192b0c/LICENSE.md
- [W1] https://github.com/conductor-oss/conductor
- [W2] https://github.com/operaton/operaton
- [W3] https://github.com/flowable/flowable-engine
- [W4] https://github.com/camunda/camunda/blob/main/README.md ("License") · https://github.com/camunda/camunda/tree/main/licenses
- [W5] https://github.com/restatedev/restate/blob/main/LICENSE
- [W6] https://github.com/TanStack/table
- [W7] https://github.com/lettre/lettre
- [W8] https://github.com/novuhq/novu/blob/next/LICENSE-ENTERPRISE
- [W9] https://github.com/apache/arrow-rs-object-store
- [W10] https://github.com/seaweedfs/seaweedfs
- [W11] https://github.com/minio/minio (archived; README) · commit history https://github.com/minio/minio/commits/master
- [W12] https://github.com/deuxfleurs-org/garage
- [W13] https://github.com/typst/typst
