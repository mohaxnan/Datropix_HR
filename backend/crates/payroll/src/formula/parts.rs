//! What a formula is made of: an ordered list of parts, as it is stored and sent.

use serde::{Deserialize, Serialize};

/// What the calculation itself knows about one person: about his month, or, from [`Variable::AwardWage`] on, about the end of his
/// service. Those of the end of service are only for the formulas of a settlement (module `eos`, T-0290); no pay item may use them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema), schema(as = FormulaVariableKey))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Variable {
    /// What a month is divided by: its real days or 30, by the setting of the company.
    DaysInMonth,
    WorkingDays,
    VacationDays,
    /// A text: [`TextValue`].
    DaysType,
    HoursInDay,
    Hours,
    Days,
    /// How many times something happened, once a day at the most: beside a fixed amount each time.
    Occurrences,
    Value,
    Multiplier,
    Rate,
    /// The amount entered for the employee.
    FixedAmount,
    /// The full wage.
    FullPackage,
    BasicSalary,
    /// The monthly wage his end-of-service award is counted on.
    AwardWage,
    /// The monthly wage his unused annual leave is paid at.
    LeaveWage,
    ServiceDays,
    /// The days of his service divided by the days of a service year, as an exact fraction.
    ServiceYears,
    /// The unused days of his annual leave, fractions included.
    LeaveDays,
    /// 0 for a contract without an end.
    RemainingContractDays,
    /// A condition: true or false.
    FixedTermContract,
}

impl Variable {
    pub const ALL: [Variable; 21] = [
        Variable::DaysInMonth,
        Variable::WorkingDays,
        Variable::VacationDays,
        Variable::DaysType,
        Variable::HoursInDay,
        Variable::Hours,
        Variable::Days,
        Variable::Occurrences,
        Variable::Value,
        Variable::Multiplier,
        Variable::Rate,
        Variable::FixedAmount,
        Variable::FullPackage,
        Variable::BasicSalary,
        Variable::AwardWage,
        Variable::LeaveWage,
        Variable::ServiceDays,
        Variable::ServiceYears,
        Variable::LeaveDays,
        Variable::RemainingContractDays,
        Variable::FixedTermContract,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Variable::DaysInMonth => "DAYS_IN_MONTH",
            Variable::WorkingDays => "WORKING_DAYS",
            Variable::VacationDays => "VACATION_DAYS",
            Variable::DaysType => "DAYS_TYPE",
            Variable::HoursInDay => "HOURS_IN_DAY",
            Variable::Hours => "HOURS",
            Variable::Days => "DAYS",
            Variable::Occurrences => "OCCURRENCES",
            Variable::Value => "VALUE",
            Variable::Multiplier => "MULTIPLIER",
            Variable::Rate => "RATE",
            Variable::FixedAmount => "FIXED_AMOUNT",
            Variable::FullPackage => "FULL_PACKAGE",
            Variable::BasicSalary => "BASIC_SALARY",
            Variable::AwardWage => "AWARD_WAGE",
            Variable::LeaveWage => "LEAVE_WAGE",
            Variable::ServiceDays => "SERVICE_DAYS",
            Variable::ServiceYears => "SERVICE_YEARS",
            Variable::LeaveDays => "LEAVE_DAYS",
            Variable::RemainingContractDays => "REMAINING_CONTRACT_DAYS",
            Variable::FixedTermContract => "FIXED_TERM_CONTRACT",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Variable::ALL
            .into_iter()
            .find(|variable| variable.key() == key)
    }

    /// (Arabic, English).
    pub const fn names(self) -> (&'static str, &'static str) {
        match self {
            Variable::DaysInMonth => ("أيام الشهر", "Days of the month"),
            Variable::WorkingDays => ("أيام الخدمة في الشهر", "Days in service this month"),
            Variable::VacationDays => ("أيام إجازة صُرف راتبها مقدمًا", "Leave days paid ahead"),
            Variable::DaysType => ("نوع الأيام", "Kind of days"),
            Variable::HoursInDay => ("ساعات اليوم", "Hours of a day"),
            Variable::Hours => ("عدد الساعات", "Number of hours"),
            Variable::Days => ("عدد الأيام", "Number of days"),
            Variable::Occurrences => ("عدد المرات", "Number of times"),
            Variable::Value => ("القيمة", "Value"),
            Variable::Multiplier => ("المضاعف", "Multiplier"),
            Variable::Rate => ("معدل الساعة", "Rate of the hour"),
            Variable::FixedAmount => ("المبلغ المحدد للموظف", "Amount entered for the employee"),
            Variable::FullPackage => ("كامل الراتب", "Full wage"),
            Variable::BasicSalary => ("الراتب الأساسي", "Basic salary"),
            Variable::AwardWage => ("الأجر الشهري للمكافأة", "Monthly wage of the award"),
            Variable::LeaveWage => (
                "الأجر الشهري لرصيد الإجازات",
                "Monthly wage of the leave balance",
            ),
            Variable::ServiceDays => ("أيام الخدمة", "Days of service"),
            Variable::ServiceYears => ("سنوات الخدمة", "Years of service"),
            Variable::LeaveDays => ("أيام الإجازة المتبقية", "Unused leave days"),
            Variable::RemainingContractDays => {
                ("الأيام الباقية من العقد", "Days left of the contract")
            }
            Variable::FixedTermContract => ("عقد محدد المدة", "Fixed-term contract"),
        }
    }

    /// (Arabic, English): what its name alone could mislead about.
    pub const fn description(self) -> Option<(&'static str, &'static str)> {
        match self {
            Variable::VacationDays => Some((
                "أيام الإجازة التي يُصرف راتبها مقدمًا. قيمتها 0 في المسير العادي: أيام الإجازة السنوية المأخوذة هذا الشهر محسوبة ضمن أيام الخدمة في الشهر.",
                "Days of leave whose salary is paid ahead. 0 in an ordinary run: the days of annual leave taken this month are in the days in service.",
            )),
            Variable::DaysType => Some((
                "يحدد هل الراتب لأيام شهر عادي أم لأيام إجازة يُصرف راتبها مقدمًا. في المسير العادي هو دائمًا «أيام عمل»، حتى لمن أخذ إجازة سنوية هذا الشهر.",
                "Whether the salary is for the days of an ordinary month or for a leave that is paid ahead. Always \"Working days\" in an ordinary run, also for somebody on annual leave this month.",
            )),
            Variable::AwardWage => Some((
                "أجره الشهري في آخر يوم عمل كما تحدده قواعد نهاية الخدمة للمكافأة، ومعه كل بدلاته الثابتة. تحسب عليه المكافأة وحدها.",
                "His monthly wage on the last working day, as the end-of-service rules set it for the award, with all his recurring allowances. Only the award is counted on it.",
            )),
            Variable::LeaveWage => Some((
                "أجره الشهري في آخر يوم عمل كما تحدده قواعد نهاية الخدمة لرصيد الإجازات، ومعه كل بدلاته الثابتة. يُصرف به رصيد الإجازات وحده.",
                "His monthly wage on the last working day, as the end-of-service rules set it for the leave balance, with all his recurring allowances. Only the leave balance is paid at it.",
            )),
            Variable::ServiceDays => Some((
                "من تاريخ التعيين إلى آخر يوم عمل، واليومان محسوبان.",
                "From the hire date to the last working day, both counted.",
            )),
            Variable::ServiceYears => Some((
                "أيام الخدمة مقسومة على أيام سنة الخدمة في القواعد، بكسورها: 3.5 تعني ثلاث سنوات ونصف.",
                "The days of service divided by the days of a service year in the rules, fractions included: 3.5 is three years and a half.",
            )),
            Variable::LeaveDays => Some((
                "ما بقي من رصيد إجازته السنوية في آخر يوم عمل، بكسوره.",
                "What is left of his annual leave on the last working day, fractions included.",
            )),
            Variable::RemainingContractDays => Some((
                "من بعد آخر يوم عمل إلى نهاية العقد، والشهر الكامل 30 يومًا. قيمتها 0 إذا كان العقد غير محدد المدة.",
                "From after the last working day to the end of the contract, a whole month as 30 days. 0 for a contract without an end.",
            )),
            Variable::FixedTermContract => Some((
                "شرط: صحيح إذا كان للعقد مدة محددة، وخطأ إذا كان غير محدد المدة. يُستخدم داخل «إذا».",
                "A condition: TRUE when the contract has an end, FALSE when it has none. Used inside IF.",
            )),
            _ => None,
        }
    }

    pub(super) const fn is_text(self) -> bool {
        matches!(self, Variable::DaysType)
    }

    pub(super) const fn is_condition(self) -> bool {
        matches!(self, Variable::FixedTermContract)
    }
}

/// The values of [`Variable::DaysType`]: which days a salary is worked out for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema), schema(as = FormulaTextValue))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TextValue {
    /// The days of an ordinary month.
    Working,
    /// The days of a leave that is paid ahead.
    Vacation,
}

impl TextValue {
    pub const ALL: [TextValue; 2] = [TextValue::Working, TextValue::Vacation];

    pub const fn key(self) -> &'static str {
        match self {
            TextValue::Working => "WORKING",
            TextValue::Vacation => "VACATION",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        TextValue::ALL.into_iter().find(|text| text.key() == key)
    }

    pub const fn names(self) -> (&'static str, &'static str) {
        match self {
            TextValue::Working => ("أيام عمل", "Working days"),
            TextValue::Vacation => ("إجازة صُرف راتبها مقدمًا", "Leave paid ahead"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema), schema(as = FormulaOperator))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Operator {
    Plus,
    Minus,
    Times,
    DividedBy,
    Equal,
    Less,
    LessOrEqual,
    More,
    MoreOrEqual,
}

impl Operator {
    /// As people write it.
    pub const fn sign(self) -> &'static str {
        match self {
            Operator::Plus => "+",
            Operator::Minus => "−",
            Operator::Times => "×",
            Operator::DividedBy => "÷",
            Operator::Equal => "=",
            Operator::Less => "<",
            Operator::LessOrEqual => "≤",
            Operator::More => ">",
            Operator::MoreOrEqual => "≥",
        }
    }

    pub(super) const fn compares(self) -> bool {
        matches!(
            self,
            Operator::Equal
                | Operator::Less
                | Operator::LessOrEqual
                | Operator::More
                | Operator::MoreOrEqual
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema), schema(as = FormulaFunction))]
#[serde(rename_all = "UPPERCASE")]
pub enum Function {
    /// IF(condition, then, otherwise): only the branch it takes is worked out.
    If,
    /// AND and OR are worked out from the left, and no further than the answer is known.
    And,
    Or,
    Not,
    Min,
    Max,
    /// ROUND(number) or ROUND(number, decimals): to the nearest, a half away from zero.
    Round,
    /// As ROUND, toward zero.
    RoundDown,
    /// As ROUND, away from zero.
    RoundUp,
    /// The next lower whole number.
    Floor,
    /// The next higher whole number.
    Ceil,
    Abs,
    /// MOD(number, divisor): the rest of the division, with the sign of the divisor.
    Mod,
    /// To 12 decimals.
    Sqrt,
}

impl Function {
    /// (Arabic, English).
    pub const fn names(self) -> (&'static str, &'static str) {
        match self {
            Function::If => ("إذا", "IF"),
            Function::And => ("كل", "AND"),
            Function::Or => ("أحد", "OR"),
            Function::Not => ("ليس", "NOT"),
            Function::Min => ("الأقل من", "MIN"),
            Function::Max => ("الأعلى من", "MAX"),
            Function::Round => ("تقريب", "ROUND"),
            Function::RoundDown => ("تقريب للأدنى", "ROUNDDOWN"),
            Function::RoundUp => ("تقريب للأعلى", "ROUNDUP"),
            Function::Floor => ("العدد الصحيح الأدنى", "FLOOR"),
            Function::Ceil => ("العدد الصحيح الأعلى", "CEIL"),
            Function::Abs => ("القيمة المطلقة", "ABS"),
            Function::Mod => ("باقي القسمة", "MOD"),
            Function::Sqrt => ("الجذر التربيعي", "SQRT"),
        }
    }

    /// (fewest, most) values between its brackets; None = no upper end but the size of a formula.
    pub(super) const fn takes(self) -> (usize, Option<usize>) {
        match self {
            Function::If => (3, Some(3)),
            Function::And | Function::Or | Function::Min | Function::Max => (1, None),
            Function::Not | Function::Floor | Function::Ceil | Function::Abs | Function::Sqrt => {
                (1, Some(1))
            }
            Function::Round | Function::RoundDown | Function::RoundUp => (1, Some(2)),
            Function::Mod => (2, Some(2)),
        }
    }
}

/// One part of a formula. A variable, a text and a number are sent as texts, so that an unknown one is refused with its
/// place and a named error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema), schema(as = FormulaPart))]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
pub enum Part {
    /// An allowance, by its `code`, which never changes: its amount for a full month, or what its own formula gives; 0 for an
    /// employee who does not have it. In the formula of the item itself: the amount entered for the employee.
    Item {
        code: String,
    },
    /// One of the variables listed for the item.
    Variable {
        key: String,
    },
    /// Digits with at most one point, no sign: up to 12 before the point and 6 after it. Money is in riyals.
    Number {
        value: String,
    },
    /// WORKING or VACATION; only to compare with `DAYS_TYPE`.
    Text {
        value: String,
    },
    Boolean {
        value: bool,
    },
    Operator {
        name: Operator,
    },
    Open,
    Close,
    /// Between the values of a function.
    Comma,
    /// Followed by OPEN.
    Function {
        name: Function,
    },
}
