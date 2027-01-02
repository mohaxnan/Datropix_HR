//! What a one-off addition or deduction is called (card T-0180): a listed type (T-0167) or a name HR
//! typed, which the company remembers with its own line code (`NAME_…`, given by the database).
//!
//! - [`match_key`] decides when two spellings are the same name;
//! - the codes and names of lines the calculation writes itself are refused, for entries and for
//!   company components: a deduction coded ABSENCE would count as pay not earned and escape the
//!   Art. 93 limit (`calc::wage_due`). Absence and social insurance are names a deduction may have: it keeps a code of its own, stays
//!   under that limit, and every answer says that the system takes it too ([`taken_by_system`], T-0280 S3l);
//! - names are never logged: the audit row of an entry carries the code only.

use std::collections::HashSet;

use access::Caller;
use db::TenantTx;
use kernel::{AppError, FieldError};
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

use crate::calc::{WORK_DAYS_ADDED, WORK_DAYS_DEDUCTED};
use crate::entry_switches::EntrySwitches;
use crate::entry_ways::{EntryPaymentWay, Ways};
use crate::group_rights::{GroupRight, groups_with};
use crate::item_base::OVERTIME;
use crate::item_settings::{PaymentWay, known_group};
use crate::payslip_pdf::{ENTRY_LABELS, SYSTEM_LABELS, name_before};
use crate::runs::{EntryKind, OTHER_ADDITION, OTHER_DEDUCTION};
use crate::{Payroll, field_error, invalid, is_code, query_failed};

/// Longest name of an entry, in characters.
pub const MAX_NAME: usize = 60;
/// Most remembered names in one answer.
const MAX_SUGGESTIONS: i64 = 50;
/// How often one save tries a new name: the database draws a random code each time, and a drawn code
/// that the company has already is drawn again (q412-3).
const CODE_ATTEMPTS: u32 = 3;
/// The name of a line the calculation writes itself.
const RESERVED_NAME: &str = "RESERVED_NAME";
/// The codes of remembered names; no other code may start like this.
const REMEMBERED_PREFIX: &str = "NAME_";

/// A ready addition (T-0280 S3f) or deduction (S3l) that is younger than the names of the companies. Its code is one no company can
/// have for an allowance or an entry of its own: until S3a a code could be sent by hand, so EID_BONUS may stand for an item of a
/// company.
pub(crate) struct ReadyType {
    pub code: &'static str,
    pub name_ar: &'static str,
    pub name_en: &'static str,
    /// How it is paid until the company says otherwise (T-0280 S3m-3).
    pub way: PaymentWay,
}

const fn ready(code: &'static str, name_ar: &'static str, name_en: &'static str) -> ReadyType {
    ReadyType {
        code,
        name_ar,
        name_en,
        way: PaymentWay::InRun,
    }
}

/// In the order of the list. An approved trip (T-0270) and an approved ticket request (T-0297) bring their amount; that of an expense
/// claim is entered by hand until T-0177.
const READY_ADDITIONS: [ReadyType; 11] = [
    ready(
        "ADD_READY_SPECIAL_ALLOWANCE",
        "بدل خاص",
        "Special allowance",
    ),
    ready(
        "ADD_READY_SALES_INCENTIVE",
        "حوافز المبيعات",
        "Sales incentive",
    ),
    ready("ADD_READY_PERFORMANCE", "حوافز أداء", "Performance bonus"),
    ready(
        "ADD_READY_KPI",
        "حوافز مؤشرات قياس الأداء الرئيسية (KPIs)",
        "KPI bonus",
    ),
    ready(
        "ADD_READY_RETENTION",
        "منحة الاحتفاظ بالموظف",
        "Retention bonus",
    ),
    ready("ADD_READY_RAMADAN", "بدل رمضان", "Ramadan bonus"),
    ready("ADD_READY_EID", "بدل العيد", "Eid bonus"),
    ready(
        "ADD_READY_TRIP_EXPENSES",
        "مصروفات رحلات العمل",
        "Business trip expenses",
    ),
    ReadyType {
        way: PaymentWay::OutsideRun,
        ..ready("ADD_READY_BUSINESS_TRIP", "رحلة عمل", "Business trip")
    },
    ReadyType {
        way: PaymentWay::OutsideRun,
        ..ready("ADD_READY_FLIGHT_TICKET", "تذكرة الطيران", "Flight ticket")
    },
    ReadyType {
        way: PaymentWay::OutsideRun,
        ..ready("ADD_READY_EXPENSE_CLAIM", "مطالبة مالية", "Expense claim")
    },
];

/// A penalty typed by hand. One that was recorded as a violation is taken by the discipline module, on a line of its own.
pub(crate) const PENALTY_BY_HAND: &str = "DED_READY_PENALTY";

/// As [`READY_ADDITIONS`], for deductions.
const READY_DEDUCTIONS: [ReadyType; 2] = [
    ready(PENALTY_BY_HAND, "خصم جزائي", "Penalty deduction"),
    ready(
        "DED_READY_ADJUSTMENT",
        "تعديل استثنائي",
        "Manual adjustment",
    ),
];

pub(crate) fn ready_type(code: &str) -> Option<&'static ReadyType> {
    READY_ADDITIONS
        .iter()
        .chain(&READY_DEDUCTIONS)
        .find(|ready| ready.code == code)
}

/// What an addition or a deduction every company has is for, in our words (Arabic, English), until the company writes its own.
pub(crate) fn about_type(code: &str) -> Option<(&'static str, &'static str)> {
    Some(match code {
        "BONUS" => (
            "مبلغ يُصرف مرة واحدة تقديرًا للموظف",
            "A single amount to thank the employee",
        ),
        "COMMISSION" => (
            "عمولة تتغير من شهر لآخر بحسب ما أنجزه الموظف",
            "A commission that changes from month to month with what the employee achieved",
        ),
        "ADD_READY_SPECIAL_ALLOWANCE" => (
            "مبلغ لظرف أو تكليف خاص في هذا الشهر",
            "An amount for a special circumstance or task of this month",
        ),
        "ADD_READY_SALES_INCENTIVE" => (
            "مبلغ عند بلوغ هدف المبيعات أو تجاوزه",
            "An amount for reaching or passing a sales target",
        ),
        "ADD_READY_PERFORMANCE" => (
            "مكافأة بعد تقييم أداء الموظف",
            "A bonus after the employee's performance review",
        ),
        "ADD_READY_KPI" => (
            "مكافأة مرتبطة بنتائج مؤشرات محددة مسبقًا",
            "A bonus tied to results of indicators agreed beforehand",
        ),
        "ADD_READY_RETENTION" => (
            "مكافأة لمن يبقى في العمل حتى تاريخ متفق عليه",
            "A bonus for staying in the job until an agreed date",
        ),
        "ADD_READY_RAMADAN" => (
            "مكافأة بمناسبة شهر رمضان",
            "A bonus for the month of Ramadan",
        ),
        "ADD_READY_EID" => ("مكافأة بمناسبة العيد", "A bonus for Eid"),
        "ADD_READY_TRIP_EXPENSES" => (
            "تعويض ما صرفه الموظف في رحلة عمل",
            "Money back for what the employee spent on a business trip",
        ),
        "ADD_READY_BUSINESS_TRIP" => (
            "ما يستحقه الموظف عن رحلة عمل كلفه بها صاحب العمل",
            "What the employee is due for a business trip he was sent on",
        ),
        "ADD_READY_FLIGHT_TICKET" => (
            "قيمة تذكرة السفر السنوية للموظف ومن تشمله السياسة من أسرته",
            "The value of the yearly travel ticket of the employee and of the family his policy covers",
        ),
        "ADD_READY_EXPENSE_CLAIM" => (
            "مبلغ دفعه الموظف عن العمل ويُعاد إليه",
            "Money the employee paid for work and gets back",
        ),
        "ALLOWANCE_DIFFERENCE" => (
            "فرق في بدل لم يُصرف كاملًا",
            "The missing part of an allowance that was not paid in full",
        ),
        "PRIOR_UNDERPAYMENT" => (
            "مبلغ مستحق للموظف من شهر سابق ولم يُصرف فيه",
            "An amount the employee was due in an earlier month and did not get",
        ),
        OTHER_ADDITION => (
            "إضافة لا تناسبها الأنواع الأخرى، وتُكتب معها ملاحظة توضحها",
            "An addition that fits no other type; a note says what it is",
        ),
        PENALTY_BY_HAND => (
            "خصم عن مخالفة غير مسجّلة في المخالفات، فالمسجّلة يخصمها المسير تلقائيًا",
            "A deduction for a violation that was not recorded: the run takes a recorded one by itself",
        ),
        "DED_READY_ADJUSTMENT" => (
            "خصم لمرة واحدة يصحح مبلغًا في راتب هذا الشهر",
            "A single deduction that corrects an amount in the pay of this month",
        ),
        "ADVANCE_RECOVERY" => (
            "استرداد سلفة على الراتب صُرفت للموظف ولم تُسجَّل في السلف",
            "Takes back a salary advance that was paid to the employee and not recorded as a loan",
        ),
        "DAMAGE_OR_LOSS" => (
            "قيمة ضرر أو فقد تسبب به الموظف في ممتلكات الشركة",
            "The value of company property the employee damaged or lost",
        ),
        "TRAFFIC_FINE" => (
            "مخالفة مرورية على مركبة الشركة يتحملها الموظف",
            "A traffic fine on a company vehicle that the employee bears",
        ),
        "PHONE_BILL" => (
            "ما زاد من فاتورة هاتف العمل ويتحمله الموظف",
            "The part of the work phone bill that the employee bears",
        ),
        "PRIOR_OVERPAYMENT" => (
            "استرداد مبلغ صُرف للموظف بالزيادة في شهر سابق",
            "Takes back an amount the employee was paid too much in an earlier month",
        ),
        OTHER_DEDUCTION => (
            "خصم لا تناسبه الأنواع الأخرى، وتُكتب معه ملاحظة توضحه",
            "A deduction that fits no other type; a note says what it is",
        ),
        _ => return None,
    })
}

/// The listed types of each kind, in the order the web offers them.
const LISTED_ADDITIONS: [&str; 16] = [
    "BONUS",
    "COMMISSION",
    "ADD_READY_SPECIAL_ALLOWANCE",
    "ADD_READY_SALES_INCENTIVE",
    "ADD_READY_PERFORMANCE",
    "ADD_READY_KPI",
    "ADD_READY_RETENTION",
    "ADD_READY_RAMADAN",
    "ADD_READY_EID",
    "ADD_READY_TRIP_EXPENSES",
    "ADD_READY_BUSINESS_TRIP",
    "ADD_READY_FLIGHT_TICKET",
    "ADD_READY_EXPENSE_CLAIM",
    "ALLOWANCE_DIFFERENCE",
    "PRIOR_UNDERPAYMENT",
    OTHER_ADDITION,
];
/// `ADVANCE_RECOVERY` is the loans module's line code too: a manual one reads the same on the payslip
/// and counts as a deduction like any other (it does not escape the Art. 93 limit).
const LISTED_DEDUCTIONS: [&str; 8] = [
    "ADVANCE_RECOVERY",
    "DAMAGE_OR_LOSS",
    "TRAFFIC_FINE",
    "PHONE_BILL",
    "PRIOR_OVERPAYMENT",
    PENALTY_BY_HAND,
    "DED_READY_ADJUSTMENT",
    OTHER_DEDUCTION,
];

/// What a company may deduct by hand under the system's own name (T-0280 S3l): the code of the system's line with its everyday
/// names. The two stay two lines, and every answer says it ([`taken_by_system`]).
const ALSO_BY_HAND: [(&str, &[&str]); 2] = [
    ("ABSENCE", &["غياب", "absent"]),
    (
        "GOSI_EMPLOYEE",
        &[
            "تأمينات",
            "تأمينات اجتماعية",
            "gosi",
            "social insurance",
            "insurance",
        ],
    ),
];

/// Everyday names of the calculation's lines, beside the printed ones ([`SYSTEM_LABELS`]) and those of [`ALSO_BY_HAND`].
const RESERVED_ALIASES: [&str; 16] = [
    // What housing was called until T-0280 S3c.
    "Housing allowance",
    "تأخير",
    "تأخر",
    "إجازة مرضية",
    "إجازة غير مدفوعة",
    "إجازة بدون أجر",
    "سلفة",
    "قرض",
    "قسط قرض",
    "إيقاف عن العمل",
    "late",
    "lateness",
    "sick leave",
    "sick pay",
    "loan",
    "suspension",
];

pub(crate) const fn listed(kind: EntryKind) -> &'static [&'static str] {
    match kind {
        EntryKind::Addition => &LISTED_ADDITIONS,
        EntryKind::Deduction => &LISTED_DEDUCTIONS,
        EntryKind::Overtime => &[],
    }
}

/// The code of a name the company remembers.
pub fn is_remembered(code: &str) -> bool {
    code.starts_with(REMEMBERED_PREFIX)
}

/// A line code the contract or the calculation (with loans and discipline) writes itself. TRANSPORT
/// has a printed name of ours but is an ordinary company component.
pub fn is_reserved_code(code: &str) -> bool {
    crate::attendance_difference::is_line_code(code)
        || (code != "TRANSPORT" && SYSTEM_LABELS.iter().any(|(c, _, _)| *c == code))
}

/// `name` is, in Arabic or English, the name of a line the calculation writes itself.
pub fn is_reserved_name(name: &str) -> bool {
    let name = plain_words(name);
    !name.is_empty()
        && SYSTEM_LABELS
            .iter()
            .filter(|(code, _, _)| is_reserved_code(code))
            .flat_map(|(code, ar, en)| {
                let (old_ar, old_en) = name_before(code).unwrap_or((ar, en));
                [*ar, *en, old_ar, old_en]
            })
            .chain(RESERVED_ALIASES)
            .chain(
                ALSO_BY_HAND
                    .iter()
                    .flat_map(|(_, names)| names.iter().copied()),
            )
            .any(|reserved| plain_words(reserved) == name)
}

/// The line of [`ALSO_BY_HAND`] with this name.
fn by_hand_too(name: &str) -> Option<&'static str> {
    let name = plain_words(name);
    ALSO_BY_HAND
        .iter()
        .find(|(code, names)| {
            let printed = SYSTEM_LABELS.iter().filter(|(c, _, _)| c == code);
            printed
                .flat_map(|(_, ar, en)| [*ar, *en])
                .chain(names.iter().copied())
                .any(|known| plain_words(known) == name)
        })
        .map(|(code, _)| *code)
}

/// The code of the line with which the system may take by itself what this deduction takes by hand: absence, the employee's social
/// insurance, or a penalty. A warning: nothing is refused, and the run shows both lines.
pub(crate) fn taken_by_system(
    kind: EntryKind,
    code: &str,
    name_ar: Option<&str>,
    name_en: Option<&str>,
) -> Option<String> {
    if kind != EntryKind::Deduction {
        return None;
    }
    if code == PENALTY_BY_HAND {
        return Some("DISCIPLINARY_DEDUCTION".to_owned());
    }
    // A penalty of the company's own is the same as the ready one (q1035-8).
    let line = |name: &str| {
        by_hand_too(name).or_else(|| {
            (ready_named(kind, name) == Some(PENALTY_BY_HAND)).then_some("DISCIPLINARY_DEDUCTION")
        })
    };
    name_ar
        .and_then(line)
        .or_else(|| name_en.and_then(line))
        .map(str::to_owned)
}

/// `name` of an item of the company as a line of a payslip, a run or a file shows it: when a line of the system reads the same, it
/// says that this one was typed by hand.
pub(crate) fn on_a_line(name: &str, arabic: bool) -> String {
    if !is_reserved_name(name) {
        return name.to_owned();
    }
    format!("{name} ({})", if arabic { "يدوي" } else { "manual" })
}

/// Characters that are not seen and only change how the text around them is shown.
const fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}' | '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}' | '\u{FEFF}'
    )
}

/// Latin and Arabic marks above or below a letter, and the tatweel. Marks of other scripts carry
/// sounds (Devanagari vowels) and stay.
const fn is_diacritic(c: char) -> bool {
    matches!(
        c,
        '\u{0300}'..='\u{036F}' | '\u{0610}'..='\u{061A}' | '\u{0640}' | '\u{064B}'..='\u{065F}'
            | '\u{0670}' | '\u{06D6}'..='\u{06DC}' | '\u{06DF}'..='\u{06E4}' | '\u{06E7}' | '\u{06E8}'
            | '\u{06EA}'..='\u{06ED}'
    )
}

/// Arabic letters and digits that are written in more than one way. The hamza forms (أ إ آ ؤ ئ) are
/// already split into letter + mark by the Unicode decomposition.
fn fold_letter(c: char) -> char {
    match c {
        'ٱ' => 'ا',
        'ة' => 'ه',
        'ى' | 'ی' => 'ي',
        'ک' => 'ك',
        '٠'..='٩' => ascii_digit(c, '٠'),
        '۰'..='۹' => ascii_digit(c, '۰'),
        other => other,
    }
}

fn ascii_digit(c: char, zero: char) -> char {
    char::from_digit(u32::from(c) - u32::from(zero), 10).unwrap_or(c)
}

/// The name without spelling differences: spaces, letter case, diacritics, Arabic letter forms and
/// digits. Two names are the same name exactly when their keys are equal. Punctuation counts.
pub fn match_key(name: &str) -> String {
    let folded: String = name
        .nfkd()
        .filter(|c| !is_invisible(*c) && !is_diacritic(*c))
        .flat_map(char::to_lowercase)
        .map(fold_letter)
        .collect();
    one_space(&folded)
}

/// [`match_key`] without punctuation, the Arabic article and the word "deduction": only to find the
/// reserved names, never to merge two names.
fn plain_words(name: &str) -> String {
    match_key(name)
        .split(|c: char| !c.is_alphanumeric())
        .map(|word| match word.strip_prefix("ال") {
            Some(rest) if rest.chars().count() >= 3 => rest,
            _ => word,
        })
        .filter(|word| !["", "حسم", "خصم", "deduction"].contains(word))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The two Arabic words for a deduction: «خصم» is ours, «حسم» was until T-0278 S10 and is typed as well.
const DEDUCTION_WORDS: [(&str, &str); 2] = [("خصم", "حسم"), ("خصومات", "حسميات")];

/// `key` (a [`match_key`]) with every word for a deduction written the first or the second way.
fn with_word(key: &str, first: bool) -> String {
    key.split(' ')
        .map(|word| {
            let (article, bare) = match word.strip_prefix("ال") {
                Some(rest) => ("ال", rest),
                None => ("", word),
            };
            DEDUCTION_WORDS
                .iter()
                .find(|(a, b)| [*a, *b].contains(&bare))
                .map_or_else(
                    || word.to_owned(),
                    |(a, b)| format!("{article}{}", if first { a } else { b }),
                )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// [`match_key`] with one word for a deduction: equal for «خصم الجوال» and «حسم الجوال». Never stored: the company may
/// have both as two names from before; then each is found by its own word ([`spellings`]).
pub(crate) fn same_item_key(name: &str) -> String {
    with_word(&match_key(name), true)
}

/// The keys under which the item called `name` may be stored, the typed one first.
pub(crate) fn spellings(name: &str) -> Vec<String> {
    let key = match_key(name);
    let mut keys = vec![key.clone()];
    for other in [with_word(&key, true), with_word(&key, false)] {
        if !keys.contains(&other) {
            keys.push(other);
        }
    }
    keys
}

fn one_space(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The name as it is saved and printed: one space between words, no control characters.
pub(crate) fn clean(name: &str) -> String {
    let visible: String = name
        .nfc()
        .filter(|c| c.is_whitespace() || !(c.is_control() || is_invisible(*c)))
        .collect();
    one_space(&visible)
}

/// What an entry is: a line code, or a name to remember.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EntryItem {
    Code(String),
    Name {
        name_ar: String,
        name_en: Option<String>,
    },
}

/// Reads `code` / `name_ar` / `name_en` of a new entry. The name of a listed type is that type, unless it is `own`: the company
/// has a name of exactly this spelling ([`has_own`]), from before the type was called so. Then it is the company's name, and no
/// rule younger than it refuses it.
pub(crate) fn item_of(
    kind: EntryKind,
    code: Option<&str>,
    name_ar: Option<&str>,
    name_en: Option<&str>,
    own: bool,
) -> Result<EntryItem, Vec<FieldError>> {
    let code = code.map(str::trim).filter(|c| !c.is_empty());
    let name_en = name_en.map(clean).filter(|n| !n.is_empty());
    let name_ar = name_ar.map(clean);
    let typed = name_ar.as_deref().is_some_and(|n| !n.is_empty()) || name_en.is_some();
    if kind == EntryKind::Overtime {
        return if typed {
            Err(vec![field_error("name_ar", "NOT_ALLOWED")])
        } else {
            Ok(EntryItem::Code("OVERTIME".to_owned()))
        };
    }
    if let Some(code) = code {
        if typed {
            return Err(vec![field_error("name_ar", "NOT_ALLOWED")]);
        }
        if !is_code(code) {
            return Err(vec![field_error("code", "INVALID_VALUE")]);
        }
        if is_reserved_code(code) && !listed(kind).contains(&code) {
            return Err(vec![field_error("code", "RESERVED_CODE")]);
        }
        return Ok(EntryItem::Code(code.to_owned()));
    }
    let name_ar = match (name_ar, &name_en) {
        (Some(name), _) => name,
        (None, Some(_)) => String::new(),
        // Neither a code nor a name: the "other" type of the kind (T-0167).
        (None, None) => {
            let other = if kind == EntryKind::Addition {
                OTHER_ADDITION
            } else {
                OTHER_DEDUCTION
            };
            return Ok(EntryItem::Code(other.to_owned()));
        }
    };
    if let Some(code) = listed_named(kind, &name_ar).filter(|_| !own) {
        return Ok(EntryItem::Code(code.to_owned()));
    }
    let mut problems: Vec<FieldError> = Vec::new();
    problems.extend(
        name_problem(kind, "name_ar", &name_ar)
            .filter(|problem| !own || problem.code != RESERVED_NAME),
    );
    if let Some(name) = &name_en {
        problems.extend(name_problem(kind, "name_en", name));
    }
    if problems.is_empty() {
        Ok(EntryItem::Name { name_ar, name_en })
    } else {
        Err(problems)
    }
}

/// The item of an entry in days (T-0198d): its kind says it all, so no other code and no name. The
/// fixed code may be sent back.
pub(crate) fn days_item(
    kind: EntryKind,
    code: Option<&str>,
    name_ar: Option<&str>,
    name_en: Option<&str>,
) -> Result<EntryItem, Vec<FieldError>> {
    let fixed = match kind {
        EntryKind::Addition => WORK_DAYS_ADDED,
        EntryKind::Deduction => WORK_DAYS_DEDUCTED,
        EntryKind::Overtime => return Err(vec![field_error("days", "NOT_ALLOWED")]),
    };
    let sent = |text: Option<&str>| text.is_some_and(|t| !t.trim().is_empty());
    let mut problems = Vec::new();
    if code.is_some_and(|c| !["", fixed].contains(&c.trim())) {
        problems.push(field_error("code", "NOT_ALLOWED"));
    }
    if sent(name_ar) || sent(name_en) {
        problems.push(field_error("name_ar", "NOT_ALLOWED"));
    }
    if problems.is_empty() {
        Ok(EntryItem::Code(fixed.to_owned()))
    } else {
        Err(problems)
    }
}

fn name_problem(kind: EntryKind, field: &str, name: &str) -> Option<FieldError> {
    let code = if name.is_empty() {
        "REQUIRED"
    } else if name.chars().count() > MAX_NAME {
        "TOO_LONG"
    } else if !match_key(name).chars().any(char::is_alphanumeric) {
        "INVALID_VALUE"
    } else if is_reserved_name(name)
        && (kind != EntryKind::Deduction || by_hand_too(name).is_none())
    {
        RESERVED_NAME
    } else {
        return None;
    };
    Some(field_error(field, code))
}

/// (Arabic, English) printed name of a listed type.
pub(crate) fn label(code: &str) -> Option<(&'static str, &'static str)> {
    ENTRY_LABELS
        .iter()
        .chain(SYSTEM_LABELS)
        .find(|(c, _, _)| *c == code)
        .map(|(_, ar, en)| (*ar, *en))
        .or_else(|| ready_type(code).map(|ready| (ready.name_ar, ready.name_en)))
}

/// The listed type of `kind` with this Arabic or English name, or that was called so until T-0280 S3q, with either word for a
/// deduction. A name of today comes first.
fn listed_named(kind: EntryKind, name: &str) -> Option<&'static str> {
    let find = |name_of: fn(&str) -> Option<(&'static str, &'static str)>| {
        let mut codes = listed(kind).iter().copied();
        codes.find(|code| is_called(name_of(code), name))
    };
    find(label).or_else(|| find(name_before))
}

/// `name` is one of these two, in any spelling.
fn is_called(names: Option<(&str, &str)>, name: &str) -> bool {
    let key = same_item_key(name);
    names.is_some_and(|(ar, en)| same_item_key(ar) == key || same_item_key(en) == key)
}

/// A name an addition or a deduction can be saved with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntryName {
    /// Send it as `code` of the entry.
    pub code: String,
    pub kind: EntryKind,
    pub name_ar: String,
    /// Null: no English name, show the Arabic one.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub name_en: Option<String>,
    /// true: a type every company has; false: a name this company remembers.
    pub listed: bool,
    /// The ways the entry can take (T-0280), in the pay group that was asked for, else as the company states them. Anything but an
    /// addition: IN_RUN. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub payment_way: PaymentWay,
    /// The way it takes when none is sent. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub default_payment_way: EntryPaymentWay,
    /// A deduction that the system may also take by itself: the code of that line (ABSENCE, GOSI_EMPLOYEE or
    /// DISCIPLINARY_DEDUCTION). A warning (T-0280). Not sent for any other name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub also_taken_by_system: Option<String>,
}

impl EntryName {
    fn with_ways(mut self, ways: &Ways) -> Self {
        let item = ways.of(self.kind, &self.code);
        (self.payment_way, self.default_payment_way) = (item.way, item.default);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntryNameList {
    /// Of the asked kind: the listed types the company did not switch off, then at most 50 remembered names (the same name first, then
    /// names that start with the letters, then the newest).
    pub items: Vec<EntryName>,
    /// The typed name is a name of the OTHER kind (a deduction while an addition is entered, or the
    /// reverse). Both can exist; they stay two names.
    #[cfg_attr(feature = "openapi", schema(required = true))]
    pub other_kind: Option<EntryName>,
    /// How overtime is paid, in the pay group that was asked for, else as the company states it: for the form that enters hours, also
    /// by somebody with rights in one pay group only. The same for every `kind`. Always sent.
    #[cfg_attr(feature = "openapi", schema(required = false))]
    pub overtime_ways: EntryWays,
}

/// The ways an entry can take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntryWays {
    pub payment_way: PaymentWay,
    /// The way it takes when none is sent.
    pub default_payment_way: EntryPaymentWay,
}

/// (code, Arabic name, English name) of a remembered name.
pub(crate) type Remembered = (String, String, Option<String>);

fn listed_entry(kind: EntryKind, code: &str) -> Option<EntryName> {
    label(code).map(|(ar, en)| EntryName {
        code: code.to_owned(),
        kind,
        name_ar: ar.to_owned(),
        name_en: Some(en.to_owned()),
        listed: true,
        payment_way: PaymentWay::InRun,
        default_payment_way: EntryPaymentWay::InRun,
        also_taken_by_system: taken_by_system(kind, code, None, None),
    })
}

fn remembered_entry(kind: EntryKind, (code, name_ar, name_en): Remembered) -> EntryName {
    EntryName {
        also_taken_by_system: taken_by_system(kind, &code, Some(&name_ar), name_en.as_deref()),
        code,
        kind,
        name_ar,
        name_en,
        listed: false,
        payment_way: PaymentWay::InRun,
        default_payment_way: EntryPaymentWay::InRun,
    }
}

/// Needs `payroll.run.edit_amounts` (T-0244 S3: only who writes entries types their names). The names
/// offered while HR types: `q` = the letters so far. `pay_group_id`: the names and the ways of payment there. 404 unknown, and for
/// somebody whose right is that of pay groups, one he has no such role in. Without it: the company's, which every one of them reads.
pub async fn suggest(
    module: &Payroll,
    caller: &Caller<'_>,
    kind: EntryKind,
    q: Option<&str>,
    pay_group_id: Option<Uuid>,
) -> Result<EntryNameList, AppError> {
    let mut tx = module
        .database()
        .begin_tenant(&caller.principal.tenant)
        .await?;
    // The names are those of the company, without a person: enough to write entries in one pay group.
    let his = groups_with(&mut tx, caller, GroupRight::EditAmounts).await?;
    known_group(&mut tx, pay_group_id).await?;
    if let (Some(his), Some(group)) = (his, pay_group_id)
        && !his.contains(&group)
    {
        return Err(AppError::not_found());
    }
    let found = offered(&mut tx, kind, q, pay_group_id).await?;
    tx.commit().await?;
    Ok(found)
}

/// What [`suggest`] answers, in the caller's transaction and without a permission check. The caller knows the pay group.
pub(crate) async fn offered(
    tx: &mut TenantTx,
    kind: EntryKind,
    q: Option<&str>,
    pay_group_id: Option<Uuid>,
) -> Result<EntryNameList, AppError> {
    let other_kind = match kind {
        EntryKind::Addition => EntryKind::Deduction,
        EntryKind::Deduction => EntryKind::Addition,
        EntryKind::Overtime => return Err(invalid("kind", "NOT_ALLOWED")),
    };
    let q = clean(q.unwrap_or_default());
    if q.chars().count() > MAX_NAME {
        return Err(invalid("q", "TOO_LONG"));
    }
    let keys = spellings(&q);
    let ways = Ways::read(tx, pay_group_id).await?;
    let off = stopped_types(tx).await?;
    let switches = EntrySwitches::read(tx, pay_group_id).await?;
    let own_instead = own_instead(tx).await?;
    let is_off = |kind: EntryKind, code: &str| {
        let of_company = off.contains(&(kind.db_value().to_owned(), code.to_owned()));
        switches.is_off(kind, code, of_company) || own_instead.contains(code)
    };
    let mut items: Vec<EntryName> = listed(kind)
        .iter()
        .filter(|code| !is_off(kind, code))
        .filter_map(|code| listed_entry(kind, code))
        .filter(|name| {
            let has = |name: &str| {
                let name = match_key(name);
                keys.iter().any(|key| name.contains(key))
            };
            has(&name.name_ar) || name.name_en.as_deref().is_some_and(has)
        })
        .collect();
    // A name is found by the names that were joined into it too (migration 0054).
    let remembered: Vec<Remembered> = sqlx::query_as(
        "SELECT n.code, n.name_ar, n.name_en FROM payroll_entry_names n \
         CROSS JOIN LATERAL ( \
             SELECT bool_or(k.match_key = q.key OR k.match_key_en = q.key) AS is_same, \
                    bool_or(starts_with(k.match_key, q.key) OR starts_with(k.match_key_en, q.key)) AS starts, \
                    bool_or(position(q.key IN k.match_key) > 0 OR position(q.key IN k.match_key_en) > 0) AS has \
             FROM payroll_entry_names k CROSS JOIN UNNEST($3::text[]) AS q (key) \
             WHERE k.tenant_id = n.tenant_id AND (k.code = n.code OR k.joined_into = n.code)) f \
         LEFT JOIN payroll_item_settings s ON s.tenant_id = n.tenant_id AND s.pay_group_id = $5 \
             AND s.item_kind = n.kind AND s.item_code = n.code \
         WHERE n.tenant_id = $1 AND n.kind = $2 AND n.joined_into IS NULL AND COALESCE(s.enabled, n.stopped_at IS NULL) \
           AND ('' = ANY($3) OR f.has) \
         ORDER BY f.is_same DESC, f.starts DESC, n.created_at DESC, n.id LIMIT $4",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.db_value())
    .bind(&keys)
    .bind(MAX_SUGGESTIONS)
    .bind(pay_group_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("suggest entry names"))?;
    items.extend(remembered.into_iter().map(|r| remembered_entry(kind, r)));
    let other = if keys.iter().any(String::is_empty) {
        None
    } else if let Some(code) = listed_named(other_kind, &q) {
        listed_entry(other_kind, code).filter(|_| !is_off(other_kind, code))
    } else {
        sqlx::query_as(
            "SELECT t.code, t.name_ar, t.name_en FROM payroll_entry_names n \
             JOIN payroll_entry_names t ON t.tenant_id = n.tenant_id AND t.code = COALESCE(n.joined_into, n.code) \
             LEFT JOIN payroll_item_settings s ON s.tenant_id = t.tenant_id AND s.pay_group_id = $4 \
                 AND s.item_kind = t.kind AND s.item_code = t.code \
             WHERE n.tenant_id = $1 AND n.kind = $2 AND n.match_key = ANY($3) AND COALESCE(s.enabled, t.stopped_at IS NULL) \
             ORDER BY array_position($3, n.match_key) LIMIT 1",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(other_kind.db_value())
        .bind(&keys)
        .bind(pay_group_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(query_failed("find the name in the other kind"))?
        .map(|r| remembered_entry(other_kind, r))
    };
    let overtime = ways.of(EntryKind::Overtime, OVERTIME);
    Ok(EntryNameList {
        overtime_ways: EntryWays {
            payment_way: overtime.way,
            default_payment_way: overtime.default,
        },
        items: items
            .into_iter()
            .map(|name| name.with_ways(&ways))
            .collect(),
        other_kind: other.map(|name| name.with_ways(&ways)),
    })
}

/// A remembered name, and whether the company stopped using it (T-0170).
pub(crate) struct KnownName {
    pub kind: EntryKind,
    pub name: Remembered,
    pub stopped: bool,
    /// The code of the name it was joined into; it is then stopped as well.
    pub joined_into: Option<String>,
}

/// The ready types of additions and deductions the company switched off (T-0280 S2, migration 0129): (kind, code).
pub(crate) async fn stopped_types(
    tx: &mut TenantTx,
) -> Result<HashSet<(String, String)>, AppError> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT kind, code FROM payroll_ready_entry_types WHERE tenant_id = $1 AND stopped_at IS NOT NULL",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list ready types that are off"))?;
    Ok(rows.into_iter().collect())
}

/// The ready types of S3f and S3l whose name an addition or a deduction of the company already has, in Arabic or English and in any spelling, also
/// one that is off or joined: the company has its own item instead, and is not offered the ready one beside it.
pub(crate) async fn own_instead(tx: &mut TenantTx) -> Result<HashSet<&'static str>, AppError> {
    Ok(all_remembered(tx)
        .await?
        .into_iter()
        .flat_map(|known| {
            [Some(known.name.1), known.name.2]
                .into_iter()
                .flatten()
                .filter_map(|name| ready_named(known.kind, &name))
                .collect::<Vec<_>>()
        })
        .collect())
}

/// The ready type of S3f or S3l with this name, in either language, or an older listed type that got this name with T-0280 S3q. Such a
/// name can be older than the type, or than its new name: then the item of the company that has it, also as its English name, comes
/// first. The names the older listed types always had were always found before that.
pub(crate) fn ready_named(kind: EntryKind, name: &str) -> Option<&'static str> {
    listed_named(kind, name).filter(|code| {
        let before = name_before(code);
        ready_type(code).is_some() || (before.is_some() && !is_called(before, name))
    })
}

/// The company's own item whose English name is typed, when a ready type of S3f or S3l has that name too ([`ready_named`]); a joined
/// one gives the one it was joined into, a living one comes first.
pub(crate) async fn own_by_english(
    tx: &mut TenantTx,
    kind: EntryKind,
    name: Option<&str>,
) -> Result<Option<String>, AppError> {
    let Some(name) = name.filter(|name| ready_named(kind, name).is_some()) else {
        return Ok(None);
    };
    sqlx::query_scalar(
        "SELECT COALESCE(joined_into, code) FROM payroll_entry_names \
         WHERE tenant_id = $1 AND kind = $2 AND match_key_en = $3 \
         ORDER BY joined_into IS NOT NULL, created_at, id LIMIT 1",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.db_value())
    .bind(match_key(name))
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed(
        "find the company's own item by its English name",
    ))
}

/// 400 `code` NAME_STOPPED when `code` is a ready type that is off for these `switches`. The caller holds the lock of the run.
pub(crate) async fn refuse_stopped_type(
    tx: &mut TenantTx,
    kind: EntryKind,
    code: &str,
    switches: &EntrySwitches,
) -> Result<(), AppError> {
    let of_company = || (kind.db_value().to_owned(), code.to_owned());
    let off = listed(kind).contains(&code)
        && switches.is_off(kind, code, stopped_types(tx).await?.contains(&of_company()));
    if off { Err(stopped("code")) } else { Ok(()) }
}

fn stopped(field: &str) -> AppError {
    invalid(field, "NAME_STOPPED")
}

/// The remembered name with this code, in the caller's transaction (its tenant only). The code of a joined
/// name finds the name it was joined into. 400 `code` NAME_STOPPED when it is off for these `switches`.
pub(crate) async fn find(
    tx: &mut TenantTx,
    kind: EntryKind,
    code: &str,
    switches: &EntrySwitches,
) -> Result<Option<Remembered>, AppError> {
    // Until this transaction ends nobody deletes the name (T-0280 S2).
    sqlx::query(
        "SELECT 1 FROM payroll_entry_names WHERE tenant_id = $1 AND code = $2 FOR KEY SHARE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(code)
    .execute(&mut **tx)
    .await
    .map_err(query_failed("hold entry name"))?;
    match find_kept(tx, kind, code).await? {
        Some((name, off)) if switches.is_off(kind, &name.0, off) => Err(stopped("code")),
        found => Ok(found.map(|(name, _)| name)),
    }
}

/// [`find`] for an entry that has the name already: a stopped one is found too, with `true`.
pub(crate) async fn find_kept(
    tx: &mut TenantTx,
    kind: EntryKind,
    code: &str,
) -> Result<Option<(Remembered, bool)>, AppError> {
    let found: Option<(String, String, Option<String>, bool)> = sqlx::query_as(
        "SELECT t.code, t.name_ar, t.name_en, t.stopped_at IS NOT NULL FROM payroll_entry_names n \
         JOIN payroll_entry_names t ON t.tenant_id = n.tenant_id AND t.code = COALESCE(n.joined_into, n.code) \
         WHERE n.tenant_id = $1 AND n.kind = $2 AND n.code = $3",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.db_value())
    .bind(code)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find entry name"))?;
    Ok(found.map(|(code, name_ar, name_en, stopped)| ((code, name_ar, name_en), stopped)))
}

/// Every remembered name with its kind, the newest first, in the caller's transaction.
pub(crate) async fn all_remembered(tx: &mut TenantTx) -> Result<Vec<KnownName>, AppError> {
    type Row = (String, String, String, Option<String>, bool, Option<String>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT kind, code, name_ar, name_en, stopped_at IS NOT NULL, joined_into FROM payroll_entry_names \
         WHERE tenant_id = $1 ORDER BY created_at DESC, id",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut **tx)
    .await
    .map_err(query_failed("list entry names"))?;
    Ok(rows
        .into_iter()
        .filter_map(|(kind, code, name_ar, name_en, stopped, joined_into)| {
            EntryKind::from_db(&kind).map(|kind| KnownName {
                kind,
                name: (code, name_ar, name_en),
                stopped,
                joined_into,
            })
        })
        .collect())
}

/// The company has a name with exactly this key, stopped and joined ones too: it is looked for before the listed types. Of a name
/// that is also a ready type of S3l («خصم جزائي»), the company's own can be written with the other word for a deduction.
pub(crate) async fn has_own(
    tx: &mut TenantTx,
    kind: EntryKind,
    name_ar: Option<&str>,
) -> Result<bool, AppError> {
    let Some(name) = name_ar.filter(|name| !match_key(name).is_empty()) else {
        return Ok(false);
    };
    let keys = own_keys(kind, name);
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_entry_names WHERE tenant_id = $1 AND kind = $2 AND match_key = ANY($3))",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.db_value())
    .bind(keys)
    .fetch_one(&mut **tx)
    .await
    .map_err(query_failed("find the company's own name"))
}

/// The keys under which a name of the company counts as `name` before the listed types ([`has_own`]).
pub(crate) fn own_keys(kind: EntryKind, name: &str) -> Vec<String> {
    if ready_named(kind, name).is_some() {
        spellings(name)
    } else {
        vec![match_key(name)]
    }
}

/// The key a new name is saved under: that of the name the company has with the other word for a deduction, held until the
/// transaction ends, else its own. The typed word wins when the company has both.
async fn key_for(tx: &mut TenantTx, kind: EntryKind, name_ar: &str) -> Result<String, AppError> {
    let keys = spellings(name_ar);
    let own = match_key(name_ar);
    if keys.len() == 1 {
        return Ok(own);
    }
    let found: Option<String> = sqlx::query_scalar(
        "SELECT match_key FROM payroll_entry_names WHERE tenant_id = $1 AND kind = $2 AND match_key = ANY($3) \
         ORDER BY array_position($3, match_key) LIMIT 1 FOR KEY SHARE",
    )
    .bind(tx.tenant().tenant_id.as_uuid())
    .bind(kind.db_value())
    .bind(&keys)
    .fetch_optional(&mut **tx)
    .await
    .map_err(query_failed("find entry name by either word"))?;
    Ok(found.unwrap_or(own))
}

/// The remembered name for a typed one: the row with the same key, else a new row. One statement on
/// the unique key, so two people who type the same new name at once get the same code. The first
/// spelling stays; only a missing English name is filled in. A taken code is drawn again. A name that was
/// joined into another one gives the other one. 400 `name_ar` NAME_STOPPED when the name is off for these
/// `switches`.
pub(crate) async fn remember(
    tx: &mut TenantTx,
    kind: EntryKind,
    name_ar: &str,
    name_en: Option<&str>,
    membership_id: Uuid,
    switches: &EntrySwitches,
) -> Result<Remembered, AppError> {
    let key_en = name_en.map(match_key).unwrap_or_default();
    let key_ar = key_for(tx, kind, name_ar).await?;
    // A refused INSERT would end the whole transaction: the savepoint keeps it usable.
    sqlx::query("SAVEPOINT entry_name")
        .execute(&mut **tx)
        .await
        .map_err(query_failed("savepoint"))?;
    let mut attempts_left = CODE_ATTEMPTS;
    loop {
        type Saved = (String, String, Option<String>, bool, bool);
        let saved: Result<Saved, sqlx::Error> = sqlx::query_as(
            "INSERT INTO payroll_entry_names AS n (tenant_id, kind, name_ar, name_en, match_key, match_key_en, \
             created_by_membership_id) VALUES ($1, $2, $3, $4, $5, $6, $7) \
             ON CONFLICT (tenant_id, kind, match_key) DO UPDATE SET \
                 name_en = COALESCE(n.name_en, EXCLUDED.name_en), \
                 match_key_en = CASE WHEN n.name_en IS NULL THEN EXCLUDED.match_key_en ELSE n.match_key_en END \
             RETURNING n.code, n.name_ar, n.name_en, n.stopped_at IS NOT NULL, n.joined_into IS NOT NULL",
        )
        .bind(tx.tenant().tenant_id.as_uuid())
        .bind(kind.db_value())
        .bind(name_ar)
        .bind(name_en)
        .bind(&key_ar)
        .bind(&key_en)
        .bind(membership_id)
        .fetch_one(&mut **tx)
        .await;
        match saved {
            Err(error) if attempts_left > 1 && is_taken_code(&error) => {
                attempts_left -= 1;
                sqlx::query("ROLLBACK TO SAVEPOINT entry_name")
                    .execute(&mut **tx)
                    .await
                    .map_err(query_failed("rollback savepoint"))?;
            }
            saved => {
                let (code, name_ar, name_en, is_stopped, is_joined) =
                    saved.map_err(query_failed("remember entry name"))?;
                let (name, is_stopped) = if is_joined {
                    find_kept(tx, kind, &code)
                        .await?
                        .ok_or_else(AppError::internal)?
                } else {
                    ((code, name_ar, name_en), is_stopped)
                };
                if switches.is_off(kind, &name.0, is_stopped) {
                    return Err(stopped("name_ar"));
                }
                // One transaction may remember many names (an entry file, T-0170).
                sqlx::query("RELEASE SAVEPOINT entry_name")
                    .execute(&mut **tx)
                    .await
                    .map_err(query_failed("release savepoint"))?;
                return Ok(name);
            }
        }
    }
}

fn is_taken_code(error: &sqlx::Error) -> bool {
    error.as_database_error().and_then(|e| e.constraint()) == Some("payroll_entry_names_code")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runs::EntryKind::{Addition, Deduction, Overtime};

    /// T-0278 S10: either word for a deduction finds the same item; other words do not move.
    #[test]
    fn either_word_for_a_deduction_is_the_same_item() {
        for (a, b) in [
            ("خصم الجوال", "حسم الجوال"),
            ("الخصم الشهري", "الحسم الشهري"),
            ("خصومات أخرى", "حسميات أخرى"),
        ] {
            assert_eq!(same_item_key(a), same_item_key(b), "{a}");
            assert_ne!(match_key(a), match_key(b), "{a}");
            assert_eq!(spellings(a), [match_key(a), match_key(b)]);
            assert_eq!(spellings(b), [match_key(b), match_key(a)]);
        }
        assert_eq!(spellings("مكافأة").len(), 1);
        assert_ne!(same_item_key("خصمان"), same_item_key("حسمان"));
        for name in ["حسم آخر", "خصم آخر"] {
            let item = item_of(Deduction, None, Some(name), None, false).unwrap();
            assert_eq!(item, EntryItem::Code(OTHER_DEDUCTION.to_owned()));
        }
        for name in ["حسم الغياب", "خصم الغياب"] {
            assert!(is_reserved_name(name));
        }
    }

    /// q994-5: a name the company has from before wins over a listed type and over a reserved name; its other checks stay.
    #[test]
    fn the_own_name_of_the_company_comes_first() {
        for name in ["خصم آخر", "خصم الغياب"] {
            let item = item_of(Deduction, None, Some(name), None, true);
            let expected = EntryItem::Name {
                name_ar: name.to_owned(),
                name_en: None,
            };
            assert_eq!(item, Ok(expected));
        }
        let error = item_of(Deduction, None, Some("خصم آخر"), Some("Late"), true).unwrap_err();
        assert_eq!(
            (error[0].field.as_str(), error[0].code.as_str()),
            ("name_en", RESERVED_NAME)
        );
        let long = "ا".repeat(MAX_NAME + 1);
        assert!(item_of(Deduction, None, Some(&long), None, true).is_err());
    }

    #[test]
    fn spelling_variants_have_one_key() {
        for (a, b) in [
            ("عجز الصندوق", "  عجز   الصندوق "),
            ("عجز الصندوق", "عَجْزُ الصُّندوق"),
            ("عجز الصندوق", "عجـــز الصندوق"),
            ("مكافأة الأداء", "مكافاه الاداء"),
            ("إيجار", "ايجار"),
            ("آلة", "اله"),
            ("مؤقت", "موقت"),
            ("مستوى", "مستوي"),
            ("کتاب", "كتاب"),
            ("دفعة ١٢", "دفعة 12"),
            ("دفعة ۱۲", "دفعة 12"),
            ("Till shortage", "TILL\u{a0}Shortage\t"),
            ("Café", "cafe"),
            // Ligature and presentation forms, and characters nobody sees.
            ("\u{FEFB}", "لا"),
            ("عجز\u{200F} الصندوق\u{200B}", "عجز الصندوق"),
        ] {
            assert_eq!(match_key(a), match_key(b), "{a} / {b}");
        }
    }

    #[test]
    fn different_names_keep_different_keys() {
        for (a, b) in [
            ("عجز الصندوق", "عجز صندوق"),
            ("عجزالصندوق", "عجز الصندوق"),
            ("دفعة 1", "دفعة 11"),
            ("عهدة 1/2", "عهدة 12"),
            ("Fine +", "Fine -"),
            ("سلف", "سلفة"),
            ("قلم", "فلم"),
            // Devanagari: the vowel signs are part of the word.
            ("कि", "का"),
        ] {
            assert_ne!(match_key(a), match_key(b), "{a} / {b}");
        }
    }

    #[test]
    fn names_are_saved_clean() {
        assert_eq!(clean("  عجز \n الصندوق\u{202E} "), "عجز الصندوق");
        assert_eq!(clean("Till\u{0000} shortage"), "Till shortage");
        assert_eq!(clean(" \t\u{200B}"), "");
    }

    /// q398-2, b169-8: every line the calculation writes, by code and by its everyday names.
    #[test]
    fn names_and_codes_of_calculated_lines_are_reserved() {
        for code in [
            "BASIC",
            "HOUSING",
            "OTHER",
            "OVERTIME",
            "ABSENCE",
            "UNPAID_LEAVE",
            "SICK_LEAVE_REDUCED",
            "LATE",
            "GOSI_EMPLOYEE",
            "GOSI_EMPLOYER",
            "LOAN_INSTALLMENT",
            "ADVANCE_RECOVERY",
            "SALARY_ADVANCE",
            "DISCIPLINARY_DEDUCTION",
            "SUSPENSION_UNPAID",
            discipline::payroll::REFUND_LINE,
            custody::payroll::LINE_CODE,
            "EARLY_LEAVE",
            "SHORT_HOURS",
            "MISSING_PUNCH",
            "ATTENDANCE_DIFFERENCE_2026_11",
        ] {
            assert!(is_reserved_code(code), "{code}");
        }
        for code in ["TRANSPORT", "BONUS", "PHONE", "OTHER_DEDUCTION"] {
            assert!(!is_reserved_code(code), "{code}");
        }
        for name in [
            "Absence",
            "absence deduction",
            "ABSENCE",
            "غياب",
            "الغياب",
            "حسم الغياب",
            "خصم غِياب",
            "التأخير",
            "Lateness",
            "حسم التأخير",
            "سلفة",
            "قسط سلفة",
            "Loan",
            "Loan installment",
            "الإجازة المرضية",
            "Unpaid-leave",
            "التأمينات الاجتماعية",
            "GOSI",
            "الراتب الأساسي",
            "جزاء تأديبي",
        ] {
            assert!(is_reserved_name(name), "{name}");
        }
        for name in [
            "Till shortage",
            "عجز الصندوق",
            "غياب مستند",
            "تأمين مركبة",
            "حسم",
            "مكافأة",
            "Transport allowance",
        ] {
            assert!(!is_reserved_name(name), "{name}");
        }
    }

    fn refused(kind: EntryKind, code: Option<&str>, ar: Option<&str>, en: Option<&str>) -> String {
        item_of(kind, code, ar, en, false)
            .unwrap_err()
            .iter()
            .map(|p| format!("{}:{}", p.field, p.code))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn an_entry_is_a_type_or_a_name() {
        let code = |code: &str| EntryItem::Code(code.to_owned());
        assert_eq!(
            item_of(Deduction, None, Some(" Till  shortage "), Some(" "), false),
            Ok(EntryItem::Name {
                name_ar: "Till shortage".into(),
                name_en: None
            })
        );
        // The name of a listed type, in any spelling or language, is that type.
        for name in ["مخالفة مرورية", "مخالفه مروريه", "traffic fine"] {
            assert_eq!(
                item_of(Deduction, None, Some(name), None, false),
                Ok(code("TRAFFIC_FINE"))
            );
        }
        // A deduction's name typed for an addition is a name of its own.
        assert!(matches!(
            item_of(Addition, None, Some("Traffic fine"), None, false),
            Ok(EntryItem::Name { .. })
        ));
        // An older client sends an empty name next to the code.
        assert_eq!(
            item_of(Addition, Some("BONUS"), Some(""), None, false),
            Ok(code("BONUS"))
        );
        assert_eq!(
            item_of(Deduction, Some("ADVANCE_RECOVERY"), None, None, false),
            Ok(code("ADVANCE_RECOVERY"))
        );
        assert_eq!(
            item_of(Deduction, None, None, None, false),
            Ok(code(OTHER_DEDUCTION))
        );
        assert_eq!(
            item_of(Overtime, Some("X"), None, None, false),
            Ok(code("OVERTIME"))
        );

        let long = "ا".repeat(MAX_NAME + 1);
        assert!(item_of(Deduction, None, Some(&"ا".repeat(MAX_NAME)), None, false).is_ok());
        for (got, expected) in [
            (
                refused(Deduction, None, Some("  "), None),
                "name_ar:REQUIRED",
            ),
            (
                refused(Deduction, None, None, Some("Till")),
                "name_ar:REQUIRED",
            ),
            (
                refused(Deduction, None, Some("-- !"), None),
                "name_ar:INVALID_VALUE",
            ),
            (
                refused(Deduction, None, Some(&long), None),
                "name_ar:TOO_LONG",
            ),
            (
                refused(Addition, None, Some("Absence"), None),
                "name_ar:RESERVED_NAME",
            ),
            (
                refused(
                    Deduction,
                    None,
                    Some("التأمينات الاجتماعية (حصة المنشأة)"),
                    None,
                ),
                "name_ar:RESERVED_NAME",
            ),
            (
                refused(Deduction, None, Some("عجز"), Some("Late")),
                "name_en:RESERVED_NAME",
            ),
            (
                refused(Deduction, Some("BONUS"), Some("عجز"), None),
                "name_ar:NOT_ALLOWED",
            ),
            (
                refused(Overtime, None, Some("عجز"), None),
                "name_ar:NOT_ALLOWED",
            ),
            (
                refused(Deduction, Some("ABSENCE"), None, None),
                "code:RESERVED_CODE",
            ),
            (
                refused(Deduction, Some("LATE"), None, None),
                "code:RESERVED_CODE",
            ),
            (
                refused(Addition, Some("ADVANCE_RECOVERY"), None, None),
                "code:RESERVED_CODE",
            ),
            (
                refused(Deduction, Some("bad"), None, None),
                "code:INVALID_VALUE",
            ),
        ] {
            assert_eq!(got, expected);
        }
    }

    /// T-0280 S3l: absence and social insurance by hand are names of the company, and say that the system takes them too.
    #[test]
    fn a_deduction_may_have_the_name_of_what_the_system_takes() {
        let of = |kind, ar: &str, en: Option<&str>| taken_by_system(kind, "NAME_1", Some(ar), en);
        for (line, names) in [
            (
                "ABSENCE",
                ["غياب", "خصم الغياب", "Absence deduction", "absent"],
            ),
            (
                "GOSI_EMPLOYEE",
                ["التأمينات الاجتماعية", "تأمينات", "GOSI", "Social insurance"],
            ),
        ] {
            for name in names {
                let item = item_of(Deduction, None, Some(name), None, false);
                assert!(matches!(item, Ok(EntryItem::Name { .. })), "{name}");
                assert_eq!(of(Deduction, name, None).as_deref(), Some(line), "{name}");
                assert_eq!(of(Deduction, "بند", Some(name)).as_deref(), Some(line));
                assert_eq!(of(Addition, name, None), None);
                assert!(
                    is_reserved_name(name)
                        && item_of(Addition, None, Some(name), None, false).is_err()
                );
            }
        }
        assert_eq!(of(Deduction, "غياب مستند", None), None);
        let penalty = taken_by_system(Deduction, PENALTY_BY_HAND, None, None);
        assert_eq!(penalty.as_deref(), Some("DISCIPLINARY_DEDUCTION"));
        for (ar, en) in [
            ("خصم جزائي", None),
            ("حسم جزائي", None),
            ("بند", Some("penalty deduction")),
        ] {
            assert_eq!(of(Deduction, ar, en), penalty, "{ar}");
            assert_eq!(of(Addition, ar, en), None);
        }
        assert_eq!(of(Deduction, "تسوية يدوية", None), None);
        assert!(about_type(PENALTY_BY_HAND).is_some());
    }

    /// T-0280 S3q: what the company called so before we did is its own; the names we always had find our type first, as ever.
    #[test]
    fn a_new_name_of_ours_never_takes_an_item_of_the_company() {
        for (kind, new, old) in [
            (Deduction, "أخرى", "خصم آخر"),
            (Deduction, "Other", "Other deduction"),
            (Addition, "إضافات أخرى", "إضافة أخرى"),
            (Deduction, "أضرار في أصول", "تلف أو فقدان عهدة"),
        ] {
            assert!(ready_named(kind, new).is_some(), "{new}");
            assert_eq!(ready_named(kind, old), None, "{old}");
            assert_eq!(listed_named(kind, new), listed_named(kind, old), "{new}");
        }
        let own = item_of(Deduction, None, Some("أخرى"), None, true).unwrap();
        assert!(matches!(own, EntryItem::Name { .. }));
        // Lines of the system keep their old names to themselves too.
        for name in [
            "العمل الإضافي",
            "وقت إضافي",
            "نسيان بصمة",
            "خصم البصمة الناقصة",
            "Early leave",
        ] {
            assert!(is_reserved_name(name), "{name}");
        }
    }

    #[test]
    fn every_listed_type_has_a_name_that_finds_it() {
        for kind in [Addition, Deduction] {
            for code in listed(kind) {
                let (ar, en) = label(code).unwrap();
                let (old_ar, old_en) = name_before(code).unwrap_or((ar, en));
                for name in [ar, en, old_ar, old_en] {
                    assert_eq!(listed_named(kind, name), Some(*code), "{name}");
                }
                // Every one says what it is for (T-0280 S3q).
                let (about_ar, about_en) = about_type(code).unwrap();
                assert!(about_ar.chars().count() <= 100 && about_en.chars().count() <= 110);
            }
        }
        // The types with a printed name are exactly the listed ones (the advance is a system line).
        assert_eq!(
            ENTRY_LABELS.len() + READY_ADDITIONS.len() + READY_DEDUCTIONS.len() + 1,
            LISTED_ADDITIONS.len() + LISTED_DEDUCTIONS.len()
        );
    }
}
