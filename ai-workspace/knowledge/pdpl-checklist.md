# PDPL engineering checklist (نظام حماية البيانات الشخصية)

> **NON-LEGAL SUMMARY.** This is an engineering reading of official texts by claude-research. It is
> not legal advice and does not replace a Saudi-licensed lawyer. Every row needs lawyer review
> before cutover (Phase 6) and before the first external customer (Phase 7). See §14.

| Field | Value |
|-------|-------|
| Card | T-0004 (D0.4) |
| Author | claude-research |
| Written | 2026-12-07 |
| Sources checked | 2026-12-07 (all URLs below accessed that day) |
| Status | REVIEW |

## 0. Where the rules come from

| ID | Source | URL | Accessed |
|----|--------|-----|----------|
| S1 | PDPL, English text on SDAIA site (Royal Decree M/19 of 9/2/1443H, amended by M/148 of 5/9/1444H) | https://sdaia.gov.sa/en/SDAIA/about/Documents/PersonalDataProtectionLaw.pdf | 2026-12-07 |
| S2 | Implementing Regulation (اللائحة التنفيذية), with the original transfer regulation in the same PDF | https://sdaia.gov.sa/en/SDAIA/about/Documents/ImplementingRegulation.pdf | 2026-12-07 |
| S3 | Regulation on Personal Data Transfer outside the Kingdom, **Version 2.0, August 2024** (this replaces the transfer part of S2) | https://sdaia.gov.sa/en/Research/Documents/RegulationonPersonalData.pdf | 2026-12-07 |
| S4 | SDAIA "Guide to the Saudi PDPL for Controllers and Processors" v1.0, Dec 2023 (non-binding) | https://dgp.sdaia.gov.sa/wps/wcm/connect/f579bc32-fda8-47bd-bc6f-66b8cb77985c/ENG-Guide+to+the+saudi+PDP+law+for+controllersprocessors.pdf?MOD=AJPERES | 2026-12-07 |
| S5 | Clyde & Co, "SDAIA publishes draft amendments to the Implementing Regulations of the PDPL" (8 Oct 2026). Consultation 6 Oct to 5 Nov 2026 | https://www.clydeco.com/en/insights/2026/10/sdaia-publishes-draft-amendments-to-the-pdpl | 2026-12-07 |
| S6 | Morgan Lewis, "A guide to registering as a data controller" (27 Dec 2024) | https://www.morganlewis.com/blogs/sourcingatmorganlewis/2024/12/saudi-arabias-personal-data-protection-law-a-guide-to-registering-as-a-data-controller | 2026-12-07 |
| S7 | Baker McKenzie, "Saudi Arabia updates Data Transfer Regulations and introduces the first set of SCCs" | https://insightplus.bakermckenzie.com/bm/data-technology/saudi-arabia-updates-data-transfer-regulations-and-introduces-the-first-set-of-standard-contractual-clauses | 2026-12-07 |
| S8 | Clyde & Co, "Understanding the new Risk Assessment Guidelines" (Mar 2025) | https://www.clydeco.com/en/insights/2025/03/update-on-saudi-arabia-risk-assessment-guidelines | 2026-12-07 |
| S9 | NCA Cloud Cybersecurity Controls CCC-2:2024 (official page) | https://nca.gov.sa/en/regulatory-documents/controls-list/ccc/ | 2026-12-07 |
| S10 | CMS, "KSA issues new Cybersecurity Controls for the Private Sector" (NCNICC-1:2025), article dated 27 Mar 2026 | https://cms.law/en/int/legal-updates/kingdom-of-saudi-arabia-issues-new-cybersecurity-controls-for-the-private-sector | 2026-12-07 |
| S11 | Baker McKenzie, "Saudi Arabia publishes guidance on data breach notification" | https://insightplus.bakermckenzie.com/bm/data-technology/saudi-arabia-publishes-guidance-on-data-breach-notification | 2026-12-07 |
| S12 | DataGuidance, "SDAIA publishes guidelines on generative AI" (Jan 2024; non-binding) | https://www.dataguidance.com/news/saudi-arabia-sdaia-publishes-guidelines-generative-ai | 2026-12-07 |
| S13 | King & Spalding, "International personal data transfers under Saudi Arabia's data protection law" (adequacy list status) | https://www.kslaw.com/insights/articles/international-personal-data-transfers-under-saudi-arabias-data-protection-law | 2026-12-07 |

Notes on the sources:
- S1, S2 and S3 are official SDAIA PDFs, downloaded and read in full on 2026-12-07. Article numbers below refer to them. "L" means the Law (S1), "IR" the Implementing Regulation (S2), and "TR" the Transfer Regulation v2.0 (S3).
- SDAIA's English texts are translations. The Arabic text published in Umm Al-Qura is the binding one.
- **Draft amendments (S5).** SDAIA consulted on IR amendments from 6 Oct to 5 Nov 2026. On 2026-12-07 I found **no confirmation that they were adopted (UNVERIFIED)**. Rows affected by the draft are marked **[DRAFT]**. The plan is to design to the stricter draft wherever that costs little.

## 1. Our roles (المتحكم / جهة المعالجة)

| Situation | Our role | Basis |
|-----------|----------|-------|
| Employee, contract, payroll, leave and document data of a customer company's staff | **Processor (جهة المعالجة)**. The customer company is the **Controller (جهة التحكم)** | L Art 1(18)-(19): the controller sets purpose and manner, the processor processes "for the benefit and on behalf of" it |
| Customer admin user accounts, login and audit trail of *our* users, billing contacts, sales leads, website visitors, support tickets | **Controller** | L Art 1(18) |
| Product analytics, model or AI improvement, benchmarking that uses customer data for *our* purposes | We **become a Controller**. If this falls outside the customer's instructions, we are treated as a Controller and are directly liable (IR Art 17(4)) | IR 17(4) |
| Pilot company (tenant #1) | Pilot = Controller, Datropix = Processor. Same model as every later tenant, with no special case | Consistency with multi-tenant design |
| Stored connector session for a customer's external HR system (private ADR) | Processor, acting on the customer's instruction to read and act in **its** account. The external HR vendor is the customer's other processor, not our sub-processor. The session is also personal data of the HR user who connected it, because actions are attributed to that person | IR 17; L Art 1(4) |

**Engineering rule E-ROLE:** every data category in the data map (§5) carries a role tag (`controller` or `processor-for-tenant`). Code that uses tenant data for a non-tenant purpose is blocked unless a card and ADR approve it.

### 1.1 What the processor agreement (DPA, اتفاقية معالجة) must contain (IR Art 17)
| # | Required clause | Product / engineering control | Phase |
|---|-----------------|-------------------------------|-------|
| 1 | Purpose of processing | DPA template + tenant "processing purposes" config shown in admin | 2 (template), 6 (signed for the pilot) |
| 2 | Categories of personal data | Generated from the data map (§5) | 2 |
| 3 | Duration of processing | Tenant contract term + retention engine (§6) | 2 |
| 4 | Processor must notify the controller of a breach "without undue delay" | Incident runbook + tenant breach-notice channel. Internal target is 24 h (our choice, not law) | 1 (runbook), 2 (channel) |
| 5 | Whether the processor is subject to foreign laws and how that affects compliance | Sub-processor register lists each vendor's jurisdiction | 2 |
| 6 | Mandatory legal disclosures need no data-subject consent, but the processor notifies the controller | Disclosure log + tenant notification | 2 |
| 7 | List of sub-contractors (sub-processors) and other recipients | Public sub-processor page + per-tenant list | 2 |
| 8 | Processor follows written instructions and tells the controller in writing if an instruction breaks the law (IR 17(2)) | Instruction log (tenant settings changes are audited) | 2 |
| 9 | Controller may audit the processor, itself or through a third party (IR 17(3)) | Audit pack: policies, pentest summary, access logs on request | 6 |
| 10 | **Sub-processor changes:** prior notice to the controller with a right to object within an agreed window (IR 17(5)(c)) | Sub-processor change notification (email + admin banner) with an N-day objection window. A tenant can block a new sub-processor, for example an AI vendor, through a per-tenant feature flag | 2 |
| 11 | Health-data processing: the processor contract must bind us to IR Art 26 controls (IR 26(5)) | Health-data addendum in the DPA | 4 |
| 12 | Controller gives the processor a copy of the DPIA for the processing (IR 25(3)) | We ship a pre-filled DPIA template per module that the customer completes | 4, 6 |

## 2. Lawful basis, consent, purpose limitation, minimization

| Requirement | Source | Product / engineering control | Phase |
|-------------|--------|-------------------------------|-------|
| Consent is the default basis. Exceptions: processing required by another law or by an agreement the data subject is party to (the employment contract), actual interest, or legitimate interest (never for sensitive data) | L Art 5, 6; IR 16 | Each data field in the model carries a `legal_basis` value: `contract`, `law`, `consent`, `legitimate_interest` or `vital`. Most HR fields are `contract` or `law` (Labor Law, GOSI, WPS), so they need no consent | 2 (schema convention), 4 (fields) |
| Consent cannot be a condition of the service unless the service needs that data | L Art 7 | Optional fields (personal photo in directory, personal email, emergency contact extras) are optional in the UI, and the employee app works without them | 4, 5 |
| Consent must be free, specific, given **per purpose**, provable (time and method recorded), and given by someone with full capacity | IR 11(1) | Consent ledger: who, what purpose, text version, timestamp, channel, withdrawal. Append-only | 2 |
| **Explicit consent (موافقة صريحة)** for sensitive data, credit data, and decisions based solely on automated processing, *when consent is the basis* | IR 11(2) | Separate explicit-consent UI component with no pre-ticked boxes. Any fully automated decision affecting an employee is either avoided (human-in-the-loop) or gated by explicit consent | 2, 4 |
| Withdrawal at any time, at least as easy as giving consent. Processing stops without undue delay. Recipients are told | IR 12 | "Withdraw" button next to each consent in the employee app. A withdrawal event fans out to the connectors that received the data | 2, 5 |
| Legitimate-interest processing needs a documented balancing assessment first, and cannot cover sensitive data | IR 16(3) | LIA template in ai-workspace/knowledge (later card). Used for security logging and fraud detection | 2 |
| Purpose limitation: process only for the collection purpose. A new purpose needs a new basis and a new notice before processing | L Art 10, 11(1); IR 4(6), 18 | Purpose registry. Every API scope or report is tagged with a purpose. A new purpose = data-map change + notice update | 2 |
| Minimization: collect and keep only the minimum. SDAIA explicitly suggests **data maps** that link each field to a purpose | L Art 11(3); IR 19 | Data map (§5) is a required artifact. Schema review rejects fields with no purpose. Connectors pull only mapped fields from Jisr, ClickUp and Drive, not whole objects | 2, 3 |
| Accuracy: verify accuracy before processing. Suspend processing of inaccurate data that may cause harm | L Art 14; IR 22 | Validation of IDs, IBAN and dates. Reconciliation with Jisr flags mismatches and blocks payroll use of disputed fields | 3, 4 |
| **Copying official documents.** The controller must *refrain* from photographing or copying official documents (ID, iqama, passport) where the person is identifiable, unless a law requires it or a competent authority requests it. Copies it does hold must be protected and destroyed when the purpose ends | L Art 28; IR 31 | Default: store **document numbers and expiry dates, not scans**. Document upload per type is a tenant setting, off by default for ID/iqama/passport scans, with a legal-basis note. Scans get auto-destruction dates. **Lawyer question Q5** | 4 |

## 3. Privacy notice (سياسة الخصوصية / إشعار الخصوصية)

| Requirement | Source | Control | Phase |
|-------------|--------|---------|-------|
| Privacy policy available **before** collection: purpose, data collected, collection means, processing, storage and destruction, rights and how to use them | L Art 12 | Datropix policy (our controller role) on the website and login screen. A tenant-editable employee notice template (the customer is the controller) | 2 |
| At collection: legal basis, purpose, which fields are mandatory and which optional, who collects, recipients, **whether data is transferred or processed outside the Kingdom**, consequences of not providing, rights | L Art 13 | Notice generator fed from the data map and sub-processor register, so the foreign-processing statement stays true automatically | 2 |
| Also: controller identity and contact, DPO contact, retention period or criteria, how to withdraw consent | IR 4(1) | Same generator | 2 |
| Data collected from a third party (for example imported from Jisr): inform the person within **30 days** with categories and source, unless an exception applies (IR 4(4)) | IR 4(3) | Cutover task: tenant sends an "your data moved to Datropix" notice from the platform | 6 |
| Extra notice items for continuous monitoring, new technologies or automated decisions: means of collecting sensitive data, protection measures, whether decisions are solely automated | IR 4(5) | Attendance, geolocation and AI features each carry a feature-level notice | 4, 5, 7 |
| **[DRAFT]** Notice in clear, simplified language customarily used with the data subjects, which in practice means Arabic | S5 (new IR Art 18) | Arabic first, English second. Matches the QUALITY.md rule that Arabic comes first | 2 |
| Preferred contact channels for rights requests: email, SMS, national address, app, other | IR 10 | DSR intake in the employee app + email channel | 2, 5 |

## 4. Data subject rights and deadlines (حقوق صاحب البيانات)

| Right | Source | Deadline | Control | Phase |
|-------|--------|----------|---------|-------|
| To be informed | L 4(1); IR 4 | Before or at collection | §3 | 2 |
| Access, and a copy in a "commonly used electronic format" (printed copy if feasible) without exposing other people's data | L 4(2)-(3); IR 5, 6 | **30 days**, extendable by **30 more** with advance notice and reasons (IR 3(1)(a)) | Self-service "My data" export (JSON + PDF) in the employee app. An admin DSR console for the tenant (controller) with redaction of third-party data | 2, 5 |
| Correction, completion, update. Processing can be restricted while accuracy is checked. Recipients are told without delay. Supporting documents are destroyed after verification | L 4(4), 17; IR 7, 22 | 30 + 30 days | Change-request workflow → approve → propagate to connectors (Jisr, Drive) → audit. Uploaded proof gets auto-deleted | 2, 3, 4 |
| Destruction when no longer needed, on request, after withdrawn consent (when consent was the only basis), or after unlawful processing. Includes **backups** and requests to recipients to destroy | L 4(5), 18; IR 8 | 30 + 30 days, subject to legal retention (L 18(2)) | Retention engine + "legal hold" flag. Backups need a destruction design (for example per-tenant or per-subject encryption keys with crypto-shredding, or backup expiry within a stated window). **Q7** | 1 (backup design), 2 |
| Identity verification before acting. Every request recorded, oral ones included | IR 3(1)(c)-(d) | — | DSR log with status timestamps for SLA tracking | 2 |
| Refusal allowed if repetitive, manifestly unfounded or disproportionate, with reasons to the requester | IR 3(2) | — | Refusal reason codes | 2 |
| **[DRAFT]** A request unanswered after 30 days (+extension) is deemed rejected and the person may complain to SDAIA | S5 | — | SLA alert at day 20 and day 28 | 2 |
| Complaint to SDAIA within **90 days** of the incident or of awareness | IR 37 | — | Informational, shown in notices | 2 |

As processor we do not decide DSRs. We give the controller tools and forward any request that reaches us (DPA clause).

## 5. Records of processing (سجل أنشطة المعالجة) and the data map

| Requirement | Source | Control | Phase |
|-------------|--------|---------|-------|
| Written record kept for the processing period **plus 5 years**. Content: controller contact, DPO, purposes, data and subject categories, retention per category, recipients, **transfers outside KSA with legal basis and recipients**, security measures | L 31; IR 33 | Machine-readable data map in the repo (field → purpose → legal basis → retention → recipients → storage location → transfer flag), generating a ROPA per tenant. SDAIA templates to be used (IR 33(6)) | 2 |
| Disclosures recorded with date, method and purpose | IR 20(6) | Disclosure log table (exports, connector pushes, government file generation) | 2 |
| Further processing and new purposes referenced in the record | IR 18 | Data-map change = PR with review | 2 |

## 6. Retention and destruction (الاحتفاظ والإتلاف)

| Requirement | Source | Control | Phase |
|-------------|--------|---------|-------|
| Destroy without undue delay when the purpose ends. Data may be kept only in non-identifying form | L 18(1); L 11(4) | Retention policy per data category per tenant. **No statutory defaults yet**: T-0006 does not cover retention periods (out of its scope). The periods are an open expert question (**Q13**); until answered, each tenant sets its own period and the engine ships with no built-in default | 2, 4 |
| Must keep where a law sets a period (destroy at the end of that period or when the purpose ends, whichever is longer) or where a court case needs it | L 18(2) | `legal_hold` with reason and expiry. EOS and payroll records follow the statutory period | 2 |
| Destruction means unreadable, irretrievable, or impossible to link to a person | L 1(7) | Hard delete + key destruction. Anonymization option for analytics | 2 |
| Anonymization must make re-identification impossible and be re-evaluated over time. Anonymized data is not personal data | IR 9 | Aggregates in reports and dashboards use k-thresholds (no group smaller than N) | 4, 7 |
| Terminated employee: data stays only for legal periods | L 18 | Offboarding job schedules destruction dates per category | 4 |
| End of tenant contract: return then destroy | DPA (IR 17(1)(c)) | Tenant export + verified destruction certificate | 2, 7 |
| Connector caches (Jisr pulls, Drive files) count as copies | IR 8(2)(c) | Caches carry TTLs. Raw connector payloads are not kept after parsing beyond the debug TTL | 3 |
| Names of a loan's guarantors (`loans.guarantor_names`, `loan_additions`) and the description: people who are often not our users. Request and additions never change (Owner's rule, kept by the database), so correction and destruction need their own controlled way | L 4(4)-(5), 18; IR 8 | Audited redaction: the text goes, who redacted it and when stays; a retention period after the loan is closed. **Open (T-0279 q1030-2), before real customer data** | 6 |

## 7. Sensitive data in HR (البيانات الحساسة)

L Art 1(11) defines sensitive data as: racial or ethnic origin; religious, intellectual or political belief; **security criminal convictions and offenses**; biometric or genetic data used to identify a person; **health data**; and data indicating that one or both parents are unknown. Health data (L 1(13)) covers physical, mental and psychological condition and health services received.

| HR data item | Sensitive? | Notes / control | Phase |
|--------------|-----------|-----------------|-------|
| Health certificate (الشهادة الصحية, municipal certificate for food-handling staff. Relevant to food-industry tenants) | Likely **health data**: it shows medical screening results/fitness. **Lawyer Q3** | Store certificate number, issue and expiry dates and status, not the medical content. File scans restricted to a "health-data" role. IR 26 controls: least access, documented processing stages, named owner per stage | 4 |
| Sick leave (إجازة مرضية) with medical report or diagnosis | **Health data** | Store dates, leave type, and the approved/attached flag. Diagnosis text is not a field. Medical attachments sit in an isolated store, are visible only to the HR health role (not the line manager), and are auto-destroyed after the retention period | 4 |
| Work injury, occupational disease, disability flags, medical insurance class | Health data (insurance class alone: probably not, **UNVERIFIED**) | Same isolation | 4, 7 |
| Criminal record / police clearance (شهادة خلو سوابق) | **Sensitive** ("security criminal convictions and offenses") | Do not store by default. If a tenant enables it: status-only field + explicit legal basis + DPIA | 4 |
| Disciplinary records (الجزاءات) | Not in the L 1(11) list, so not sensitive by definition. High impact on rights though, so treat as restricted | Role-restricted, audited, retention-limited | 4 |
| Religion | **Sensitive** (L 1(11)). Three statutory rules differ by religion: Hajj leave (Art. 114), Ramadan hours for Muslims only (Art. 98, T-0006 R-WH-02) and Iddah leave length (Art. 160, T-0006 R-OL-04) | Do **not** store a religion field. Apply the three rules without one (design below, §7.1). **Q4** | 4 |
| Nationality | Not listed as sensitive. Could indirectly reveal ethnic origin. Needed for Nitaqat, GOSI and Muqeem | Store it (law and contract basis). Do not use it in analytics beyond legal needs | 4 |
| National ID / iqama number | Personal data (L 1(4) names "personal identification number"), not sensitive | Encrypt at rest (field-level), mask in UI (last 4 digits), full value only for roles that file government returns | 2, 4 |
| Fingerprint or face template from attendance devices | **Biometric = sensitive** | Prefer device-side matching. Store only the attendance events, never templates. If templates must be stored: explicit legal basis or explicit consent + DPIA. **Phase 3**: the biometric attendance connector imports attendance **events only** (employee reference, time, device, direction), never templates or images | 3, 4, 5 |
| Bank IBAN, salary, loans/advances | Personal data. Salary advances are not "credit data" from a financing entity, **UNVERIFIED** | Field-level encryption, payroll role only | 4 |

General controls for sensitive data: legitimate interest is never a basis (L 6(4)); explicit consent where consent is the basis (IR 11(2)(a)); a DPIA is always required (IR 25(1)(a)); fines for disclosing it with intent to harm (L 35: up to 2 years prison and/or SAR 3,000,000).

### 7.1 Religion-dependent labor rules without a religion field (design proposal, non-legal)

Goal: the time and leave engines apply Art. 98, Art. 114 and Art. 160 correctly, and the product never
holds a field that says "this person is Muslim / not Muslim". Each rule gets the smallest input it needs,
set by HR, recorded as an HR decision.

| Rule | Input the engine uses (instead of religion) | Who sets it, default | Legal basis tag | Audit |
|------|---------------------------------------------|----------------------|-----------------|-------|
| **Ramadan hours** (Art. 98: max 6 h/day, 36 h/week, Muslims only; T-0006 R-WH-02, TC-OT-02) | Per-employee **schedule assignment** "Ramadan reduced hours applies: yes/no" (a work-schedule setting, like a shift pattern). The time module reads it only during the Ramadan date range | HR. **Default = yes** for every employee (safe side: an error gives an employee fewer required hours, never unpaid overtime). HR switches it off case by case | `law` (Art. 98) | Every change audited (who, when, before/after, reason) |
| **Iddah leave** (Art. 160: 4 months 10 days vs 15 days; T-0006 R-OL-04) | Duration chosen by HR **per leave request** from the two statutory options (4 m 10 d or 15 d), plus the unpaid extension for pregnancy | HR, on the request. No default; the request cannot be approved without a choice | `law` (Art. 160) | The request record keeps the chosen option and approver |
| **Hajj leave** (Art. 114, T-0006 R-OL-05) | Per-request HR decision (eligibility checked by HR; the engine checks only service ≥ 2 years and "not taken before in this service") | HR, on the request | `law` (Art. 114) | The request record |

Controls that go with it:
- Nobody may add a "religion" field, filter, report column or export that derives it. Reports must not group or
  list employees by the Ramadan flag (it would turn the flag into a religion list).
- The Ramadan flag and the Iddah option are visible only to the HR roles that manage schedules and leave, not
  to line managers or analytics (same restriction as other sensitive fields, if Q4 says it is sensitive).
- Not sent to any AI model or foreign sub-processor (§10.3 deny list).
- The flag is an HR scheduling decision, not a declaration collected from the employee.

Open point for the lawyer (**Q4**): is the Ramadan flag, or the chosen Iddah option, itself "data revealing
religious belief" and so sensitive? If yes: restricted role + DPIA (already required for HR sensitive data),
and the design above still holds. If no: it stays a normal schedule/leave setting. Either way no religion field.
Owner of the model change: claude-orch (domain-model.md §9, issue `reports/issues/2026-12-08_1400_religion-vs-ramadan-iddah.md`).

## 8. Breach notification (تسريب البيانات)

| Requirement | Source | Control | Phase |
|-------------|--------|---------|-------|
| **Controller → SDAIA within 72 hours** of becoming aware, if the incident may harm the data or the data subject. Through the National Data Governance Platform (منصة حوكمة البيانات الوطنية), per S11 | L 20(1); IR 24(1); S11 | For our controller data: Datropix files. For tenant data: the **tenant** files and we supply the facts | 1 (runbook) |
| Notification content: description, time and date, when discovered; data categories; number of subjects affected; risks; measures taken; whether subjects were told; contact | IR 24(1)(a)-(e) | Incident record schema holds exactly these fields, so the report can be generated within hours | 2 |
| Late information is allowed with justification. Keep copies of reports and corrective actions | IR 24(2)-(3) | Incident archive | 2 |
| Notify the affected people without undue delay if harm is possible, in simple language with advice | IR 24(5) | Bulk notification through the employee app, SMS and email, with templates in Arabic and English | 2, 5 |
| Processor → controller "without undue delay" | IR 17(1)(d) | DPA: our commitment to notify within 24 h of awareness (internal target, **to confirm with lawyer Q8**) | 2 |
| NCA reporting duties stay separate and apply in addition | IR 24(4) | Runbook lists NCA channel if applicable (§12) | 1 |
| **[DRAFT]** The harm threshold for notifying SDAIA is removed: any breach, damage or unauthorized access goes to SDAIA within 72 h | S5 (IR Art 24) | Design now for "notify always". Detection and audit must be good enough to scope any incident within 72 h | 1, 2 |
| A leaked or stolen **connector session** counts as unauthorized access to that tenant's external HR data, so it is a reportable breach | IR 1(3) definition | Session store: per-tenant encryption keys, access logged, anomaly alerts, one-click revoke. Incident playbook "connector credential compromise" | 3 |

## 9. DPO, impact assessment, registration

| Requirement | Source | Applies to us? | Control | Phase |
|-------------|--------|----------------|---------|-------|
| **DPO (مسؤول حماية البيانات)** required if: public entity at large scale; primary activities need regular, continuous, large-scale monitoring; or **core activities consist of processing sensitive data** | IR 32(1) | As controller of our own users: probably not. Customers (controllers) whose HR data includes health data *might* trigger it. **Q2**. [DRAFT] widens triggers and requires DPO contact details on SDAIA's platform | Name a DPO anyway (internal or contractor) before Phase 6. DPO contact goes in notices and the DSR channel | 6 |
| **DPIA (تقييم الأثر)** required for: sensitive data; **collecting, comparing or linking two or more data sets from different sources**; continuous large-scale processing, monitoring, **new technologies or automated decisions**; products likely to seriously harm privacy | L 22; IR 25 | **Yes, several triggers.** Our core design compares Jisr, ClickUp and Drive data (linking sources), holds health data, and plans AI features. Minimum DPIA content is in IR 25(2) | A DPIA per module, written by us as a template for the controller, reviewed at each phase gate. The controller signs its own | 3 (connectors), 4 (HR), 5 (mobile/attendance), 7 (AI) |
| **Registration in the National Register of Controllers (السجل الوطني للمتحكمين)** on the National Data Governance Platform (dgp.sdaia.gov.sa) | L 30(4)(c); IR 34; Rules per S6 | Per S6: mandatory if a controller **processes sensitive data** or its **main activity is based on processing personal data**. Customers processing health data → likely must register. Datropix as a controller for its own users → **Q1**. [DRAFT] adds "transfers or discloses personal data outside KSA" as a trigger | Phase 6 checklist: pilot's registration status confirmed; Datropix decision documented. Process per S6: online via NDGP, a representative authorized through the Saudi Business Center (المركز السعودي للأعمال), no fee currently, renewal notice 30 days before expiry | 6 |
| Cooperate with SDAIA requests. [DRAFT] answer within 20 business days | L 30(3); S5 | Yes | Compliance mailbox owned by the DPO | 6 |

## 10. Cross-border transfer (نقل البيانات خارج المملكة), including AI models abroad

### 10.1 What the rules say (TR v2.0, S3)
- A transfer or disclosure abroad is allowed only for a listed purpose (L 29(1)), which includes TR Art 2: (1) central processing operations that enable the controller's activities, (2) **providing a service or benefit to the data subject**, and (3) scientific research. TR Art 1(3) names **human-resources operations** as an "operational process".
- Conditions (L 29(2)): no harm to national security; an **adequate level of protection** in the destination (SDAIA list, TR Art 3); and transfer of the **minimum** data needed.
- Without adequacy, the exemption cases in TR Art 4(2) apply, each with **appropriate safeguards**: **Standard Contractual Clauses (SCCs)** issued by SDAIA, Binding Common Rules, or a certificate of accreditation. For case (D), "service or benefit directly to the data subject", the certificate route requires that **the data is not sensitive**.
- **Risk assessment (تقييم مخاطر النقل)** is required before any transfer under TR Art 4, and for **continuous or widespread transfer of sensitive data** (TR Art 7). SDAIA issued non-binding risk-assessment guidelines in Feb 2025 (S8).
- Onward transfers stay subject to the Law (TR Art 5). The exemption stops, and the transfer must stop, if safeguards are not applied or SDAIA finds them inadequate (TR Art 6).
- Adequacy list: still **not published** as of mid-2025 per S13. I found no 2026 publication (**UNVERIFIED** for Dec 2026). Assume SCCs are needed.
- SDAIA SCC templates exist, including controller-to-processor and processor-to-processor modules (S7).
- **[DRAFT] new IR Art 23: controllers must store personal data inside KSA.** Transfers stay possible under the transfer rules (S5).

### 10.2 Engineering consequences
| Requirement | Control | Phase |
|-------------|---------|-------|
| Primary storage in KSA | All databases, object storage, backups and logs that hold **real** personal data sit in a **KSA cloud region** from day one. Feeds T-0002 (cloud provider research). This meets the [DRAFT] localisation rule ahead of time. **Accepted exception (ADR-0004, CONSTRAINTS §4):** STAGING may run in AWS UAE (me-central-1) until AWS KSA is live, with **synthetic data only** — no real personal data and no real connector secrets there. This is not a transfer because no personal data is involved | 1 |
| Every non-KSA sub-processor (email, SMS, error tracking, analytics, LLM) is a transfer | Sub-processor register with: country, purpose (TR Art 2 category), safeguard (SCC module signed), risk-assessment link, data fields sent. No vendor goes live without these | 2 |
| Minimum data abroad | Egress allow-list per vendor: a schema of fields allowed to leave. Errors and logs scrubbed of PII before they reach any foreign tool | 1, 2 |
| Notices must say data goes abroad | Notice generator reads the register (§3) | 2 |

### 10.3 AI / LLM hosted outside KSA on employee data
Reading (non-legal): sending employee data in a prompt to an LLM API hosted abroad **is a transfer or disclosure outside the Kingdom** (L 1(9) defines transfer as moving data "from one place to another for Processing"). As processor, we would make that transfer for the controller (the tenant). So:
1. **Off by default per tenant.** The tenant (controller) must opt in. It is a new sub-processor, so the IR 17(5)(c) objection right applies.
2. **No sensitive data to foreign LLMs** (health, criminal, biometric, religion). The certificate route excludes sensitive data, and continuous transfer of sensitive data triggers a mandatory risk assessment. Enforce this with a field-level deny list at the AI gateway, not by prompt instructions.
3. **Pseudonymize before sending.** Replace names, IDs, IBANs and phone numbers with tokens and re-identify inside KSA after the response (IR 1(7) defines pseudonymisation).
4. **SCC (controller-processor or processor-processor) + transfer risk assessment** signed with the LLM vendor. The vendor must offer no training on our data and zero or short retention. Record the vendor in the ROPA.
5. **Prefer a KSA-hosted model** for anything touching identifiable employee data. A foreign model is limited to non-personal tasks, for example drafting a policy text with no employee data.
6. **Automated decisions:** no AI output decides on hiring, pay, discipline or termination without human approval. Otherwise IR 11(2)(c) explicit consent + IR 25 DPIA + IR 4(5) notice apply.
7. **Prompt and output logging** stays in KSA under the same retention rules. The SDAIA Generative AI guidelines (S12, non-binding) also recommend governance, logging and human review.
→ Lawyer questions Q9 and Q10. Phase: AI gateway design in 7. The deny list and pseudonymizer are specified in 2 so that no early feature bypasses them.

## 11. Security controls expected

| Requirement | Source | Control | Phase |
|-------------|--------|---------|-------|
| Organizational, administrative and technical measures, including **during transfer** | L 19 | TLS 1.2+ everywhere, HSTS. Encryption at rest. Field-level encryption for national ID, IBAN, salary and health fields | 1, 2 |
| Comply with NCA controls, or recognized best practice if not obliged to follow NCA | IR 23(2) | See §12. Baseline: NCNICC-1:2025 for us + ISO 27001 roadmap | 1 |
| Confidentiality survives the end of employment or contract | L 41 | Staff and contractor NDAs. Agents never copy personal data into ai-workspace (CONSTRAINTS / QUALITY D) | 1 |
| Health data: least-privilege access, role separation, every processing stage documented with an owner | L 23; IR 26 | "Health data" permission separate from "HR admin". Access to health records audited and reviewed monthly | 4 |
| Tenant isolation | QUALITY C | Isolation tests required | 2 |
| Saved third-party sessions (private ADR) | IR 23; L 19 | Stored only in the secret store, encrypted with **per-tenant keys**. Never in the DB in plain text, never in logs. Scope-limited use through one adapter. Revocable by the tenant at any time. Session use logged per action (who triggered it, what was read or done). Explicit consent screen naming the HR user whose session is used. No password storage. A third-party ToS legal gate applies before any external tenant (T-0003) | 3 |
| Audit trail of mutations to sensitive data | QUALITY D | Immutable audit log (who, what, before/after, when), kept in KSA | 2 |
| Backups protected and destroyable | IR 8(2)(c) | Encrypted backups in KSA with a defined expiry | 1 |

## 12. NCA controls relevant to a SaaS holding employee data (brief)

| Framework | Applies when | Relevance | Source |
|-----------|--------------|-----------|--------|
| **NCNICC-1:2025**, Cybersecurity Controls for Private Sector Entities Not Considered Critical Infrastructure | Private entities in KSA that are not CNI. Category A (>250 FTE or >SAR 200m revenue): 65 controls. Category B (6-249 FTE or SAR 3m-200m): 26 controls, some "recommended". Per S10, mandatory for A and B. Themes: governance, defence, third-party and cloud | **Most likely applies to Datropix itself** once it has staff, and to private customers. The third-party/cloud theme means customers will ask us for evidence | S10 (secondary). Official NCA text not read: **UNVERIFIED** details |
| **ECC (Essential Cybersecurity Controls)** | Government entities, CNI operators and their service providers | Only if we sell to government or CNI customers (Phase 7) | https://nca.gov.sa/ecc-en.pdf (not read in full; scope per S9 context) |
| **CCC-2:2024**, Cloud Cybersecurity Controls | Cloud service providers and tenants in scope (government, CNI-owning or CNI-hosting private entities). Supersedes CCC-1:2020. The NCA page says the update reflects changes to data-localization requirements | Phase 7 if we target government or CNI customers: we would need to be a CCC-compliant CSP and our IaaS provider must be too | S9 |
| NCA incident reporting | Entities under NCA frameworks | Runbook placeholder (IR 24(4)) | IR 24(4) |

## 13. Phase summary (what each phase must deliver for PDPL)

| Phase | PDPL deliverables |
|-------|-------------------|
| 1 Foundation | KSA region for all real personal data and backups (staging in AWS UAE allowed with synthetic data only, ADR-0004); encryption at rest and in transit; secret store; PII-free logging; breach runbook; backup expiry design; staff NDAs |
| 2 Platform core | Data map + ROPA generator; legal-basis and purpose tags; consent ledger; notice generator (Arabic first); DSR console + SLA timers; retention engine + legal hold; disclosure log; audit log; sub-processor register + change notifications; DPA template; incident record schema; egress allow-list; AI deny list + pseudonymizer spec |
| 3 Connectors | Minimal-field pulls; biometric attendance connector imports events only, never templates (§7); cache TTLs; connector session security (per-tenant keys, revoke, consent screen, action log); connector-compromise playbook; DPIA for linking data sets |
| 4 Core HR | Sensitive-field design (health certificate, sick leave, no religion field — Ramadan schedule flag + per-request Iddah/Hajj choice per §7.1, no criminal record by default); document-copy policy (Art 28); health-data role; offboarding destruction schedule; DPIA |
| 5 Mobile | Employee "My data" + withdraw-consent + DSR intake; feature notices for attendance and location; biometric policy |
| 6 Cutover | Signed DPA with the pilot company; DPO named; pilot's registration status checked; DPIA signed by the controller; 30-day "data source" notice (IR 4(3)); legacy copy destruction plan; lawyer sign-off on §14 |
| 7 Expansion | Multi-customer DPA + SCCs for every foreign sub-processor; transfer risk assessments; AI gateway (opt-in, pseudonymized, KSA-model preferred); NCA ECC/CCC readiness for government and CNI customers; anonymized benchmarks |

## 14. Open questions for a lawyer (Saudi-licensed)

| # | Question |
|---|----------|
| Q1 | Must Datropix register in the National Register of Controllers as a controller (our own users), given that our "main activity" is processing personal data, although mostly as a processor? Does registration apply to processors at all? |
| Q2 | Does an HR SaaS customer whose HR records include health data (sick leave, health certificates) have "core activities consisting of processing sensitive data" (IR 32(1)(c)), so that it must appoint a DPO? Should Datropix appoint one? |
| Q3 | Is a municipal health certificate (status + expiry) health data under L Art 1(13), or only the medical results behind it? |
| Q4 | Three Labor Law rules differ by religion: Ramadan hours (Art. 98, Muslims only), Iddah length (Art. 160) and Hajj leave (Art. 114). (a) Can an employer record religion for these, and on which basis? (b) If not, is our design in §7.1 acceptable: a per-employee "Ramadan reduced hours applies" schedule flag set by HR (default on) and a per-request HR choice for Iddah and Hajj? (c) Is that flag, or the chosen Iddah option, itself "data revealing religious belief" (L 1(11)) and so sensitive data needing a restricted role and DPIA? |
| Q5 | Art 28 / IR 31 (copying official documents): which laws or authorities make copying iqama, passport and ID **required** for employers (e.g., MHRSD file, GOSI, Muqeem)? Can an HR system store scans by default? |
| Q6 | Is the employment contract (L 6(2)) a sufficient basis for all core HR processing, including attendance biometrics, or is explicit consent needed for biometrics? |
| Q7 | Do backups have to be purged per data subject on a destruction request, or is a documented backup expiry window acceptable ("in accordance with relevant regulatory requirements", IR 8(2)(c))? |
| Q8 | What maximum processor → controller breach-notice time should our DPA promise so that customers can meet SDAIA's 72 h? |
| Q9 | Is sending pseudonymized employee data to a foreign LLM API a "transfer" under L 29 if re-identification keys never leave KSA? Which TR Art 4(2) exemption case fits (central processing vs service to the data subject), and which SCC module applies (processor-processor)? |
| Q10 | If the [DRAFT] IR Art 23 localisation is adopted, does transient processing abroad (an LLM call with no storage) breach "store within KSA"? |
| Q11 | Saved third-party sessions: who is the controller of the session itself (tenant or individual HR user)? Is the consent screen enough? Does acting in a third-party system on the user's behalf create a disclosure that must appear in notices? (Linked to T-0003.) |
| Q12 | Status of the Oct 2026 draft IR amendments: adopted? In force from which date (S5 says 60 days after Gazette publication)? |
| Q13 | Labor-law and GOSI retention periods for payroll, attendance, contracts and disciplinary records. T-0006 does not cover retention, so §6 has **no statutory defaults** until this is answered. |
| Q14 | Does NCNICC-1:2025 apply to Datropix now (fewer than 6 FTE) and to its customers, and what evidence will customers be entitled to ask us for? |

## 15. What I did NOT verify
- The Arabic official texts (I read the SDAIA English translations).
- The Rules Governing the National Register of Controllers and the DPO appointment rules in their original SDAIA text (summaries via S6 only).
- The SDAIA SCC template text and the Feb 2025 risk-assessment guideline text (summaries via S7 and S8 only).
- NCNICC-1:2025 and ECC full texts (summary only). The dgp.sdaia.gov.sa portal blocked automated page fetches for some URLs.
- Whether the Oct 2026 draft amendments were adopted after 5 Nov 2026.
- Penalties: L 35 and L 36 read from S1. Enforcement practice not researched.
