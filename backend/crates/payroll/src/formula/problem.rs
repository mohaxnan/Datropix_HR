//! Why a formula is refused, and why the line of one person is stopped. Every code is stable and has a text in both
//! languages.

use serde::{Deserialize, Serialize};

/// Why a formula cannot be saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema), schema(as = FormulaProblemCode))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProblemCode {
    /// No part at all.
    Empty,
    TooManyParts,
    TooDeep,
    /// Only a minus or an open bracket may start a formula.
    StartsWithOperator,
    EndsWithOperator,
    OperatorsTogether,
    /// Only a minus may follow an open bracket.
    OperatorAfterOpen,
    OperatorBeforeClose,
    /// An operator or nothing stands beside a comma where a value is needed.
    ValueMissing,
    EmptyBrackets,
    OperatorMissingBeforeOpen,
    OperatorMissingAfterClose,
    OperatorMissingBetweenNumbers,
    OperatorMissingBetweenValues,
    CloseWithoutOpen,
    OpenWithoutClose,
    /// A division by a number that is always zero.
    DivisionByZero,
    InvalidNumber,
    UnknownVariable,
    /// The variable exists, but not for this item.
    VariableNotAllowed,
    UnknownItem,
    /// The item is switched off.
    ItemOff,
    UnknownText,
    CommaOutsideFunction,
    FunctionWithoutBrackets,
    WrongNumberOfValues,
    NumberExpected,
    ConditionExpected,
    /// A text is only compared with `=`, and only with another text.
    TextOnlyEquals,
    /// The two branches of an IF are not of one kind.
    BranchesDiffer,
    /// The decimals of a rounding are a whole number from 0 to 12, written as a number.
    InvalidDecimals,
    ResultNotNumber,
    /// The formulas use each other in a circle.
    Circle,
}

impl ProblemCode {
    pub const ALL: [ProblemCode; 33] = [
        ProblemCode::Empty,
        ProblemCode::TooManyParts,
        ProblemCode::TooDeep,
        ProblemCode::StartsWithOperator,
        ProblemCode::EndsWithOperator,
        ProblemCode::OperatorsTogether,
        ProblemCode::OperatorAfterOpen,
        ProblemCode::OperatorBeforeClose,
        ProblemCode::ValueMissing,
        ProblemCode::EmptyBrackets,
        ProblemCode::OperatorMissingBeforeOpen,
        ProblemCode::OperatorMissingAfterClose,
        ProblemCode::OperatorMissingBetweenNumbers,
        ProblemCode::OperatorMissingBetweenValues,
        ProblemCode::CloseWithoutOpen,
        ProblemCode::OpenWithoutClose,
        ProblemCode::DivisionByZero,
        ProblemCode::InvalidNumber,
        ProblemCode::UnknownVariable,
        ProblemCode::VariableNotAllowed,
        ProblemCode::UnknownItem,
        ProblemCode::ItemOff,
        ProblemCode::UnknownText,
        ProblemCode::CommaOutsideFunction,
        ProblemCode::FunctionWithoutBrackets,
        ProblemCode::WrongNumberOfValues,
        ProblemCode::NumberExpected,
        ProblemCode::ConditionExpected,
        ProblemCode::TextOnlyEquals,
        ProblemCode::BranchesDiffer,
        ProblemCode::InvalidDecimals,
        ProblemCode::ResultNotNumber,
        ProblemCode::Circle,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            ProblemCode::Empty => "EMPTY",
            ProblemCode::TooManyParts => "TOO_MANY_PARTS",
            ProblemCode::TooDeep => "TOO_DEEP",
            ProblemCode::StartsWithOperator => "STARTS_WITH_OPERATOR",
            ProblemCode::EndsWithOperator => "ENDS_WITH_OPERATOR",
            ProblemCode::OperatorsTogether => "OPERATORS_TOGETHER",
            ProblemCode::OperatorAfterOpen => "OPERATOR_AFTER_OPEN",
            ProblemCode::OperatorBeforeClose => "OPERATOR_BEFORE_CLOSE",
            ProblemCode::ValueMissing => "VALUE_MISSING",
            ProblemCode::EmptyBrackets => "EMPTY_BRACKETS",
            ProblemCode::OperatorMissingBeforeOpen => "OPERATOR_MISSING_BEFORE_OPEN",
            ProblemCode::OperatorMissingAfterClose => "OPERATOR_MISSING_AFTER_CLOSE",
            ProblemCode::OperatorMissingBetweenNumbers => "OPERATOR_MISSING_BETWEEN_NUMBERS",
            ProblemCode::OperatorMissingBetweenValues => "OPERATOR_MISSING_BETWEEN_VALUES",
            ProblemCode::CloseWithoutOpen => "CLOSE_WITHOUT_OPEN",
            ProblemCode::OpenWithoutClose => "OPEN_WITHOUT_CLOSE",
            ProblemCode::DivisionByZero => "DIVISION_BY_ZERO",
            ProblemCode::InvalidNumber => "INVALID_NUMBER",
            ProblemCode::UnknownVariable => "UNKNOWN_VARIABLE",
            ProblemCode::VariableNotAllowed => "VARIABLE_NOT_ALLOWED",
            ProblemCode::UnknownItem => "UNKNOWN_ITEM",
            ProblemCode::ItemOff => "ITEM_OFF",
            ProblemCode::UnknownText => "UNKNOWN_TEXT",
            ProblemCode::CommaOutsideFunction => "COMMA_OUTSIDE_FUNCTION",
            ProblemCode::FunctionWithoutBrackets => "FUNCTION_WITHOUT_BRACKETS",
            ProblemCode::WrongNumberOfValues => "WRONG_NUMBER_OF_VALUES",
            ProblemCode::NumberExpected => "NUMBER_EXPECTED",
            ProblemCode::ConditionExpected => "CONDITION_EXPECTED",
            ProblemCode::TextOnlyEquals => "TEXT_ONLY_EQUALS",
            ProblemCode::BranchesDiffer => "BRANCHES_DIFFER",
            ProblemCode::InvalidDecimals => "INVALID_DECIMALS",
            ProblemCode::ResultNotNumber => "RESULT_NOT_NUMBER",
            ProblemCode::Circle => "CIRCLE",
        }
    }

    /// (Arabic, English).
    pub const fn texts(self) -> (&'static str, &'static str) {
        match self {
            ProblemCode::Empty => ("المعادلة فارغة.", "The formula is empty."),
            ProblemCode::TooManyParts => (
                "المعادلة أطول من الحد المسموح.",
                "The formula has more parts than allowed.",
            ),
            ProblemCode::TooDeep => (
                "الأقواس المتداخلة أكثر من الحد المسموح.",
                "Brackets stand inside each other deeper than allowed.",
            ),
            ProblemCode::StartsWithOperator => (
                "تبدأ المعادلة بقيمة أو بعلامة ناقص أو بقوس مفتوح.",
                "A formula starts with a value, a minus or an open bracket.",
            ),
            ProblemCode::EndsWithOperator => (
                "لا تنتهي المعادلة بعملية حسابية. أضف القيمة بعدها.",
                "A formula does not end with an operator. Add the value after it.",
            ),
            ProblemCode::OperatorsTogether => (
                "عمليتان متتاليتان بلا قيمة بينهما.",
                "Two operators stand together without a value between them.",
            ),
            ProblemCode::OperatorAfterOpen => (
                "بعد القوس المفتوح تأتي قيمة أو علامة ناقص.",
                "A value or a minus follows an open bracket.",
            ),
            ProblemCode::OperatorBeforeClose => (
                "القيمة ناقصة قبل القوس المغلق.",
                "A value is missing before the closing bracket.",
            ),
            ProblemCode::ValueMissing => (
                "القيمة ناقصة بجانب الفاصلة.",
                "A value is missing beside the comma.",
            ),
            ProblemCode::EmptyBrackets => (
                "القوسان فارغان. أضف قيمة بينهما أو احذفهما.",
                "The brackets are empty. Put a value between them or delete them.",
            ),
            ProblemCode::OperatorMissingBeforeOpen => (
                "تنقص عملية حسابية قبل القوس المفتوح.",
                "An operator is missing before the open bracket.",
            ),
            ProblemCode::OperatorMissingAfterClose => (
                "تنقص عملية حسابية بعد القوس المغلق.",
                "An operator is missing after the closing bracket.",
            ),
            ProblemCode::OperatorMissingBetweenNumbers => (
                "تنقص عملية حسابية بين الرقمين.",
                "An operator is missing between the two numbers.",
            ),
            ProblemCode::OperatorMissingBetweenValues => (
                "تنقص عملية حسابية بين القيمتين.",
                "An operator is missing between the two values.",
            ),
            ProblemCode::CloseWithoutOpen => (
                "قوس مغلق ليس له قوس مفتوح.",
                "A closing bracket has no open bracket.",
            ),
            ProblemCode::OpenWithoutClose => {
                ("قوس مفتوح لم يُغلق.", "An open bracket was not closed.")
            }
            ProblemCode::DivisionByZero => (
                "القسمة على صفر غير ممكنة.",
                "A division by zero is not possible.",
            ),
            ProblemCode::InvalidNumber => (
                "الرقم غير صحيح: حتى 12 خانة قبل الفاصلة العشرية و6 بعدها.",
                "The number is not valid: up to 12 digits before the point and 6 after it.",
            ),
            ProblemCode::UnknownVariable => {
                ("هذا المتغير غير موجود.", "There is no such variable.")
            }
            ProblemCode::VariableNotAllowed => (
                "هذا المتغير غير متاح لهذا البند.",
                "This variable is not available for this item.",
            ),
            ProblemCode::UnknownItem => ("هذا البند غير موجود.", "There is no such pay item."),
            ProblemCode::ItemOff => (
                "هذا البند موقوف. فعّله أو احذفه من المعادلة.",
                "This pay item is switched off. Switch it on or take it out of the formula.",
            ),
            ProblemCode::UnknownText => (
                "هذه القيمة النصية غير معروفة.",
                "This text value is not known.",
            ),
            ProblemCode::CommaOutsideFunction => (
                "الفاصلة تفصل قيم الدالة فقط.",
                "A comma only separates the values of a function.",
            ),
            ProblemCode::FunctionWithoutBrackets => (
                "بعد اسم الدالة يأتي قوس مفتوح.",
                "An open bracket follows the name of a function.",
            ),
            ProblemCode::WrongNumberOfValues => (
                "عدد القيم داخل الدالة غير صحيح.",
                "The function has too few or too many values.",
            ),
            ProblemCode::NumberExpected => (
                "المطلوب هنا رقم، لا شرط ولا نص.",
                "A number is needed here, not a condition or a text.",
            ),
            ProblemCode::ConditionExpected => (
                "المطلوب هنا شرط يكون صحيحًا أو خاطئًا.",
                "A condition that is true or false is needed here.",
            ),
            ProblemCode::TextOnlyEquals => (
                "النص يُقارن بنص آخر وبعلامة يساوي فقط.",
                "A text is only compared with another text, and only with the equals sign.",
            ),
            ProblemCode::BranchesDiffer => (
                "نتيجتا الشرط يجب أن تكونا من النوع نفسه.",
                "Both results of the condition must be of the same kind.",
            ),
            ProblemCode::InvalidDecimals => (
                "عدد خانات التقريب رقم صحيح من 0 إلى 12.",
                "The decimals of a rounding are a whole number from 0 to 12.",
            ),
            ProblemCode::ResultNotNumber => (
                "نتيجة المعادلة يجب أن تكون رقمًا.",
                "The result of a formula must be a number.",
            ),
            ProblemCode::Circle => (
                "البنود تعتمد على بعضها في دائرة، فلا يمكن حسابها.",
                "The pay items use each other in a circle, so they cannot be worked out.",
            ),
        }
    }
}

/// One problem of a formula and its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub code: ProblemCode,
    /// The part it is about, counted from 0. None: the formula as a whole.
    pub at: Option<usize>,
}

impl Problem {
    pub(super) const fn at(code: ProblemCode, place: usize) -> Self {
        Problem {
            code,
            at: Some(place),
        }
    }

    pub const fn whole(code: ProblemCode) -> Self {
        Problem { code, at: None }
    }
}

/// Why the line of one person is stopped: it is never paid as 0 in silence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema), schema(as = FormulaStopReason))]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LineProblem {
    DividedByZero,
    /// The result is below zero.
    BelowZero,
    /// The root of a number below zero.
    RootBelowZero,
    /// A number on the way is too large, or too long a fraction, to be exact.
    TooLarge,
    /// The result is more than an allowance may be in a month.
    AboveMaximum,
    /// A value the formula needs is not there for this person.
    ValueMissing,
    /// An item it uses was stopped itself.
    UsesStoppedItem,
}

impl LineProblem {
    pub const ALL: [LineProblem; 7] = [
        LineProblem::DividedByZero,
        LineProblem::BelowZero,
        LineProblem::RootBelowZero,
        LineProblem::TooLarge,
        LineProblem::AboveMaximum,
        LineProblem::ValueMissing,
        LineProblem::UsesStoppedItem,
    ];

    /// (Arabic, English).
    pub const fn texts(self) -> (&'static str, &'static str) {
        match self {
            LineProblem::DividedByZero => (
                "المعادلة تقسم على صفر لهذا الموظف.",
                "The formula divides by zero for this employee.",
            ),
            LineProblem::BelowZero => (
                "نتيجة المعادلة أقل من صفر لهذا الموظف.",
                "The result of the formula is below zero for this employee.",
            ),
            LineProblem::RootBelowZero => (
                "المعادلة تأخذ جذر رقم أقل من صفر لهذا الموظف.",
                "The formula takes the root of a number below zero for this employee.",
            ),
            LineProblem::TooLarge => (
                "رقم في المعادلة أكبر من أن يُحسب بدقة لهذا الموظف.",
                "A number in the formula is too large to be exact for this employee.",
            ),
            LineProblem::AboveMaximum => (
                "نتيجة المعادلة أكبر من الحد الأعلى للبدل في الشهر (1,000,000,000 ريال) لهذا الموظف.",
                "The result of the formula is more than an allowance may be in a month (1,000,000,000 SAR) for this employee.",
            ),
            LineProblem::ValueMissing => (
                "قيمة تحتاجها المعادلة غير موجودة لهذا الموظف.",
                "A value the formula needs is not there for this employee.",
            ),
            LineProblem::UsesStoppedItem => (
                "المعادلة تستخدم بندًا توقف حسابه لهذا الموظف.",
                "The formula uses a pay item that could not be worked out for this employee.",
            ),
        }
    }
}
