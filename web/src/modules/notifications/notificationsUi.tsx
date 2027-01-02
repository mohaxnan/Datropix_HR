import { intlLocaleTag } from '@datropix/i18n';
import {
  ArrowLeftRightIcon,
  BadgeCheckIcon,
  BanknoteIcon,
  BellIcon,
  BellRingIcon,
  BriefcaseIcon,
  CalendarCheckIcon,
  CalendarClockIcon,
  FileBadgeIcon,
  FileClockIcon,
  FileSignatureIcon,
  FingerprintIcon,
  GavelIcon,
  HandCoinsIcon,
  HourglassIcon,
  InboxIcon,
  type LucideIcon,
  MailWarningIcon,
  PackageIcon,
  PlaneIcon,
  ReceiptTextIcon,
  UserCheckIcon,
  XCircleIcon,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { useBilingual } from '@/modules/people/peopleUi';
import type { Notification } from './notificationsApi';
import { isPayrollRun, payrollRunKey, sentenceKey } from './notificationsModel';
import { useNotificationsTranslation } from './useNotificationsTranslation';

const KIND_ICONS: Record<string, LucideIcon> = {
  APPROVAL_WAITING: InboxIcon,
  APPROVAL_REMINDER: BellRingIcon,
  APPROVAL_STEP_TAKEN: ArrowLeftRightIcon,
  REQUEST_APPROVED: BadgeCheckIcon,
  REQUEST_REJECTED: XCircleIcon,
  LETTER_READY: FileBadgeIcon,
  PAYSLIP_AVAILABLE: ReceiptTextIcon,
  SALARY_PAID: BanknoteIcon,
  SALARY_RECEIPT_REMINDER: BellRingIcon,
  SALARY_NOT_RECEIVED: XCircleIcon,
  SALARY_SHEET_RECORDED: ReceiptTextIcon,
  SALARY_RECORD_UNDONE: ReceiptTextIcon,
  SALARY_CARRY_FAILED: BellRingIcon,
  CUSTODY_ASSIGNED: PackageIcon,
  VIOLATION_DECIDED: GavelIcon,
  VIOLATION_NOT_TOLD: GavelIcon,
  BANK_ACCOUNT_CHANGED: BanknoteIcon,
  SALARY_CHANGED: BanknoteIcon,
  DOCUMENT_EXPIRING: FileClockIcon,
  CONTRACT_ENDING: FileSignatureIcon,
  PROBATION_ENDING: UserCheckIcon,
  CUSTODY_UNACKNOWLEDGED: PackageIcon,
  CUSTODY_DISPUTED: PackageIcon,
  CUSTODY_REQUEST_WAITING: PackageIcon,
  CUSTODY_RETURN_DUE: PackageIcon,
  CUSTODY_RETURN_OVERDUE: PackageIcon,
  CUSTODY_CHARGED: PackageIcon,
  CUSTODY_CHARGE_OBJECTED: PackageIcon,
  CUSTODY_CHARGE_DECIDED: PackageIcon,
  CUSTODY_REQUEST_CLOSED: PackageIcon,
  APPROVAL_PENDING_LONG: HourglassIcon,
  ATTENDANCE_OPEN_DAYS: CalendarClockIcon,
  ATTENDANCE_CONFIRMED: CalendarCheckIcon,
  ATTENDANCE_DIFFERENCE_ADDED: CalendarClockIcon,
  SHORT_ABSENCE_WITHDRAWN: CalendarClockIcon,
  OVERTIME_REQUEST_WITHDRAWN: CalendarClockIcon,
  BUSINESS_TRIP_WITHDRAWN: BriefcaseIcon,
  FLIGHT_TICKET_WITHDRAWN: PlaneIcon,
  REQUEST_CLOSED_SHIFT_REMOVED: CalendarClockIcon,
  LOAN_CONSENT_ASKED: HandCoinsIcon,
  LOAN_CONSENT_ANSWERED: HandCoinsIcon,
  EMAIL_DELIVERY_FAILING: MailWarningIcon,
  PUNCH_REMINDER: FingerprintIcon,
  ATTENDANCE_SHEET_REMINDER: BellRingIcon,
  SETTLEMENT_SHEET_WAITING: CalendarClockIcon,
};

/** The kind's icon (a bell for a kind this build does not know). */
export function KindIcon({ kind, className }: { kind: string; className?: string }) {
  const Icon = KIND_ICONS[kind] ?? BellIcon;
  return <Icon aria-hidden="true" className={className} />;
}

/** `YYYY-MM` → "ديسمبر 2026" / "December 2026"; anything else is shown as sent. */
function formatPeriod(period: string | null, locale: 'ar' | 'en'): string {
  const match = period ? /^(\d{4})-(\d{2})$/.exec(period) : null;
  if (!match) return period ?? '';
  const date = new Date(Date.UTC(Number(match[1]), Number(match[2]) - 1, 1));
  return new Intl.DateTimeFormat(intlLocaleTag(locale), { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(date);
}

/**
 * Writes a notification's sentence in the active language from its kind and parameters (the API sends
 * no text). Codes the strings do not know fall back to a generic word; an unknown kind to a generic
 * sentence — never an exception, never a raw key.
 */
export function useNotificationText() {
  const { t, i18n } = useNotificationsTranslation();
  const { t: tc } = useTranslation();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const locale = currentLocale(i18n);

  return (n: Notification): string => {
    const p = n.params;
    const name = n.employee ? pick(n.employee.full_name_ar, n.employee.full_name_en) : t('someone');
    const type = p.request_type_code
      ? t(`requestType.${p.request_type_code}`, { defaultValue: t('requestType.generic') })
      : t('requestType.generic');
    const doc = p.document_type ? tc(`people:docType.${p.document_type}`, { defaultValue: t('document') }) : t('document');
    const letter = p.letter_type ? tc(`letters:type.${p.letter_type}`, { defaultValue: p.letter_type }) : '';
    let date = '';
    if (p.due_date) {
      try {
        date = dates.civil(p.due_date);
      } catch {
        date = p.due_date;
      }
    }
    const { key, counted } = sentenceKey(n);
    const phrase = counted ? t(counted.key, { count: counted.count }) : '';
    const period = formatPeriod(p.period, locale);
    const entity = n.legal_entity ? pick(n.legal_entity.name_ar, n.legal_entity.name_en) : '';
    return t(key, {
      run: isPayrollRun(n) ? t(payrollRunKey(n), { period, entity, name }) : '',
      name,
      actor: n.actor ? pick(n.actor.full_name_ar, n.actor.full_name_en) : '',
      to: n.given_to ? pick(n.given_to.full_name_ar, n.given_to.full_name_en) : '',
      type,
      doc,
      letter,
      date,
      period,
      entity,
      // T-0148: tasks carry their number only (the title is read on the task page).
      task: p.task_number ?? '',
      within: phrase,
      since: phrase,
      defaultValue: t('kind.UNKNOWN'),
    });
  };
}

/** What the company wrote for this notice, in the reader's language, else in the one it was written in. */
export function NotificationMessage({ n, className }: { n: Notification; className?: string }) {
  const { locale } = useBilingual();
  const texts = [n.message?.text_ar, n.message?.text_en];
  const text = (locale === 'ar' ? texts : texts.reverse()).find(Boolean);
  return text ? (
    <span dir="auto" className={cn('block text-sm whitespace-pre-line wrap-anywhere', className)}>
      {text}
    </span>
  ) : null;
}

/** "When it came": the creation instant in the user's calendar settings (falls back to the raw value). */
export function useCreatedAt() {
  const dates = useDateFormatters();
  return (n: Notification): string => {
    try {
      return dates.instant(n.created_at);
    } catch {
      return n.created_at;
    }
  };
}
