//! The pure rules (card T-0124): a penalty step and its validation, the repeat count → occurrence,
//! the money a penalty takes, and the default violation table seeded on first use.
//!
//! The defaults follow the published model work regulation (اللائحة النموذجية لتنظيم العمل) as far as
//! this card could reproduce it; every seeded type carries `needs_verification` until a person saves
//! it — verify with counsel before production use (hardening backlog).

use serde::{Deserialize, Serialize};

/// A repeat counts when the earlier violation of the same type occurred at most this many days
/// before (the regulation's 180-day rule).
pub const LOOKBACK_DAYS: i64 = 180;
/// The 4th penalty applies to the 4th and every later occurrence.
pub const STEPS: usize = 4;
/// One violation may cost at most 5 days' wage (Labour Law Art. 66).
pub const MAX_DEDUCTION_BP: i32 = 50_000;
/// Suspension without pay: at most 5 days (Labour Law Art. 66).
pub const MAX_SUSPENSION_DAYS: i32 = 5;
/// The daily wage is the monthly basic salary / 30.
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
}

impl PenaltyKind {
    pub const fn db_value(self) -> &'static str {
        match self {
            PenaltyKind::WrittenWarning => "WRITTEN_WARNING",
            PenaltyKind::Deduction => "DEDUCTION",
            PenaltyKind::Suspension => "SUSPENSION",
            PenaltyKind::DismissalWithAward => "DISMISSAL_WITH_AWARD",
            PenaltyKind::DismissalWithoutAward => "DISMISSAL_WITHOUT_AWARD",
        }
    }

    pub fn from_db(value: &str) -> Option<Self> {
        Some(match value {
            "WRITTEN_WARNING" => PenaltyKind::WrittenWarning,
            "DEDUCTION" => PenaltyKind::Deduction,
            "SUSPENSION" => PenaltyKind::Suspension,
            "DISMISSAL_WITH_AWARD" => PenaltyKind::DismissalWithAward,
            "DISMISSAL_WITHOUT_AWARD" => PenaltyKind::DismissalWithoutAward,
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

    /// The money this penalty takes, in halalas, from the monthly basic salary: basic / 30 × the
    /// share (DEDUCTION) or × the days (SUSPENSION), rounded half up once. 0 for every other kind.
    pub fn amount(&self, monthly_basic: i64) -> i64 {
        let numerator: i128 = match self.kind {
            PenaltyKind::Deduction => {
                i128::from(monthly_basic) * i128::from(self.deduction_bp.unwrap_or(0))
            }
            PenaltyKind::Suspension => {
                i128::from(monthly_basic) * i128::from(self.suspension_days.unwrap_or(0)) * 10_000
            }
            _ => return 0,
        };
        let denominator = i128::from(DAYS_PER_MONTH) * 10_000;
        i64::try_from((numerator * 2 + denominator) / (denominator * 2)).unwrap_or(i64::MAX)
    }
}

/// The daily wage (basic / 30, rounded half up), shown on the violation.
pub fn daily_wage(monthly_basic: i64) -> i64 {
    (monthly_basic * 2 + DAYS_PER_MONTH) / (DAYS_PER_MONTH * 2)
}

/// The problem codes of a 4-step table, as `penalties[i].<code>`.
pub fn table_problems(penalties: &[Penalty]) -> Vec<(String, &'static str)> {
    if penalties.len() != STEPS {
        return vec![("penalties".to_owned(), "MUST_HAVE_4_STEPS")];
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
/// capped at 4.
pub fn occurrence(prior: i64) -> i32 {
    i32::try_from(prior.clamp(0, 3) + 1).unwrap_or(4)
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
        penalties: [d(500), d(1_000), d(1_500), d(2_000)],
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
    DefaultType {
        code: "late_60",
        category: "WORK_HOURS",
        name_ar: "التأخر عن مواعيد الحضور للعمل أكثر من 30 دقيقة لغاية ساعة دون إذن أو عذر مقبول",
        name_en: "Late arrival of 30 to 60 minutes without permission or acceptable excuse",
        penalties: [d(2_500), d(5_000), d(7_500), d(10_000)],
    },
    DefaultType {
        code: "early_leave_15",
        category: "WORK_HOURS",
        name_ar: "ترك العمل أو الانصراف قبل الميعاد دون إذن أو عذر مقبول بما لا يتجاوز 15 دقيقة",
        name_en: "Leaving work up to 15 minutes early without permission or acceptable excuse",
        penalties: [Penalty::warning(), d(1_000), d(2_500), d(5_000)],
    },
    DefaultType {
        code: "absence_day",
        category: "WORK_HOURS",
        name_ar: "الغياب دون إذن كتابي أو عذر مقبول لمدة يوم (يحسم أجر يوم الغياب أيضاً)",
        name_en: "One day of absence without written permission or acceptable excuse (the day itself is unpaid as well)",
        penalties: [d(20_000), d(30_000), d(40_000), Penalty::dismissal(true)],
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
            table_problems(&[Penalty::warning()]),
            vec![("penalties".to_owned(), "MUST_HAVE_4_STEPS")]
        );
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
    fn occurrences_cap_at_four() {
        assert_eq!(occurrence(0), 1);
        assert_eq!(occurrence(1), 2);
        assert_eq!(occurrence(3), 4);
        assert_eq!(occurrence(9), 4);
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
