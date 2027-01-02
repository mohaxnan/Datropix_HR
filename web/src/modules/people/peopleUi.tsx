import { daysBetween } from '@datropix/date-utils';
import {
  CircleAlertIcon,
  CircleCheckIcon,
  CircleMinusIcon,
  ClockIcon,
  type LucideIcon,
} from 'lucide-react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { usePeopleTranslation } from './usePeopleTranslation';
import { cn } from '@/lib/utils';
import type { EmployeeStatus } from './peopleTypes';

/** Documents expiring within this many days are flagged (the "expiring documents" page uses the same window). */
export const EXPIRY_WINDOW_DAYS = 60;

export const thClasses = 'px-4 py-3 text-start font-medium';
export const tdClasses = 'px-4 py-3 text-start';

/** Picks the Arabic or English value for the active language; the other one is the secondary line. */
export function useBilingual() {
  const { i18n } = useTranslation();
  const locale = currentLocale(i18n);
  return {
    locale,
    pick: (ar: string, en: string) => (locale === 'ar' ? ar : en),
    other: (ar: string, en: string) => (locale === 'ar' ? en : ar),
    otherLang: locale === 'ar' ? 'en' : 'ar',
  };
}

type Tone = 'success' | 'warning' | 'danger' | 'muted' | 'info';

const toneClasses: Record<Tone, string> = {
  success: 'border-success-border bg-success-bg text-success-fg',
  warning: 'border-warning-border bg-warning-bg text-warning-fg',
  danger: 'border-danger-border bg-danger-bg text-danger-fg',
  info: 'border-info-border bg-info-bg text-info-fg',
  muted: 'border-border bg-muted text-muted-foreground',
};

/** A badge = icon SHAPE + text (never colour alone, WCAG 1.4.1). */
export function Badge({ tone, icon: Icon, children }: { tone: Tone; icon: LucideIcon; children: ReactNode }) {
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1.5 whitespace-nowrap rounded-badge border px-2 py-0.5 text-xs font-medium',
        toneClasses[tone],
      )}
    >
      <Icon className="size-3.5" aria-hidden="true" />
      {children}
    </span>
  );
}

const STATUS_LOOK: Record<EmployeeStatus, { tone: Tone; icon: LucideIcon }> = {
  ACTIVE: { tone: 'success', icon: CircleCheckIcon },
  INACTIVE: { tone: 'muted', icon: CircleMinusIcon },
};

export function EmployeeStatusBadge({ status }: { status: EmployeeStatus }) {
  const { t } = usePeopleTranslation();
  const look = STATUS_LOOK[status] ?? STATUS_LOOK.ACTIVE;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`status.${status}`)}
    </Badge>
  );
}

/** Where an expiry date stands against today: expired / within the window / valid / no date. */
export function expiryState(daysLeft: number | null): { kind: 'none' | 'expired' | 'soon' | 'valid'; days: number } {
  if (daysLeft === null) return { kind: 'none', days: 0 };
  if (daysLeft < 0) return { kind: 'expired', days: -daysLeft };
  if (daysLeft <= EXPIRY_WINDOW_DAYS) return { kind: 'soon', days: daysLeft };
  return { kind: 'valid', days: daysLeft };
}

/**
 * Validity of a document: give `daysLeft` (the API's `days_left`) or `expiry` + `today` (civil dates).
 * Expired = danger, within 60 days = warning, later = valid.
 */
export function ExpiryBadge({ daysLeft, expiry, today }: { daysLeft?: number; expiry?: string | null; today?: string }) {
  const { t } = usePeopleTranslation();
  const state = expiryState(daysLeft ?? (expiry && today ? daysBetween(today, expiry) : null));
  switch (state.kind) {
    case 'none':
      return (
        <Badge tone="muted" icon={CircleMinusIcon}>
          {t('expiry.none')}
        </Badge>
      );
    case 'expired':
      return (
        <Badge tone="danger" icon={CircleAlertIcon}>
          {state.days === 1 ? t('expiry.expiredOne') : t('expiry.expired', { count: state.days })}
        </Badge>
      );
    case 'soon':
      return (
        <Badge tone="warning" icon={ClockIcon}>
          {state.days === 0
            ? t('expiry.expiredToday')
            : state.days === 1
              ? t('expiry.soonOne')
              : t('expiry.soon', { count: state.days })}
        </Badge>
      );
    default:
      return (
        <Badge tone="success" icon={CircleCheckIcon}>
          {t('expiry.valid')}
        </Badge>
      );
  }
}

/** "—" for a missing value, read out as "Not set". */
export function NotSet() {
  const { t } = usePeopleTranslation();
  return (
    <span className="text-muted-foreground">
      <span aria-hidden="true">—</span>
      <span className="sr-only">{t('common.notSet')}</span>
    </span>
  );
}

/** A code/number shown left-to-right inside Arabic text. */
export function Ltr({ children }: { children: ReactNode }) {
  return (
    <bdi dir="ltr" className="font-mono tabular-nums">
      {children}
    </bdi>
  );
}

/** Shows only the last 4 characters of a sensitive number (the full value never reaches the screen); of a short one, none. */
export function masked(value: string | null | undefined) {
  return value ? <MaskedNumber last4={value.endsWith('*') ? '' : value.slice(-4)} /> : null;
}

/** The bullets are not read aloud: a screen reader hears «رقم مخفي ينتهي بـ 1234» instead (u840-6). */
function MaskedNumber({ last4 }: { last4: string }) {
  const { t } = usePeopleTranslation();
  return (
    <Ltr>
      <span aria-hidden="true">{`••••••${last4}`}</span>
      <span className="sr-only">{last4 ? t('maskedNumber', { last4 }) : t('maskedNumberShort')}</span>
    </Ltr>
  );
}

/** A label/value grid for read-only record details. */
export function DetailList({ items, columns = 3 }: { items: ReadonlyArray<{ label: string; value: ReactNode }>; columns?: 2 | 3 }) {
  return (
    <dl className={cn('grid grid-cols-1 gap-x-8 gap-y-4 sm:grid-cols-2', columns === 3 && 'lg:grid-cols-3')}>
      {items.map(({ label, value }) => (
        <div key={label} className="flex flex-col gap-1">
          <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
          <dd className="text-sm">{value ?? <NotSet />}</dd>
        </div>
      ))}
    </dl>
  );
}
