# Staff & contractor confidentiality agreement (NDA) — DRAFT template
# اتفاقية السرية وعدم الإفصاح للموظفين والمتعاقدين — مسودة

> **DRAFT FOR THE LAWYER (T-0003). NOT LEGAL ADVICE.** claude-research wrote this as an engineering
> starting point. Nobody signs it until a Saudi-licensed lawyer has reviewed it (T-0003).
> Text in `[square brackets]` is a placeholder. **Never put a filled-in or signed copy in either repo.**
> Signed copies hold names, so they live only in the company's HR file.
>
> **مسودة للمحامي (T-0003) — ليست استشارة قانونية.** لا يوقَّع عليها قبل مراجعة محامٍ سعودي مرخَّص.
> النسخ الموقَّعة لا تُحفظ في أي مستودع (لا العام ولا الخاص).

| Field | Value |
|-------|-------|
| Card | T-0055 (from T-0016 review F7; pdpl-checklist §11 row "L 41" and §13 Phase 1 "staff NDAs") |
| Author | claude-research |
| Written | 2026-12-08 |
| Sources checked | 2026-12-08 (see §5) |
| Status | DRAFT, waiting for lawyer review (T-0003) |
| Template version | v0.1 |

---

## 1. Why we need it (short)

- **PDPL Art 41:** anyone who processes personal data must keep it confidential **even after the job or
  contract ends** [S1, S2]. Our checklist turns this into a Phase 1 control: staff and contractor
  NDAs (pdpl-checklist §11, §13).
- **Controller duty to bind its agents:** the controller must take the administrative and technical
  steps needed so that its people comply with Art 41 [S3]. Our customers (controllers) will ask us,
  as their processor, to show this. A signed NDA per person is that evidence.
- **Saudi Labor Law Art 65:** the worker must keep the employer's technical, commercial and industrial
  secrets [S4]. Article number: one HRSD page lists the same text under Art 64, so the number is
  **UNVERIFIED** until checked against the official Arabic text.
- This NDA is **not** a non-compete. Labor Law Art 83 sets separate conditions for non-compete clauses
  (written, limited in time, place and type of work; commonly reported as max 2 years) [S5, S6].
  We left non-compete out on purpose (decision D4 in the card).

## 2. Who signs and when (roles only)

| # | Role | Signs which version | When | Re-sign when |
|---|------|---------------------|------|--------------|
| 1 | Founder / company signatory (the Owner role) | Signs **for the company** on every agreement | Same day as the other party | — |
| 2 | Employee (full-time or part-time) with access to code, systems or any customer data | Employee version (Parts A + B) | **Before** first access to any non-public system: production, staging with real data, private repo, secret store, customer support tools | Role change that adds access to real personal data; new template version |
| 3 | Intern / trainee (تدريب تعاوني) | Employee version | Before first access | Same as 2 |
| 4 | Freelancer / contractor (individual) | Contractor version (Parts A + C) | Before first access; attached to the service contract | Contract renewal; new template version |
| 5 | Contractor company (its people touch our systems) | Contractor version, signed by the firm; the firm makes each of its people sign an equal undertaking (C.3) | Before the first person gets access | Contract renewal |
| 6 | Advisor / investor / partner who sees business plans but **no** personal data | Business-only NDA (Part A + clause 7; see part map at the end of §4) | Before the first confidential disclosure | — |
| 7 | Vendor that **processes** customer personal data for us (cloud, email, monitoring) | **Not this NDA.** Needs a data processing agreement (DPA, Phase 2 template, pdpl-checklist §13) | — | — |
| 8 | Customer (tenant) staff, including the pilot company's users | **Not this NDA.** Covered by the customer agreement and DPA | — | — |
| 9 | AI agents (Claude Code roles) | **Not a signatory** — an agent is not a person. The human who runs the agents is covered by row 1 or 2. Agents are bound by CONSTRAINTS / QUALITY D (no real personal data in any file) | — | — |

Rules for the list:
- **No access before signature.** Access is granted only after the signed copy is filed (an access
  checklist item for claude-devops when staff onboarding exists — proposed follow-up, not built here).
- Keep a **signature register** (role, template version, date signed, date access granted, date access
  removed, date data-return certificate received). The register holds names, so it lives in the
  company HR file, **not in any repo**.
- Leavers: remove access on the last day and collect the data-return certificate (clause 7) within the
  stated period.

## 3. Template — Arabic (النص العربي هو المرجع عند الاختلاف)

**اتفاقية السرية وعدم الإفصاح**

أُبرمت هذه الاتفاقية بتاريخ [التاريخ الهجري] الموافق [التاريخ الميلادي] بين:
1. **[اسم الشركة]**، سجل تجاري رقم [—]، ويمثلها [الصفة] (ويُشار إليها بـ "الشركة")؛
2. **[الاسم]**، هوية/إقامة رقم [—]، بصفته [موظف / متعاقد] (ويُشار إليه بـ "الطرف الملتزم").

**البند 1 — التعريفات**
1.1 **المعلومات السرية:** كل معلومة غير منشورة للعموم يطّلع عليها الطرف الملتزم بسبب عمله، بأي شكل كانت، ومنها: الشفرة المصدرية، التصاميم، الخطط، الأسعار، بيانات العملاء، بيانات الدخول والمفاتيح، التقارير الأمنية، ومعلومات أنظمة الأطراف الأخرى.
1.2 **البيانات الشخصية:** كما عرّفها نظام حماية البيانات الشخصية، ومنها بيانات موظفي عملاء الشركة.
1.3 **البيانات الحساسة:** كما عرّفها النظام، ومنها البيانات الصحية والحيوية (البصمة والوجه).
1.4 **العميل:** كل منشأة تستخدم خدمات الشركة. العميل هو جهة التحكم في بيانات موظفيه، والشركة جهة معالجة لها.

**البند 2 — الالتزام بالسرية**
2.1 يحافظ الطرف الملتزم على سرية المعلومات السرية والبيانات الشخصية، ولا يفصح عنها لأي شخص إلا لمن تقتضي حاجة العمل اطلاعه عليها داخل الشركة.
2.2 لا يستخدمها إلا لأداء عمله لدى الشركة، ووفق تعليماتها المكتوبة.
2.3 لا ينسخها ولا ينقلها إلى أجهزة أو حسابات أو خدمات غير معتمدة من الشركة، ومنها حسابات البريد الشخصية وأدوات الذكاء الاصطناعي العامة.

**البند 3 — البيانات الشخصية (نظام حماية البيانات الشخصية)**
3.1 لا يعالج الطرف الملتزم أي بيانات شخصية إلا بقدر ما يلزم لمهمته (مبدأ الحد الأدنى)، وفي الأنظمة المعتمدة فقط.
3.2 لا ينقل بيانات شخصية خارج المملكة، ولا يتيح الوصول إليها من خارجها، إلا بإذن كتابي من الشركة يستند إلى أساس نظامي.
3.3 لا يطّلع على بيانات حساسة إلا إذا منحته الشركة صلاحية مخصصة لذلك.
3.4 يُبلغ الشركة **دون تأخير، وخلال 24 ساعة كحد أقصى** من علمه، بأي تسريب أو وصول غير مصرح به أو اشتباه في ذلك، ويتعاون في الاحتواء، ولا يتواصل مع الجهات أو أصحاب البيانات بشأنه إلا بتكليف من الشركة.
3.5 يُحيل أي طلب من صاحب بيانات أو من عميل أو من جهة رسمية يصله مباشرة إلى الشركة فورًا، ولا يرد عليه بنفسه.
3.6 يعلم الطرف الملتزم أن مخالفة أحكام النظام قد تعرّضه للعقوبات الواردة فيه، إضافة إلى ما يترتب على هذه الاتفاقية.

**البند 4 — الاستثناءات**
لا يشمل الالتزام ما يلي، بشرط أن يثبته الطرف الملتزم: (أ) ما أصبح متاحًا للعموم دون خطأ منه؛ (ب) ما كان لديه بصورة نظامية قبل التعاقد دون التزام بالسرية؛ (ج) ما يلزم الإفصاح عنه بموجب نظام أو أمر من جهة مختصة، وعندها يُخطر الشركة مسبقًا متى سمح النظام بذلك، ولا يفصح إلا عن القدر المطلوب.
**لا تنطبق الاستثناءات (أ) و(ب) على البيانات الشخصية.**

**البند 5 — الأمن**
5.1 يلتزم بسياسات أمن المعلومات لدى الشركة، ومنها: التحقق متعدد العوامل، عدم مشاركة كلمات المرور أو المفاتيح، قفل الأجهزة، وعدم تخزين البيانات الحقيقية في بيئات الاختبار أو المستودعات البرمجية.
5.2 يُبلغ فورًا عن فقدان جهاز أو اشتباه في اختراق حسابه.

**البند 6 — مدة الالتزام**
6.1 تسري الاتفاقية من تاريخ توقيعها وطوال مدة العمل أو التعاقد.
6.2 يستمر الالتزام بعد انتهاء العلاقة لأي سبب:
  - **للبيانات الشخصية: دون حد زمني** (المادة 41 من نظام حماية البيانات الشخصية).
  - للأسرار التجارية والفنية: ما دامت سرية.
  - لبقية المعلومات السرية: **[خمس (5)] سنوات** من تاريخ انتهاء العلاقة.

**البند 7 — إعادة البيانات وإتلافها**
7.1 عند انتهاء العلاقة، أو عند طلب الشركة في أي وقت، يُعيد الطرف الملتزم كل ما لديه من معلومات سرية وبيانات شخصية، ويُتلف أي نسخة منها على أجهزته أو حساباته، خلال **[5] أيام عمل**.
7.2 يسلّم الشركة **إقرارًا مكتوبًا** بإتمام الإعادة والإتلاف (الملحق 1).
7.3 إن ألزمه نظام بالاحتفاظ بنسخة، يُخطر الشركة كتابيًا، ويبقى ملتزمًا بالسرية تجاهها.

**البند 8 — الملكية**
تبقى المعلومات السرية ملكًا للشركة أو لعملائها، ولا تمنح هذه الاتفاقية الطرفَ الملتزم أي حق عليها.

**البند 9 — الإخلال**
9.1 للشركة عند الإخلال أن تتخذ ما يتيحه النظام، ومنها الإجراءات التأديبية للموظف وفق نظام العمل ولائحة تنظيم العمل، وفسخ عقد المتعاقد، والمطالبة بالتعويض عن الضرر أمام الجهة المختصة.
9.2 [مكان محجوز للمحامي: هل يُضاف شرط جزائي؟ لم نُضِفه — انظر القرار D5 في البطاقة.]

**البند 10 — النظام الواجب التطبيق وتسوية النزاعات**
10.1 تخضع هذه الاتفاقية لأنظمة المملكة العربية السعودية.
10.2 يُختص بنظر النزاع: للموظف، **المحاكم العمالية** المختصة؛ وللمتعاقد، **[المحكمة المختصة في مدينة —]**. [للمحامي: تأكيد الاختصاص، وهل يُتاح التحكيم للمتعاقدين.]
10.3 حُررت الاتفاقية باللغتين العربية والإنجليزية، **والنص العربي هو المعتمد** عند الاختلاف.

**البند 11 — أحكام عامة**
11.1 لا تُعدّل هذه الاتفاقية إلا كتابةً وبتوقيع الطرفين.
11.2 إذا بطل حكم منها بقيت بقية الأحكام سارية.
11.3 لا تُخلّ هذه الاتفاقية بأي التزام بالسرية وارد في عقد العمل أو عقد الخدمة أو في الأنظمة.

**الجزء (ج) — أحكام إضافية للمتعاقدين فقط**
ج.1 يعمل المتعاقد بصفته مستقلًا، ولا يعالج البيانات الشخصية إلا وفق تعليمات الشركة المكتوبة.
ج.2 لا يستعين بمتعاقد من الباطن له وصول إلى معلومات سرية أو بيانات شخصية إلا بموافقة كتابية مسبقة من الشركة.
ج.3 إذا كان المتعاقد منشأة، فإنها تُلزم كل فرد من أفرادها يصل إلى المعلومات بتعهد سرية لا يقل عن هذه الاتفاقية، وتبقى مسؤولة عنهم أمام الشركة.
ج.4 تحق للشركة مراجعة التزامه بهذه الاتفاقية بإشعار معقول.

**التوقيعات**
عن الشركة: [الصفة] — التوقيع: ____ — التاريخ: ____
الطرف الملتزم: ____ — التوقيع: ____ — التاريخ: ____

**الملحق 1 — إقرار إعادة البيانات وإتلافها**
أُقرّ أنا [الاسم] أنني في تاريخ [—] أعدت إلى الشركة كل ما لدي من معلومات سرية وبيانات شخصية، وأتلفت كل نسخة منها على أجهزتي وحساباتي، ولم أحتفظ بأي نسخة [إلا ما يلي بموجب النظام: —].
التوقيع: ____ — التاريخ: ____

---

## 4. Template — English (translation; the Arabic text prevails)

**Confidentiality and Non-Disclosure Agreement**

This Agreement is made on [Hijri date] corresponding to [Gregorian date] between:
1. **[Company name]**, CR no. [—], represented by [title] (the "Company"); and
2. **[Name]**, ID/Iqama no. [—], as [employee / contractor] (the "Recipient").

**1. Definitions**
1.1 **Confidential Information:** any non-public information the Recipient learns because of the work,
in any form, including source code, designs, plans, prices, customer data, credentials and keys,
security reports, and information about third-party systems.
1.2 **Personal Data:** as defined in the Personal Data Protection Law (PDPL), including the data of
customers' employees.
1.3 **Sensitive Data:** as defined in the PDPL, including health and biometric (fingerprint, face) data.
1.4 **Customer:** any organization that uses the Company's services. The Customer is the controller of
its employees' data; the Company is its processor.

**2. Duty of confidentiality**
2.1 The Recipient keeps Confidential Information and Personal Data confidential and discloses it only
to people inside the Company who need it for their work.
2.2 The Recipient uses it only to do the work for the Company and under the Company's written
instructions.
2.3 The Recipient does not copy or move it to devices, accounts or services the Company has not
approved, including personal e-mail and public AI tools.

**3. Personal data (PDPL)**
3.1 The Recipient processes Personal Data only as far as the task requires (data minimization) and
only in approved systems.
3.2 The Recipient does not transfer Personal Data outside the Kingdom, or make it reachable from
outside, without the Company's written permission based on a lawful ground.
3.3 The Recipient accesses Sensitive Data only with a permission the Company granted for that purpose.
3.4 The Recipient tells the Company **without delay, and no later than 24 hours** after becoming aware,
of any leak, unauthorized access or suspicion of either; helps contain it; and does not contact
authorities or data subjects about it unless the Company asks.
3.5 The Recipient passes any request from a data subject, a Customer or an authority received directly
to the Company at once and does not answer it personally.
3.6 The Recipient knows that breaking the PDPL may expose the Recipient to its penalties, in addition
to the consequences under this Agreement.

**4. Exceptions**
The duty does not cover information that the Recipient proves (a) became public without the
Recipient's fault; (b) the Recipient lawfully held before this Agreement without a duty of confidence;
or (c) must be disclosed by law or by order of a competent authority — in that case the Recipient
tells the Company first where the law allows and discloses only what is required.
**Exceptions (a) and (b) do not apply to Personal Data.**

**5. Security**
5.1 The Recipient follows the Company's information-security policies, including multi-factor
authentication, never sharing passwords or keys, locking devices, and never storing real data in test
environments or code repositories.
5.2 The Recipient reports a lost device or a suspected account compromise at once.

**6. Duration**
6.1 This Agreement applies from signature and for the whole employment or engagement.
6.2 The duty survives the end of the relationship for any reason:
  - **Personal Data: with no time limit** (PDPL Art 41).
  - Trade and technical secrets: for as long as they remain secret.
  - Other Confidential Information: **[five (5)] years** after the relationship ends.

**7. Return and deletion**
7.1 When the relationship ends, or whenever the Company asks, the Recipient returns all Confidential
Information and Personal Data and deletes every copy on the Recipient's devices and accounts within
**[5] business days**.
7.2 The Recipient gives the Company a **signed certificate** that return and deletion are complete
(Annex 1).
7.3 If a law requires the Recipient to keep a copy, the Recipient tells the Company in writing and the
duty of confidentiality continues for that copy.

**8. Ownership**
Confidential Information remains the property of the Company or its Customers. This Agreement grants
the Recipient no right in it.

**9. Breach**
9.1 On breach the Company may take any step the law allows, including disciplinary action for an
employee under the Labor Law and the work regulations, termination of a contractor's contract, and a
claim for damages before the competent authority.
9.2 [Placeholder for the lawyer: add a penalty clause? Not added — see decision D5 in the card.]

**10. Governing law and disputes**
10.1 This Agreement is governed by the laws of the Kingdom of Saudi Arabia.
10.2 Disputes go to: for an employee, the competent **Labor Courts**; for a contractor,
**[the competent court in — city]**. [Lawyer: confirm jurisdiction; is arbitration an option for
contractors?]
10.3 This Agreement is written in Arabic and English. **The Arabic text prevails** if they differ.

**11. General**
11.1 Changes are valid only in writing signed by both parties.
11.2 If a clause is invalid, the rest stays in force.
11.3 This Agreement does not reduce any duty of confidentiality in the employment contract, the
service contract or the law.

**Part C — Extra clauses for contractors only**
C.1 The contractor acts independently and processes Personal Data only under the Company's written
instructions.
C.2 The contractor uses no sub-contractor with access to Confidential Information or Personal Data
without the Company's prior written consent.
C.3 A contractor that is a company makes each of its people who access the information sign an
undertaking no weaker than this Agreement and stays responsible to the Company for them.
C.4 The Company may check the contractor's compliance with this Agreement on reasonable notice.

**Signatures**
For the Company: [title] — signature ____ — date ____
Recipient: ____ — signature ____ — date ____

**Annex 1 — Return and deletion certificate**
I, [name], confirm that on [date] I returned to the Company all Confidential Information and Personal
Data I held, deleted every copy on my devices and accounts, and kept no copy [except, as required by
law: —].
Signature ____ — date ____

Part map: **A** = clauses 1, 2, 4, 6, 8–11 (everyone) · **B** = clauses 3, 5, 7 (anyone with system or
personal-data access) · **C** = contractor clauses. The business-only NDA (row 6 in §2) uses Part A plus
clause 7 for documents, without clauses 3 and 5.

## 5. Sources

| ID | Source | URL | Accessed |
|----|--------|-----|----------|
| S1 | PDPL, official English text (SDAIA), Art 41 — via pdpl-checklist §0 S1 and §11 | https://sdaia.gov.sa/en/SDAIA/about/Documents/PersonalDataProtectionLaw.pdf | 2026-12-07 (checklist); not re-read today |
| S2 | myctrl.tools, PDPL Art 41 text (secondary, confirms "even after the end of the occupational or contractual relationship") | https://myctrl.tools/frameworks/sa-pdpl/article-41 | 2026-12-08 |
| S3 | Legal500, "The Personal Data Protection Law" (controller must ensure its agents comply with Art 41) | https://www.legal500.com/intelligence/saudi-arabia/privacy/the-personal-data-protection-law | 2026-12-08 |
| S4 | HRSD, "Workers' Obligations" (Labor Law Art 65(6): keep technical, commercial, industrial secrets) | https://hrsd.gov.sa/en/knowledge-centre/articles/319 | 2026-12-08 |
| S5 | Chambers Employment 2024 – Saudi Arabia (Art 83 non-compete conditions, 2-year cap) | https://practiceguides.chambers.com/practice-guides/employment-2024/saudi-arabia | 2026-12-08 |
| S6 | Qoyod, "Non-compete and confidentiality clause in Saudi Labor Law" (secondary) | https://www.qoyod.com/en/learn/non-compete-confidentiality-clause-saudi-labor-law/ | 2026-12-08 |

Accessed 2026-12-08 = seen in search results that day; S2–S6 were **not read in full**. The binding
texts are the Arabic originals in Umm Al-Qura.

## 6. Questions for the lawyer (add to T-0003)

| # | Question |
|---|----------|
| N1 | Is a separate NDA needed for employees, or should these clauses go into the employment contract (unified contract on Qiwa) as an annex? Does a Qiwa contract annex need registering? |
| N2 | Is the 5-year tail for non-personal confidential information reasonable and enforceable? Is "no time limit" for personal data acceptable as drafted? |
| N3 | Penalty clause (شرط جزائي): useful and enforceable for employees? For contractors? |
| N4 | Jurisdiction: Labor Courts for employees confirmed? Courts vs arbitration for contractors? |
| N5 | Is the 24-hour internal breach report right given the 72-hour SDAIA notice (pdpl-checklist §8, Q8)? |
| N6 | Labor Law article number for the secrecy duty: Art 65(6) or Art 64 (sources differ — UNVERIFIED)? |
| N7 | Is a signed NDA per person enough evidence for customers (controllers) that we bind our people under PDPL Art 41, or is more needed (training record, annual re-acknowledgement)? |

## 7. What I did NOT verify
- I did not re-read the official PDPL PDF today; Art 41 wording comes from the checklist (2026-12-07)
  and one secondary site (S2).
- Labor Law article numbering (N6) and Art 83 details come from secondary sources and HRSD snippets.
- The Arabic legal wording is mine, not a lawyer's.
