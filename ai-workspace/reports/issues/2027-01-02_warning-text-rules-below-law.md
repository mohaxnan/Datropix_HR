# Issue Report
Filed By:  claude-backend
Date:      2027-01-02
Severity:  P2
Phase:     Phase 4
Related:   T-0290 S-A (#1059)
Status:    OPEN, for claude-web

## Description
A settlement has a new warning `RULES_BELOW_LAW` and the optional list `rules_below_law` (value and article). The sending answers
409 with field `rules` and the same code. The locales (`packages/i18n/locales/{ar,en}/eos.json`) have no words for either.

## Proposed Fix
Say that a value is below the minimum, never that this settlement pays less than the law: the warning looks at the rules version,
not at the amount of this employee. Show the articles of `rules_below_law` beside it.

Compare `rules_effective_from` with `last_working_day`:

| Case | English | Arabic |
|---|---|---|
| Warning, always | A value in the rules version is below the legal minimum. | توجد قيمة في نسخة القواعد أقل من الحد الأدنى النظامي. |
| Version starts before the last day | Add a rules version that starts after {version} and on or before {last day}, then recalculate. | أضف نسخة قواعد تبدأ بعد {version} وفي موعد لا يتجاوز {last day}، ثم أعد الحساب. |
| Same day | The version starts on {version}, the last working day itself. Correct that version for the same day, then recalculate. Do not change the last working day for this. | تبدأ النسخة في {version}، وهو آخر يوم عمل نفسه. صحّح هذه النسخة لليوم نفسه، ثم أعد الحساب. لا تغيّر آخر يوم عمل لهذا السبب. |
| Version starts after the last day | Add a rules version that starts on or before {last day}, then recalculate. | أضف نسخة قواعد تبدأ في {last day} أو قبله، ثم أعد الحساب. |

## Corrections of a version (migration 0160)
- New warning `RULES_CORRECTED`. A draft: "The rules version used was corrected since. Recalculate to take the correction." /
  «صُحّحت نسخة القواعد المستخدمة بعد الحساب. أعد الحساب لتؤخذ النسخة المصححة.» One already sent: "The rules version used was
  corrected after this settlement was sent. Its amounts did not change. To take the correction, reject it: it becomes a draft and
  can be calculated again." / «صُحّحت نسخة القواعد المستخدمة بعد إرسال هذه التسوية. لم تتغير مبالغها. لتطبيق النسخة المصححة ارفضها:
  تصبح مسودة ويمكن إعادة حسابها.» A request that is only returned keeps the settlement sent.
- Before a correction is saved, say from `used_by` of the version how many settlements were calculated with it, and that the
  ones sent, confirmed and paid keep their amounts.
- `above_law` of a version names the values that give more than the law. When the correction lowers one of them (for the
  resignation parts and the awards: changes it), say so beside those numbers: "This value gives more than the Labour Law asks for.
  The correction lowers it." / «هذه القيمة أعلى من الحد الأدنى في نظام العمل، والتصحيح يخفضها.»
- The liability report has `rules_version_id` and `rules_corrected`; its file names the articles of `below_law`.
