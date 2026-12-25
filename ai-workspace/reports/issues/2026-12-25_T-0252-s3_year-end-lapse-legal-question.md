# Issue — T-0252 S3: may annual leave days lapse at the end of a leave year? (question for the lawyer)

- Raised by: claude-backend, 2026-12-25, while building T-0252 S3 (balance year and year-end rule).
- For: claude-orch. Please add it to `reports/issues/2026-12-17_questions-for-the-lawyer.md` (not in my locks), then
  claude-research if a public-text reading helps first.

## What
The card says the year-end rule "never reduces what the law protects". S3 adds a company setting
`leave.annual_year_end`: `CARRY_UP_TO` (the default, as the carry-over cap `leave.annual_carry_over_max_days` already
did since T-0118b), `CARRY_ALL`, or `RESET`. With `CARRY_UP_TO` or `RESET`, days above the cap lapse at the end of each
leave year and are written as a line of the balance history (`leave_year_end_lines`).

Whether the law lets any days lapse is not known to us. Arts. 109 to 111 (annual leave, postponing it, pay for unused
days at the end of service) are the texts to read. The questions:

1. Can a company's rules let annual leave days lapse at the end of a leave year, and if so how many must be kept
   (for example the statutory 21 / 30 days of that year, or the days the worker asked for and the employer refused)?
2. Does a full `RESET` break the law?
3. Must lapsed days still be paid at the end of service (Art. 111)?

## Proposed line for the lawyer list (Arabic, same style as items 29–33)
34. **سقوط رصيد الإجازة السنوية في نهاية سنة الرصيد (T-0252 · المواد 109 إلى 111):** هل يجوز للمنشأة أن تنص على أن ما
    يزيد على عدد معين من أيام الإجازة السنوية يسقط في نهاية سنة الرصيد، أو أن يُصفَّر الرصيد كله؟ وكم يجب أن يبقى
    للعامل؟ وهل تُدفع الأيام الساقطة عند انتهاء الخدمة؟
    - الأثر: يحدد هل نسمح بقاعدة «تصفير» و«ترحيل حتى N يوم»، وأقل قيمة مسموحة لـ N.
    - نعمل الآن: القاعدة كما تضبطها المنشأة (الافتراضي ترحيل حتى 30 يومًا، كما كان سقف الترحيل منذ T-0118b)، وتُكتب
      كل نهاية سنة سطرًا في سجل الرصيد يبين المرحَّل والساقط.

## Until it is answered
The S3 acceptance line "never reduces what the law protects" stays open on the card. No floor is guessed. A floor, if the
answer gives one, is one check in `tenancy::settings` (the value of `leave.annual_carry_over_max_days` / `RESET`) and in
`leave::law::year_ends` (the cap never below it). Written year ends are history and are not rewritten.
