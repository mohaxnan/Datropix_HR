//! The words of a printed request (T-0206): the facts of the built-in types and their codes, as the
//! screen says them (`packages/i18n/locales/*/approvals.json`, `fact`).

/// How a fact is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Money,
    Count,
    /// Basis points.
    Share,
    /// One `YYYY-MM`, or several joined by commas.
    Months,
    Day,
    /// `HH:MM`.
    Time,
    LeaveType,
    /// One of [`CODES`], or several joined by commas.
    Code,
    /// The Arabic name; the English one is this fact.
    Name(&'static str),
    /// true or false.
    YesNo,
    /// A name the company wrote, as it is.
    Words,
}

/// (fact, Arabic, English, kind) in reading order.
#[rustfmt::skip]
pub(crate) const FACTS: &[(&str, &str, &str, Kind)] = &[
    ("legal_entity_name_ar", "الكيان النظامي", "Legal entity", Kind::Name("legal_entity_name_en")),
    ("pay_group_name_ar", "مجموعة الرواتب", "Pay group", Kind::Name("pay_group_name_en")),
    ("month", "الشهر", "Month", Kind::Months),
    ("employee_count", "عدد الموظفين", "Employees", Kind::Count),
    ("left_out", "يُستبعد الكشف كله، فلا يحسب منه المسير شيئًا", "The whole sheet is left out: pay takes nothing of it", Kind::YesNo),
    ("days_with_punches", "أيام فيها بصمات في الكشف", "Days with punches on the sheet", Kind::Count),
    ("gross_total", "إجمالي الاستحقاقات", "Total earnings", Kind::Money),
    ("deduction_total", "إجمالي الخصومات", "Total deductions", Kind::Money),
    ("net_total", "الصافي", "Net", Kind::Money),
    ("left_out_people", "لا يصرف لهم هذا المسير", "Employees this run does not pay", Kind::Count),
    ("paid_net_total", "صافي من يصرف لهم المسير", "Net of the employees it pays", Kind::Money),
    ("earlier_salary_people", "لهم رواتب أشهر سابقة تُصرف مع هذا الراتب", "Also paid: employees with an unpaid earlier salary", Kind::Count),
    ("earlier_salary_total", "مجموعها، وليس ضمن الصافي", "Their total, not part of the net", Kind::Money),
    ("above_half_count", "موظفون يُخصم منهم أكثر من نصف الأجر بحكم محكمة", "Employees deducted above half of the wage, by a court decision", Kind::Count),
    ("above_half_total", "مجموع الزيادة على النصف", "Total above the half", Kind::Money),
    ("outside_run_people", "لهم إضافات تُصرف يدويًا خارج المسير", "Employees with additions to pay by hand outside the run", Kind::Count),
    ("outside_run_total", "مجموع الإضافات خارج المسير، وليس ضمن الصافي", "Total outside the run, not part of the net", Kind::Money),
    ("outside_run_excess_people", "سُجّل لهم يدويًا أكثر من المستحق", "Employees with more recorded by hand than is due", Kind::Count),
    ("outside_run_excess", "مجموع الزيادة المسجلة يدويًا، ولا يستردها هذا المسير", "Total recorded by hand above what is due, not taken back by this run", Kind::Money),
    ("attendance_left_out_people", "موظفون سجّلوا حضورًا لا يحسبه هذا المسير", "Employees whose punches this run leaves out", Kind::Count),
    ("attendance_left_out_days", "أيام فيها بصمات لا يحسبها هذا المسير", "Days with punches this run leaves out", Kind::Count),
    ("attendance_unconfirmed_people", "موظفون يُصرف لهم بلا حضور لأن كشفهم لم يُعتمد", "Employees paid without attendance: sheet not confirmed", Kind::Count),
    ("attendance_unconfirmed_sheets", "كشوف حضور لم تُعتمد حين صُرف بلا حضورها", "Attendance sheets not confirmed when it was paid without them", Kind::Count),
    ("attendance_unconfirmed_overtime_minutes", "دقائق إضافي في هذه الكشوف لا يصرفها هذا المسير", "Overtime minutes on these sheets that this run does not pay", Kind::Count),
    ("raises_without_past_count", "زيادات رواتب لا تُدفع عن أشهر سابقة", "Raises not paid for earlier months", Kind::Count),
    ("letter_type", "نوع الخطاب", "Letter type", Kind::Code),
    ("language", "لغة الخطاب", "Letter language", Kind::Code),
    ("leave_type_code", "نوع الإجازة", "Leave type", Kind::LeaveType),
    // T-0270: a business trip, before the number of its days.
    ("city", "المدينة", "City", Kind::Words),
    ("first_day", "أول يوم", "First day", Kind::Day),
    ("last_day", "آخر يوم", "Last day", Kind::Day),
    ("days", "عدد الأيام", "Days", Kind::Count),
    // T-0153: a change of an approved leave.
    ("start_date", "أول يوم في الإجازة", "First day of the leave", Kind::Day),
    ("end_date_before", "آخر يوم في الإجازة قبل التعديل", "Last day of the leave before the change", Kind::Day),
    ("end_date_after", "آخر يوم في الإجازة بعد التعديل", "Last day of the leave after the change", Kind::Day),
    ("return_date", "أول يوم عمل بعد العودة", "First day back at work", Kind::Day),
    ("pay_may_differ", "في التعديل يوم من شهر أُقفل مسيره، وقد يختلف راتبه عن الصحيح", "A changed day is in a locked pay run: its pay may be wrong", Kind::YesNo),
    ("allowances", "البدلات المطلوبة", "Allowances asked for", Kind::Code),
    // T-0297: flight tickets.
    ("ticket_year", "سنة التذاكر", "Year of the tickets", Kind::Count),
    ("ticket_count", "عدد التذاكر", "Tickets", Kind::Count),
    ("family_members", "منها لأفراد الأسرة", "Of them for family members", Kind::Count),
    ("hire_date", "تاريخ المباشرة", "Hire date", Kind::Day),
    ("ticket_paid_this_year", "صُرفت له تذكرة هذه السنة", "A ticket of this year was paid", Kind::YesNo),
    ("work_date", "اليوم المطلوب تصحيحه", "Day to correct", Kind::Day),
    ("from_time", "من الساعة", "From", Kind::Time),
    ("to_time", "إلى الساعة", "To", Kind::Time),
    ("minutes", "المدة بالدقائق", "Minutes away", Kind::Count),
    ("worked_minutes", "الإضافي المحسوب من البصمات بالدقائق", "Overtime counted from the punches, in minutes", Kind::Count),
    ("month_minutes", "مجموع دقائق الشهر مع هذا الطلب", "Minutes this month, this request included", Kind::Count),
    ("limit_minutes", "حد الشركة الشهري بالدقائق", "Company limit per month, in minutes", Kind::Count),
    ("kind", "النوع", "Kind", Kind::Code),
    ("category", "نوع العهدة", "Custody item", Kind::Code),
    ("principal", "مبلغ السلفة", "Loan amount", Kind::Money),
    ("months", "الأشهر المطلوب تأجيلها", "Months to postpone", Kind::Months),
    ("postponed_amount", "مجموع الأقساط المؤجلة", "Total of the postponed installments", Kind::Money),
    ("from_month", "أول شهر في الخطة الجديدة", "First month of the new plan", Kind::Months),
    ("last_month", "آخر شهر في الخطة الجديدة", "Last month of the new plan", Kind::Months),
    ("installment_count", "عدد الأقساط", "Installments", Kind::Count),
    ("first_month", "أول شهر للخصم", "First month to deduct", Kind::Months),
    ("installment_share_bp", "أكبر قسط من الأجر الشهري", "Largest installment, share of the monthly wage", Kind::Share),
    ("installment_share_band", "نطاق أكبر قسط من الأجر الشهري", "Largest installment, range of the monthly wage", Kind::Code),
    ("monthly_amount", "القسط الشهري الجديد", "New monthly installment", Kind::Money),
    ("settle_amount", "مبلغ السداد المبكر", "Early payment amount", Kind::Money),
    ("effect", "أثر السداد", "Effect of the payment", Kind::Code),
    ("intended_on", "اليوم الذي ينوي السداد فيه", "Day they plan to pay", Kind::Day),
    ("warnings", "للمراجعة قبل الاعتماد", "To review before approval", Kind::Code),
    ("occurrence", "التكرار", "Occurrence", Kind::Count),
    ("penalty_kind", "الجزاء", "Penalty", Kind::Code),
    ("severity", "الأهمية", "Severity", Kind::Code),
    ("deduction_amount", "مبلغ الخصم", "Deduction", Kind::Money),
    // T-0290 S-G: amounts somebody set by hand on a settlement. The first two before everything else of it, and never as the legal amount.
    ("award_below_calculated", "مكافأة نهاية الخدمة أقل من المبلغ المحسوب بمقدار", "The end-of-service award is below the calculated amount by", Kind::Money),
    ("leave_below_calculated", "بدل رصيد الإجازات أقل من المبلغ المحسوب بمقدار", "The pay of the leave balance is below the calculated amount by", Kind::Money),
    ("termination_type", "سبب انتهاء الخدمة", "Reason for leaving", Kind::Code),
    ("service_days", "مدة الخدمة بالأيام", "Service in days", Kind::Count),
    ("award_calculated", "مكافأة نهاية الخدمة المحسوبة", "Calculated end-of-service award", Kind::Money),
    ("award_edited", "مكافأة نهاية الخدمة بعد التعديل", "End-of-service award after the edit", Kind::Money),
    ("leave_calculated", "بدل رصيد الإجازات المحسوب", "Calculated pay of the leave balance", Kind::Money),
    ("leave_edited", "بدل رصيد الإجازات بعد التعديل", "Pay of the leave balance after the edit", Kind::Money),
    // T-0290 S-B: a formula of the pay group gave less than the company's rules, so the rules pay.
    ("award_by_formula", "مكافأة نهاية الخدمة بمعادلة مجموعة الرواتب", "End-of-service award by the formula of the pay group", Kind::Money),
    ("award_raised_to_rules", "رُفعت المكافأة إلى ما تعطيه قواعد الشركة", "The award was raised to what the company's rules give", Kind::Money),
    ("leave_by_formula", "بدل رصيد الإجازات بمعادلة مجموعة الرواتب", "Pay of the leave balance by the formula of the pay group", Kind::Money),
    ("leave_raised_to_rules", "رُفع بدل رصيد الإجازات إلى ما تعطيه قواعد الشركة", "The pay of the leave balance was raised to what the company's rules give", Kind::Money),
    ("compensation_by_formula", "تعويض المادة 77 بمعادلة مجموعة الرواتب", "Compensation of Art. 77 by the formula of the pay group", Kind::Money),
    ("compensation_raised_to_rules", "رُفع التعويض إلى الحد النظامي", "The compensation was raised to the legal amount", Kind::Money),
    ("formulas_not_worked_out", "عدد معادلات مجموعة الرواتب التي تعذر حسابها، فاحتُسب المبلغ بقواعد الشركة", "Formulas of the pay group that could not be worked out, paid by the company's rules", Kind::Count),
    ("settlement_additions", "إضافات على المخالصة", "Additions to the settlement", Kind::Money),
    ("settlement_additions_outside", "إضافات تُصرف يدويًا خارج المخالصة", "Additions paid by hand outside the settlement", Kind::Money),
    ("settlement_deductions", "خصومات على المخالصة", "Deductions from the settlement", Kind::Money),
    // T-0290: the changed attendance days of closed months.
    ("attendance_to_pay", "فروق حضور أشهر سابقة تُصرف في التسوية", "Attendance differences of closed months paid in the settlement", Kind::Money),
    ("attendance_to_take", "فروق حضور أشهر سابقة تُخصم في التسوية", "Attendance differences of closed months deducted in the settlement", Kind::Money),
    ("attendance_days_left_out", "عدد أيام فروق الحضور التي استُبعدت من التسوية بسبب", "Attendance differences left out of the settlement with a reason", Kind::Count),
    ("attendance_left_out_to_pay", "فروق حضور لصالح الموظف استُبعدت", "Attendance differences in his favour that were left out", Kind::Money),
    ("attendance_left_out_to_take", "فروق حضور على الموظف استُبعدت", "Attendance differences against him that were left out", Kind::Money),
    // T-0290 S-F1: the salary up to the last working day.
    ("salary_to_pay", "راتب آخر المدة الذي تصرفه التسوية", "The last salary paid in the settlement", Kind::Money),
    ("salary_to_take", "ما زاد من خصومات آخر راتب ويُخصم في التسوية", "What the deductions of the last salary are above it, deducted in the settlement", Kind::Money),
    ("salary_months_left_out", "عدد أشهر الراتب التي استُبعدت من التسوية بسبب", "Salary months left out of the settlement with a reason", Kind::Count),
    ("salary_months_skipped", "عدد أشهر الراتب المتخطاة التي لا تصرفها التسوية ولم يُقرَّر فيها شيء", "Skipped salary months that nobody decided about and the settlement does not pay", Kind::Count),
    // T-0326: the attendance sheet of the settlement was dismissed.
    ("sheet_days_left_out", "عدد أيام الحضور التي لا تحتسبها التسوية، لا إضافة ولا خصمًا", "Attendance days the settlement leaves out, neither added nor deducted", Kind::Count),
    ("sheet_overtime_unpaid_minutes", "دقائق عمل إضافي مسجلة لا تحتسبها التسوية", "Minutes of recorded overtime the settlement does not count", Kind::Count),
    // T-0280 S7, q1111-3: the months before whose run was locked without him.
    ("earlier_months_paid_less", "إضافات الأشهر السابقة أقل من المبلغ الذي تقرر صرفه بمقدار", "The additions for earlier months are below the amount decided for them by", Kind::Money),
    ("earlier_months_in_settlement", "عدد الأشهر السابقة التي تُصرف بإضافة في المخالصة", "Earlier months to be paid by an addition of this settlement", Kind::Count),
    ("earlier_months_paid_outside", "عدد الأشهر السابقة التي صُرفت بطريقة أخرى أو لا شيء مستحق فيها", "Earlier months paid in another way or with nothing owed", Kind::Count),
    ("net_amount", "صافي المستحقات", "Net due", Kind::Money),
    ("platform", "نظام الجوال", "Phone system", Kind::Code),
    // T-0257: the employee's own resignation.
    ("last_working_day", "آخر يوم عمل مقترح", "Proposed last working day", Kind::Day),
    ("notice_required_days", "مدة الإشعار المطلوبة بالأيام", "Notice required, in days", Kind::Count),
    ("notice_given_days", "مدة الإشعار المقدَّمة بالأيام", "Notice given, in days", Kind::Count),
    ("notice_shortfall_days", "النقص في مدة الإشعار بالأيام", "Notice shortfall, in days", Kind::Count),
];

/// (type, fact, Arabic, English): where the words of [`FACTS`] would say something else about this type.
const OF_TYPE: &[(&str, &str, &str, &str)] = &[
    // Nothing is new in the plan of a request (q1030-1).
    (
        "loan",
        "monthly_amount",
        "القسط الشهري، أكبر قسط",
        "Monthly installment, the largest one",
    ),
    (
        "leave_change",
        "days",
        "عدد الأيام المضافة أو الراجعة",
        "Days added or given back",
    ),
    // Nothing is corrected on that day: he asks to be away for some hours of it (T-0207).
    (
        "short_absence",
        "work_date",
        "يوم الاستئذان",
        "Day of the absence",
    ),
    (
        "overtime_request",
        "work_date",
        "يوم العمل الإضافي",
        "Day of the overtime",
    ),
    (
        "overtime_request",
        "minutes",
        "المطلوب بالدقائق",
        "Minutes asked for",
    ),
];

/// The Arabic and English words of `fact` on a request of type `code`; `usual` = those of [`FACTS`].
pub(crate) fn label(
    code: &str,
    fact: &str,
    usual: (&'static str, &'static str),
) -> (&'static str, &'static str) {
    OF_TYPE
        .iter()
        .find(|(of, key, _, _)| *of == code && *key == fact)
        .map_or(usual, |(_, _, ar, en)| (*ar, *en))
}

/// Facts that only lead to the record, or stand beside another one.
/// The label of a phone (T-0242 S3) is the app's own model text: shown in the request, not on paper.
pub(crate) const NOT_PRINTED: &[&str] = &[
    "loan_id",
    "leave_request_id",
    "violation_code",
    "legal_entity_name_en",
    "pay_group_name_en",
    "label",
];

/// (fact, code, Arabic, English).
#[rustfmt::skip]
pub(crate) const CODES: &[(&str, &str, &str, &str)] = &[
    ("letter_type", "SALARY_CERTIFICATE", "تعريف بالراتب", "Salary certificate"),
    ("letter_type", "EXPERIENCE", "شهادة خبرة", "Experience letter"),
    ("letter_type", "NOC", "خطاب عدم ممانعة", "No-objection letter"),
    ("letter_type", "EMBASSY", "خطاب للسفارة", "Embassy letter"),
    ("letter_type", "SALARY_TRANSFER", "خطاب تحويل راتب", "Salary transfer letter"),
    ("language", "AR", "عربي", "Arabic"),
    ("language", "EN", "إنجليزي", "English"),
    ("kind", "LOAN", "سلفة", "Loan"),
    ("kind", "ADVANCE", "سلفة على الراتب", "Salary advance"),
    ("kind", "POSTPONE", "تأجيل أقساط", "Postpone installments"),
    ("kind", "RESCHEDULE", "إعادة جدولة الأقساط", "Reschedule the installments"),
    ("kind", "SETTLE", "سداد مبكر", "Early settlement"),
    ("kind", "ISSUE", "طلب عهدة", "Ask for an item"),
    ("kind", "RETURN", "إعادة عهدة", "Give an item back"),
    ("kind", "CANCEL", "إلغاء الإجازة", "Cancel the leave"),
    ("kind", "EARLY_RETURN", "عودة مبكرة", "Early return"),
    ("kind", "EXTEND", "تمديد الإجازة", "Extend the leave"),
    ("kind", "CONFIRM_RETURN", "تأكيد العودة من الإجازة", "Confirm the return from leave"),
    ("category", "LAPTOP", "حاسب محمول", "Laptop"),
    ("category", "PHONE", "جوال", "Phone"),
    ("category", "VEHICLE", "سيارة", "Vehicle"),
    ("category", "ACCESS_CARD", "بطاقة دخول", "Access card"),
    ("category", "SIM_CARD", "شريحة اتصال", "SIM card"),
    ("category", "KEY", "مفتاح", "Key"),
    ("category", "TOOL", "عدة أو أداة", "Tool"),
    ("category", "UNIFORM", "زي العمل", "Uniform"),
    ("category", "OTHER", "أخرى", "Other"),
    ("allowances", "ACCOMMODATION", "سكن", "Accommodation"),
    ("allowances", "TRANSPORT", "مواصلات", "Transport"),
    ("allowances", "FOOD", "طعام", "Food"),
    ("platform", "IOS", "آيفون", "iPhone"),
    ("platform", "ANDROID", "أندرويد", "Android"),
    ("effect", "FULL", "سداد كل المتبقي خارج مسيرات الرواتب المحسوبة", "Pays all that is left outside calculated payroll runs"),
    ("effect", "FEWER_INSTALLMENTS", "أقساط أقل بالمبلغ نفسه", "Fewer installments of the same amount"),
    ("effect", "SMALLER_INSTALLMENTS", "العدد نفسه بمبلغ أقل", "The same number at a lower amount"),
    ("installment_share_band", "WITHIN_LIMIT", "ضمن الحد المسموح", "Within the limit"),
    ("installment_share_band", "ABOVE_LIMIT", "فوق الحد، حتى 20٪", "Above the limit, up to 20%"),
    ("installment_share_band", "UP_TO_A_THIRD", "من 20٪ إلى الثلث", "From 20% up to a third"),
    ("installment_share_band", "ABOVE_A_THIRD", "أكثر من الثلث", "More than a third"),
    ("warnings", "SERVICE_MONTHS", "مدة الخدمة أقل من المطلوب", "Service is shorter than required"),
    ("warnings", "ONE_ACTIVE", "لديه سلفة قائمة", "Already has an open loan"),
    ("warnings", "MIN_AMOUNT", "المبلغ أقل من الحد الأدنى", "Amount is below the minimum"),
    ("warnings", "MAX_AMOUNT", "المبلغ أعلى من الحد الأعلى", "Amount is above the maximum"),
    ("warnings", "MAX_WAGE_MULTIPLE", "المبلغ أعلى من المسموح نسبةً إلى الأجر", "Amount is above the allowed multiple of the wage"),
    ("warnings", "MAX_INSTALLMENTS", "عدد الأقساط أكثر من المسموح", "More installments than allowed"),
    ("warnings", "INSTALLMENT_SHARE", "القسط أعلى من النسبة المسموحة من الأجر", "Installment is above the allowed share of the wage"),
    ("warnings", "EXIT_DATE", "السداد يمتد بعد تاريخ انتهاء الخدمة", "Repayment runs past the end of service"),
    ("warnings", "PROBATION", "الموظف في فترة التجربة", "The employee is on probation"),
    ("warnings", "ADVANCE_DISABLED", "السلفة على الراتب غير مفعّلة", "Salary advances are turned off"),
    ("warnings", "WAGE_UNKNOWN", "لا يوجد أجر مسجل للموظف", "The employee has no wage on record"),
    ("penalty_kind", "WRITTEN_WARNING", "إنذار كتابي", "Written warning"),
    ("penalty_kind", "DEDUCTION", "خصم من الأجر", "Wage deduction"),
    ("penalty_kind", "SUSPENSION", "إيقاف بدون أجر", "Suspension without pay"),
    ("penalty_kind", "DISMISSAL_WITH_AWARD", "فصل مع المكافأة", "Dismissal with award"),
    ("penalty_kind", "DISMISSAL_WITHOUT_AWARD", "فصل دون مكافأة", "Dismissal without award"),
    ("penalty_kind", "WITHHOLD_RAISE", "حرمان من العلاوة", "Withhold raise"),
    ("penalty_kind", "DEFER_PROMOTION", "تأجيل الترقية", "Defer promotion"),
    ("severity", "LOW", "منخفضة", "Low"),
    ("severity", "MEDIUM", "متوسطة", "Medium"),
    ("severity", "HIGH", "عالية", "High"),
    ("termination_type", "EMPLOYER_TERMINATION", "إنهاء من صاحب العمل", "Terminated by the employer"),
    ("termination_type", "CONTRACT_END", "انتهاء مدة العقد", "Contract term ended"),
    ("termination_type", "RESIGNATION", "استقالة", "Resignation"),
    ("termination_type", "ART_81_EMPLOYEE_EXIT", "ترك العمل وفق المادة 81", "Employee left under Article 81"),
    ("termination_type", "FORCE_MAJEURE", "قوة قاهرة", "Force majeure"),
    ("termination_type", "RETIREMENT", "تقاعد", "Retirement"),
    ("termination_type", "DEATH", "وفاة", "Death"),
    ("termination_type", "ART_80_DISMISSAL", "فصل وفق المادة 80", "Dismissal under Article 80"),
    // T-0152: the settlement types of the exit case.
    ("termination_type", "RESIGNATION_ART_87", "استقالة بمكافأة كاملة وفق المادة 87", "Resignation with the full award (Article 87)"),
    ("termination_type", "ART_77_UNLAWFUL", "إنهاء دون سبب مشروع وفق المادة 77", "Ended without a valid reason (Article 77)"),
    ("termination_type", "PROBATION", "إنهاء خلال فترة التجربة", "Ended during probation"),
    ("termination_type", "MUTUAL_AGREEMENT", "إنهاء باتفاق الطرفين", "Ended by mutual agreement"),
    ("termination_type", "CLOSURE", "إغلاق المنشأة أو إنهاء النشاط", "Closure or end of the activity"),
];

/// The Arabic word of a code of `fact`; the code itself when it has none.
pub(crate) fn code_ar(fact: &str, code: &'static str) -> &'static str {
    CODES
        .iter()
        .find(|(of, one, _, _)| *of == fact && *one == code)
        .map_or(code, |(_, _, ar, _)| ar)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_may_have_its_own_words_for_a_fact() {
        let day = |code: &str| {
            let (_, ar, en, _) = FACTS.iter().find(|(key, ..)| *key == "work_date").unwrap();
            label(code, "work_date", (*ar, *en))
        };
        assert_eq!(
            day("attendance_correction"),
            ("اليوم المطلوب تصحيحه", "Day to correct")
        );
        assert_eq!(day("short_absence"), ("يوم الاستئذان", "Day of the absence"));
        assert_eq!(
            day("overtime_request"),
            ("يوم العمل الإضافي", "Day of the overtime")
        );
        let monthly = |code: &str| {
            let (_, ar, en, _) = FACTS
                .iter()
                .find(|(key, ..)| *key == "monthly_amount")
                .unwrap();
            label(code, "monthly_amount", (*ar, *en)).1
        };
        assert_eq!(monthly("loan"), "Monthly installment, the largest one");
        assert_eq!(monthly("loan_change"), "New monthly installment");
        // Each exception is about a fact the paper prints.
        for (_, fact, _, _) in OF_TYPE {
            assert!(FACTS.iter().any(|(key, ..)| key == fact), "{fact}");
        }
    }

    /// The codes the paper has words for are the codes the designer offers for the same fact
    /// (approvals `fact_catalog`, T-0236 slice 6). `warnings` and `allowances` hold several codes at once: a
    /// condition only asks whether they are there.
    #[test]
    fn the_codes_with_words_are_the_choices_of_the_fact_catalogue() {
        use std::collections::{BTreeMap, BTreeSet};
        let mut offered: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (_, facts) in approvals::fact_catalog::BUILTIN_FACTS {
            for fact in facts.iter().filter(|fact| !fact.options.is_empty()) {
                offered.entry(fact.key).or_default().extend(fact.options);
            }
        }
        let mut worded: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (fact, code, _, _) in CODES
            .iter()
            .filter(|(fact, ..)| !["warnings", "allowances"].contains(fact))
        {
            worded.entry(fact).or_default().insert(code);
        }
        assert_eq!(offered, worded);
    }
}
