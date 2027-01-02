//! The pure rules (card T-0124): a penalty step and its validation, the repeat count → occurrence,
//! the money a penalty takes, and the default violation table seeded on first use.
//!
//! The defaults follow the published model work regulation (اللائحة النموذجية لتنظيم العمل), Annex 1
//! of the Implementing Regulation; the WORK_HOURS rows were compared with its part 1 schedule by
//! T-0127 and corrected by T-0128. Every seeded type still carries `needs_verification` until a
//! person saves it — counsel signs off before production use (T-0003); the WORK_ORGANISATION and
//! BEHAVIOUR rows are not verified at all yet (T-0116 L127-6).

use serde::{Deserialize, Serialize};

/// Labour Law Art. 68: a penalty may be increased for a repeat only while fewer than this many
/// days have passed since the worker was notified of the previous penalty. A company may choose fewer
/// (`discipline.violation_expiry_days`, T-0327), never more: then the earlier violation has expired.
pub const LOOKBACK_DAYS: i64 = tenancy::settings::DISCIPLINE_VIOLATION_EXPIRY_DAYS_RANGE.1;
/// Steps one rule may have (T-0299); the last one applies to every later occurrence.
pub const MAX_STEPS: usize = 10;
/// One violation may cost at most 5 days' wage (Labour Law Art. 70).
pub const MAX_DEDUCTION_BP: i32 = 50_000;
/// Suspension without pay: at most 5 days (Labour Law Art. 70).
pub const MAX_SUSPENSION_DAYS: i32 = 5;
/// The daily wage is the monthly base / 30: the basic salary, unless the company chose another base (T-0280).
pub const DAYS_PER_MONTH: i64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PenaltyKind {
    /// إنذار كتابي.
    WrittenWarning,
    /// حسم نسبة من الأجر اليومي (`deduction_bp`, 10000 = one day).
    Deduction,
    /// إيقاف عن العمل مع الحرمان من الأجر (`suspension_days`).
    Suspension,
    /// فصل من الخدمة مع المكافأة.
    DismissalWithAward,
    /// فصل من الخدمة دون مكافأة (Labour Law Art. 80).
    DismissalWithoutAward,
    /// الحرمان من العلاوة الدورية أو تأجيلها مدة لا تزيد على سنة (Labour Law Art. 66). No money is
    /// deducted: HR applies it to the next raise.
    WithholdRaise,
    /// تأجيل الترقية مدة لا تزيد على سنة (Labour Law Art. 66). No money is deducted.
    DeferPromotion,
}

impl PenaltyKind {
    pub const fn db_value(self) -> &'static str {
        match self {
            PenaltyKind::WrittenWarning => "WRITTEN_WARNING",
            PenaltyKind::Deduction => "DEDUCTION",
            PenaltyKind::Suspension => "SUSPENSION",
            PenaltyKind::DismissalWithAward => "DISMISSAL_WITH_AWARD",
            PenaltyKind::DismissalWithoutAward => "DISMISSAL_WITHOUT_AWARD",
            PenaltyKind::WithholdRaise => "WITHHOLD_RAISE",
            PenaltyKind::DeferPromotion => "DEFER_PROMOTION",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Some(match value {
            "WRITTEN_WARNING" => PenaltyKind::WrittenWarning,
            "DEDUCTION" => PenaltyKind::Deduction,
            "SUSPENSION" => PenaltyKind::Suspension,
            "DISMISSAL_WITH_AWARD" => PenaltyKind::DismissalWithAward,
            "DISMISSAL_WITHOUT_AWARD" => PenaltyKind::DismissalWithoutAward,
            "WITHHOLD_RAISE" => PenaltyKind::WithholdRaise,
            "DEFER_PROMOTION" => PenaltyKind::DeferPromotion,
            _ => return None,
        })
    }

    /// The payslip line code of a money penalty.
    pub const fn line_code(self) -> &'static str {
        match self {
            PenaltyKind::Suspension => "SUSPENSION_UNPAID",
            _ => "DISCIPLINARY_DEDUCTION",
        }
    }

    pub const fn is_dismissal(self) -> bool {
        matches!(
            self,
            PenaltyKind::DismissalWithAward | PenaltyKind::DismissalWithoutAward
        )
    }
}

/// The penalty of one occurrence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(deny_unknown_fields)]
pub struct Penalty {
    pub kind: PenaltyKind,
    /// DEDUCTION only: share of the daily wage in basis points, 1–50000 (10000 = one day).
    #[serde(default)]
    #[cfg_attr(
        feature = "openapi",
        schema(required = true, minimum = 1, maximum = 50000)
    )]
    pub deduction_bp: Option<i32>,
    /// SUSPENSION only: days without pay, 1–5.
    #[serde(default)]
    #[cfg_attr(feature = "openapi", schema(required = true, minimum = 1, maximum = 5))]
    pub suspension_days: Option<i32>,
}

impl Penalty {
    pub const fn warning() -> Self {
        Penalty {
            kind: PenaltyKind::WrittenWarning,
            deduction_bp: None,
            suspension_days: None,
        }
    }

    pub const fn deduction(bp: i32) -> Self {
        Penalty {
            kind: PenaltyKind::Deduction,
            deduction_bp: Some(bp),
            suspension_days: None,
        }
    }

    pub const fn suspension(days: i32) -> Self {
        Penalty {
            kind: PenaltyKind::Suspension,
            deduction_bp: None,
            suspension_days: Some(days),
        }
    }

    pub const fn defer_promotion() -> Self {
        Penalty {
            kind: PenaltyKind::DeferPromotion,
            deduction_bp: None,
            suspension_days: None,
        }
    }

    pub const fn dismissal(with_award: bool) -> Self {
        Penalty {
            kind: if with_award {
                PenaltyKind::DismissalWithAward
            } else {
                PenaltyKind::DismissalWithoutAward
            },
            deduction_bp: None,
            suspension_days: None,
        }
    }

    /// The problem codes of this step (empty = valid).
    pub fn problems(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        match self.kind {
            PenaltyKind::Deduction => {
                if !self
                    .deduction_bp
                    .is_some_and(|bp| (1..=MAX_DEDUCTION_BP).contains(&bp))
                {
                    out.push("DEDUCTION_BP_OUT_OF_RANGE");
                }
                if self.suspension_days.is_some() {
                    out.push("SUSPENSION_DAYS_NOT_ALLOWED");
                }
            }
            PenaltyKind::Suspension => {
                if !self
                    .suspension_days
                    .is_some_and(|d| (1..=MAX_SUSPENSION_DAYS).contains(&d))
                {
                    out.push("SUSPENSION_DAYS_OUT_OF_RANGE");
                }
                if self.deduction_bp.is_some() {
                    out.push("DEDUCTION_BP_NOT_ALLOWED");
                }
            }
            _ => {
                if self.deduction_bp.is_some() {
                    out.push("DEDUCTION_BP_NOT_ALLOWED");
                }
                if self.suspension_days.is_some() {
                    out.push("SUSPENSION_DAYS_NOT_ALLOWED");
                }
            }
        }
        out
    }

    /// The money this penalty takes, in halalas, from the monthly base ([`crate::PenaltyWage`]): base / 30 × the
    /// share (DEDUCTION) or × the days (SUSPENSION), rounded half up once. 0 for every other kind.
    pub fn amount(&self, monthly: i64) -> i64 {
        let numerator: i128 = match self.kind {
            PenaltyKind::Deduction => {
                i128::from(monthly) * i128::from(self.deduction_bp.unwrap_or(0))
            }
            PenaltyKind::Suspension => {
                i128::from(monthly) * i128::from(self.suspension_days.unwrap_or(0)) * 10_000
            }
            _ => return 0,
        };
        let denominator = i128::from(DAYS_PER_MONTH) * 10_000;
        i64::try_from((numerator * 2 + denominator) / (denominator * 2)).unwrap_or(i64::MAX)
    }
}

/// The daily wage (base / 30, rounded half up), shown on the violation.
pub fn daily_wage(monthly: i64) -> i64 {
    (monthly * 2 + DAYS_PER_MONTH) / (DAYS_PER_MONTH * 2)
}

/// The problem codes of the steps of a rule, as `penalties[i].<code>`.
pub fn table_problems(penalties: &[Penalty]) -> Vec<(String, &'static str)> {
    if !(1..=MAX_STEPS).contains(&penalties.len()) {
        return vec![("penalties".to_owned(), "MUST_HAVE_1_TO_10_STEPS")];
    }
    penalties
        .iter()
        .enumerate()
        .flat_map(|(i, p)| {
            p.problems()
                .into_iter()
                .map(move |code| (format!("penalties[{i}]"), code))
        })
        .collect()
}

/// 1-based occurrence of a new violation after `prior` earlier ones in the look-back window,
/// capped at the last of the rule's `steps`.
pub fn occurrence(prior: i64, steps: usize) -> i32 {
    let last = i32::try_from(steps.clamp(1, MAX_STEPS)).unwrap_or(1);
    i32::try_from(prior.max(0)).map_or(last, |prior| prior.saturating_add(1).min(last))
}

/// One row of the default table.
#[derive(Debug, Clone, Copy)]
pub struct DefaultType {
    pub code: &'static str,
    pub category: &'static str,
    pub name_ar: &'static str,
    pub name_en: &'static str,
    pub penalties: [Penalty; 4],
}

const fn d(bp: i32) -> Penalty {
    Penalty::deduction(bp)
}

/// `absence_11_14_days` as it was seeded before 2026-12-16: dismissal one step too early. A company
/// whose row still holds exactly this and was never saved by a person gets the corrected row
/// (`types::seed_defaults`).
pub(crate) const ABSENCE_11_14_OLD: [Penalty; 4] = [
    Penalty::deduction(50_000),
    Penalty::dismissal(false),
    Penalty::dismissal(false),
    Penalty::dismissal(false),
];

/// The default violation table (model work regulation; verify before production use).
pub const DEFAULT_TYPES: &[DefaultType] = &[
    DefaultType {
        code: "late_15_no_impact",
        category: "WORK_HOURS",
        name_ar: "التأخر عن مواعيد الحضور للعمل لغاية 15 دقيقة دون إذن أو عذر مقبول إذا لم يترتب على ذلك تعطيل عمال آخرين",
        name_en: "Late arrival up to 15 minutes without permission or acceptable excuse, no other workers held up",
        penalties: [Penalty::warning(), d(500), d(1_000), d(2_000)],
    },
    DefaultType {
        code: "late_15_impact",
        category: "WORK_HOURS",
        name_ar: "التأخر عن مواعيد الحضور للعمل لغاية 15 دقيقة دون إذن أو عذر مقبول إذا ترتب على ذلك تعطيل عمال آخرين",
        name_en: "Late arrival up to 15 minutes without permission or acceptable excuse, other workers held up",
        // Annex 1 part 1 row 2 (T-0128).
        penalties: [Penalty::warning(), d(1_500), d(2_500), d(5_000)],
    },
    DefaultType {
        code: "late_30_no_impact",
        category: "WORK_HOURS",
        name_ar: "التأخر عن مواعيد الحضور للعمل أكثر من 15 دقيقة لغاية 30 دقيقة دون إذن أو عذر مقبول إذا لم يترتب على ذلك تعطيل عمال آخرين",
        name_en: "Late arrival of 15 to 30 minutes without permission or acceptable excuse, no other workers held up",
        penalties: [d(1_000), d(1_500), d(2_500), d(5_000)],
    },
    DefaultType {
        code: "late_30_impact",
        category: "WORK_HOURS",
        name_ar: "التأخر عن مواعيد الحضور للعمل أكثر من 15 دقيقة لغاية 30 دقيقة دون إذن أو عذر مقبول إذا ترتب على ذلك تعطيل عمال آخرين",
        name_en: "Late arrival of 15 to 30 minutes without permission or acceptable excuse, other workers held up",
        penalties: [d(2_500), d(5_000), d(7_500), d(10_000)],
    },
    // Rows 5 and 6 of Annex 1 part 1 were one row (`late_60`) before T-0128.
    DefaultType {
        code: "late_60_no_impact",
        category: "WORK_HOURS",
        name_ar: "التأخر عن مواعيد الحضور للعمل أكثر من 30 دقيقة لغاية ساعة دون إذن أو عذر مقبول إذا لم يترتب على ذلك تعطيل عمال آخرين",
        name_en: "Late arrival of 30 to 60 minutes without permission or acceptable excuse, no other workers held up",
        penalties: [d(2_500), d(5_000), d(7_500), d(10_000)],
    },
    DefaultType {
        code: "late_60_impact",
        category: "WORK_HOURS",
        name_ar: "التأخر عن مواعيد الحضور للعمل أكثر من 30 دقيقة لغاية ساعة دون إذن أو عذر مقبول إذا ترتب على ذلك تعطيل عمال آخرين (يحسم أجر دقائق التأخير أيضاً)",
        name_en: "Late arrival of 30 to 60 minutes without permission or acceptable excuse, other workers held up (the late minutes are unpaid as well)",
        penalties: [d(3_000), d(5_000), d(10_000), d(20_000)],
    },
    DefaultType {
        code: "late_over_60",
        category: "WORK_HOURS",
        name_ar: "التأخر عن مواعيد الحضور للعمل أكثر من ساعة دون إذن أو عذر مقبول (يحسم أجر ساعات التأخير أيضاً)",
        name_en: "Late arrival of more than an hour without permission or acceptable excuse (the late time is unpaid as well)",
        penalties: [Penalty::warning(), d(10_000), d(20_000), d(30_000)],
    },
    DefaultType {
        code: "early_leave_15",
        category: "WORK_HOURS",
        name_ar: "ترك العمل أو الانصراف قبل الميعاد دون إذن أو عذر مقبول بما لا يتجاوز 15 دقيقة (يحسم أجر مدة ترك العمل أيضاً)",
        name_en: "Leaving work up to 15 minutes early without permission or acceptable excuse (the time left is unpaid as well)",
        // Annex 1 part 1 row 8: the 4th step is one day (T-0128).
        penalties: [Penalty::warning(), d(1_000), d(2_500), d(10_000)],
    },
    DefaultType {
        code: "early_leave_over_15",
        category: "WORK_HOURS",
        name_ar: "ترك العمل أو الانصراف قبل الميعاد دون إذن أو عذر مقبول بما يتجاوز 15 دقيقة (يحسم أجر مدة ترك العمل أيضاً)",
        name_en: "Leaving work more than 15 minutes early without permission or acceptable excuse (the time left is unpaid as well)",
        penalties: [d(1_000), d(2_500), d(5_000), d(10_000)],
    },
    DefaultType {
        code: "stay_after_hours",
        category: "WORK_HOURS",
        name_ar: "البقاء في أماكن العمل أو العودة إليها بعد انتهاء مواعيد العمل دون إذن مسبق",
        name_en: "Staying at or returning to the workplace after working hours without prior permission",
        penalties: [Penalty::warning(), d(1_000), d(2_500), d(10_000)],
    },
    DefaultType {
        code: "absence_day",
        category: "WORK_HOURS",
        name_ar: "الغياب دون إذن كتابي أو عذر مقبول لمدة يوم",
        name_en: "One day of absence without written permission or acceptable excuse",
        // Annex 1 part 1 row 11 (T-0128): no dismissal step.
        penalties: [d(5_000), d(10_000), d(20_000), d(30_000)],
    },
    DefaultType {
        code: "absence_2_6_days",
        category: "WORK_HOURS",
        name_ar: "الغياب المتصل دون إذن كتابي أو عذر مقبول من يومين إلى ستة أيام (يحسم أجر مدة الغياب أيضاً)",
        name_en: "Continuous absence of 2 to 6 days without written permission or acceptable excuse (the days are unpaid as well)",
        // 4th: defer promotion or withhold the raise once; HR may switch the step to WITHHOLD_RAISE.
        penalties: [d(20_000), d(30_000), d(40_000), Penalty::defer_promotion()],
    },
    DefaultType {
        code: "absence_7_10_days",
        category: "WORK_HOURS",
        name_ar: "الغياب المتصل دون إذن كتابي أو عذر مقبول من سبعة أيام إلى عشرة أيام (يحسم أجر مدة الغياب أيضاً)",
        name_en: "Continuous absence of 7 to 10 days without written permission or acceptable excuse (the days are unpaid as well)",
        // 4th: dismissal with award when the total absence is at most 30 days.
        penalties: [
            d(40_000),
            d(50_000),
            Penalty::defer_promotion(),
            Penalty::dismissal(true),
        ],
    },
    DefaultType {
        code: "absence_11_14_days",
        category: "WORK_HOURS",
        name_ar: "الغياب المتصل دون إذن كتابي أو عذر مقبول من أحد عشر يوماً إلى أربعة عشر يوماً (يحسم أجر مدة الغياب أيضاً)",
        name_en: "Continuous absence of 11 to 14 days without written permission or acceptable excuse (the days are unpaid as well)",
        // Annex 1 part 1 row 14. 2nd: defer promotion or withhold the raise once, together with a
        // written dismissal warning under Labour Law Art. 80 (HR writes it; the step cannot hold it).
        // 3rd: dismissal. The schedule leaves the 4th empty; the defaults have 4 steps, so the 4th
        // repeats the 3rd.
        penalties: [
            d(50_000),
            Penalty::defer_promotion(),
            Penalty::dismissal(false),
            Penalty::dismissal(false),
        ],
    },
    DefaultType {
        code: "absence_over_15_days",
        category: "WORK_HOURS",
        name_ar: "الانقطاع عن العمل دون سبب مشروع مدة تزيد على خمسة عشر يوماً متصلة (بعد إنذار كتابي عند الغياب عشرة أيام)",
        name_en: "Absence without a lawful reason for more than 15 consecutive days (after a written warning at 10 days)",
        // Labour Law Art. 80: dismissal without award.
        penalties: [
            Penalty::dismissal(false),
            Penalty::dismissal(false),
            Penalty::dismissal(false),
            Penalty::dismissal(false),
        ],
    },
    DefaultType {
        code: "absence_intermittent_over_30_days",
        category: "WORK_HOURS",
        name_ar: "الانقطاع عن العمل دون سبب مشروع أكثر من ثلاثين يوماً متقطعة خلال السنة العقدية (بعد إنذار كتابي عند الغياب عشرين يوماً)",
        name_en: "Absence without a lawful reason for more than 30 intermittent days in a contract year (after a written warning at 20 days)",
        // Labour Law Art. 80: dismissal without award.
        penalties: [
            Penalty::dismissal(false),
            Penalty::dismissal(false),
            Penalty::dismissal(false),
            Penalty::dismissal(false),
        ],
    },
    DefaultType {
        code: "smoking_prohibited_area",
        category: "WORK_ORGANISATION",
        name_ar: "التدخين في الأماكن المحظورة والمعلن عنها حفاظاً على سلامة العمال والمنشأة",
        name_en: "Smoking in announced no-smoking areas",
        penalties: [
            d(5_000),
            d(10_000),
            Penalty::suspension(2),
            Penalty::suspension(5),
        ],
    },
    DefaultType {
        code: "misuse_company_equipment",
        category: "WORK_ORGANISATION",
        name_ar: "استعمال آلات ومعدات وأدوات المنشأة لأغراض خاصة دون إذن",
        name_en: "Using company machines, equipment or tools for private purposes without permission",
        penalties: [
            Penalty::warning(),
            d(5_000),
            d(10_000),
            Penalty::suspension(2),
        ],
    },
    DefaultType {
        code: "assault_colleague",
        category: "BEHAVIOUR",
        name_ar: "الاعتداء بالإيذاء جسدياً على زملاء العمل أو الرؤساء أثناء العمل أو بسببه",
        name_en: "Physical assault on colleagues or superiors at work or because of work",
        penalties: [
            Penalty::dismissal(false),
            Penalty::dismissal(false),
            Penalty::dismissal(false),
            Penalty::dismissal(false),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_table_is_valid() {
        let mut codes = std::collections::HashSet::new();
        for row in DEFAULT_TYPES {
            assert!(codes.insert(row.code), "duplicate {}", row.code);
            assert!(table_problems(&row.penalties).is_empty(), "{}", row.code);
            assert!(row.code.len() <= 60 && row.category.len() <= 40);
            assert!(row.name_ar.chars().count() <= 300 && row.name_en.chars().count() <= 300);
        }
    }

    fn row(code: &str) -> [Penalty; 4] {
        DEFAULT_TYPES
            .iter()
            .find(|r| r.code == code)
            .unwrap_or_else(|| panic!("missing {code}"))
            .penalties
    }

    #[test]
    fn the_work_hours_rows_follow_annex_1_part_1() {
        // T-0127 / T-0128: the 4 corrected rows.
        assert_eq!(
            row("late_15_impact"),
            [Penalty::warning(), d(1_500), d(2_500), d(5_000)]
        );
        assert_eq!(
            row("late_60_impact"),
            [d(3_000), d(5_000), d(10_000), d(20_000)]
        );
        assert_eq!(
            row("early_leave_15"),
            [Penalty::warning(), d(1_000), d(2_500), d(10_000)]
        );
        assert_eq!(
            row("absence_day"),
            [d(5_000), d(10_000), d(20_000), d(30_000)]
        );
        // Continuous absence, rows 12 to 14: no dismissal earlier than the schedule has it.
        let (defer, fired) = (Penalty::defer_promotion(), Penalty::dismissal(false));
        assert_eq!(
            row("absence_2_6_days"),
            [d(20_000), d(30_000), d(40_000), defer]
        );
        assert_eq!(
            row("absence_7_10_days"),
            [d(40_000), d(50_000), defer, Penalty::dismissal(true)]
        );
        assert_eq!(row("absence_11_14_days"), [d(50_000), defer, fired, fired]);
        // The rows that were missing (official rows 6, 7, 9, 10, 12–16).
        for code in [
            "late_60_impact",
            "late_over_60",
            "early_leave_over_15",
            "stay_after_hours",
            "absence_2_6_days",
            "absence_7_10_days",
            "absence_11_14_days",
            "absence_over_15_days",
            "absence_intermittent_over_30_days",
        ] {
            assert_eq!(
                DEFAULT_TYPES
                    .iter()
                    .find(|r| r.code == code)
                    .map(|r| r.category),
                Some("WORK_HOURS"),
                "{code}"
            );
        }
        assert!(DEFAULT_TYPES.iter().all(|r| r.code != "late_60"));
        assert_eq!(row("absence_2_6_days")[3].kind, PenaltyKind::DeferPromotion);
        assert_eq!(
            row("absence_over_15_days")[0].kind,
            PenaltyKind::DismissalWithoutAward
        );
        // The 3 rows of parts 2–3 stay (unverified, T-0116 L127-6).
        for code in [
            "smoking_prohibited_area",
            "misuse_company_equipment",
            "assault_colleague",
        ] {
            row(code);
        }
        // 16 rows of part 1 + the 3 unverified rows.
        assert_eq!(DEFAULT_TYPES.len(), 19);
    }

    #[test]
    fn raise_and_promotion_penalties_take_no_money() {
        let raise = Penalty {
            kind: PenaltyKind::WithholdRaise,
            deduction_bp: None,
            suspension_days: None,
        };
        assert!(raise.problems().is_empty());
        assert!(Penalty::defer_promotion().problems().is_empty());
        assert_eq!(raise.amount(500_000), 0);
        assert_eq!(Penalty::defer_promotion().amount(500_000), 0);
        assert!(!PenaltyKind::DeferPromotion.is_dismissal());
        for kind in [PenaltyKind::WithholdRaise, PenaltyKind::DeferPromotion] {
            assert_eq!(PenaltyKind::from_db(kind.db_value()), Some(kind));
        }
    }

    #[test]
    fn steps_are_validated() {
        assert!(Penalty::warning().problems().is_empty());
        assert_eq!(
            Penalty::deduction(0).problems(),
            vec!["DEDUCTION_BP_OUT_OF_RANGE"]
        );
        assert_eq!(
            Penalty::deduction(50_001).problems(),
            vec!["DEDUCTION_BP_OUT_OF_RANGE"]
        );
        assert!(Penalty::deduction(50_000).problems().is_empty());
        assert_eq!(
            Penalty::suspension(6).problems(),
            vec!["SUSPENSION_DAYS_OUT_OF_RANGE"]
        );
        let mixed = Penalty {
            kind: PenaltyKind::WrittenWarning,
            deduction_bp: Some(100),
            suspension_days: Some(1),
        };
        assert_eq!(
            mixed.problems(),
            vec!["DEDUCTION_BP_NOT_ALLOWED", "SUSPENSION_DAYS_NOT_ALLOWED"]
        );
        assert_eq!(
            table_problems(&[]),
            vec![("penalties".to_owned(), "MUST_HAVE_1_TO_10_STEPS")]
        );
        assert_eq!(table_problems(&[Penalty::warning(); 11]).len(), 1);
        assert!(table_problems(&[Penalty::warning()]).is_empty());
        assert!(table_problems(&[Penalty::warning(); 10]).is_empty());
        let table = [
            Penalty::warning(),
            Penalty::deduction(0),
            Penalty::warning(),
            Penalty::warning(),
        ];
        assert_eq!(
            table_problems(&table),
            vec![("penalties[1]".to_owned(), "DEDUCTION_BP_OUT_OF_RANGE")]
        );
    }

    #[test]
    fn amounts_round_once() {
        // Basic 5 000 SAR = 500 000 halalas → 16 666.67 a day.
        assert_eq!(daily_wage(500_000), 16_667);
        // 5 % of a day: 833.33 → 833.
        assert_eq!(Penalty::deduction(500).amount(500_000), 833);
        // 2 days: 33 333.33 → 33 333 (not 2 × the rounded daily wage).
        assert_eq!(Penalty::deduction(20_000).amount(500_000), 33_333);
        assert_eq!(Penalty::suspension(3).amount(500_000), 50_000);
        // Half a halala rounds up.
        assert_eq!(Penalty::deduction(10_000).amount(15), 1);
        assert_eq!(Penalty::warning().amount(500_000), 0);
        assert_eq!(Penalty::dismissal(true).amount(500_000), 0);
        assert_eq!(Penalty::deduction(500).amount(0), 0);
    }

    #[test]
    fn occurrences_cap_at_the_last_step() {
        assert_eq!(occurrence(0, 4), 1);
        assert_eq!(occurrence(1, 4), 2);
        assert_eq!(occurrence(3, 4), 4);
        assert_eq!(occurrence(9, 4), 4);
        assert_eq!(occurrence(0, 1), 1);
        assert_eq!(occurrence(5, 1), 1);
        assert_eq!(occurrence(5, 6), 6);
        assert_eq!(occurrence(i64::MAX, 10), 10);
    }

    #[test]
    fn json_round_trip() {
        let step = Penalty::deduction(500);
        let value = serde_json::to_value(step).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"kind": "DEDUCTION", "deduction_bp": 500, "suspension_days": null})
        );
        assert_eq!(serde_json::from_value::<Penalty>(value).unwrap(), step);
        let short: Penalty =
            serde_json::from_value(serde_json::json!({"kind": "WRITTEN_WARNING"})).unwrap();
        assert_eq!(short, Penalty::warning());
        assert!(serde_json::from_value::<Penalty>(serde_json::json!({"kind": "X"})).is_err());
        assert_eq!(PenaltyKind::Suspension.line_code(), "SUSPENSION_UNPAID");
        assert_eq!(PenaltyKind::Deduction.line_code(), "DISCIPLINARY_DEDUCTION");
    }
}
