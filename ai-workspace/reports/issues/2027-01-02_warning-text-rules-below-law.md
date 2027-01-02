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
| Same day | The version starts on {version}, the last working day itself, so no new version can apply. The settlement stays a draft. Do not change the last working day for this. | تبدأ النسخة في {version}، وهو آخر يوم عمل نفسه، فلا يمكن لنسخة جديدة أن تنطبق عليه. تبقى التسوية مسودة. لا تغيّر آخر يوم عمل لهذا السبب. |
| Version starts after the last day | Add a rules version that starts on or before {last day}, then recalculate. | أضف نسخة قواعد تبدأ في {last day} أو قبله، ثم أعد الحساب. |
