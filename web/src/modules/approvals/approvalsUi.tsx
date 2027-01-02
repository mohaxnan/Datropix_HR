import {
  CircleAlertIcon,
  CircleCheckIcon,
  CircleMinusIcon,
  CircleXIcon,
  ClockIcon,
  type LucideIcon,
  Undo2Icon,
} from 'lucide-react';
import { type FormEvent, type ReactNode, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { SaveFailureMessage } from '@/components/states';
import { Badge as ScopedBadge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, useApiLoad } from '@/lib/apiResult';
import { useThemeScope } from '@/lib/themeScope';
import { cn } from '@/lib/utils';
import { useOptionalSession } from '@/modules/auth/session';
import { approvalsApi } from './approvalsApi';
import { shortRef } from './approvalsForms';
import { type Chain, type EmployeeRef, MAX_MANAGER_LEVEL, type RequestStatus, type RoleView, type StepRules, type StepSpec } from './approvalsTypes';
import { useApprovalsTranslation } from './useApprovalsTranslation';

export const thClasses = 'px-4 py-3 text-start font-medium';
export const tdClasses = 'px-4 py-3 text-start align-top';

/** The membership the signed-in user acts as (null before the session is known, e.g. in isolated tests). */
export function useMyMembershipId(): string | null {
  const session = useOptionalSession();
  return session?.state.status === 'signed-in' ? session.state.session.membership_id : null;
}

/** "Name · EMP-0001" in the active language (T-0141, UAT L5). */
export function usePersonLabel() {
  const pick = usePick();
  return (person: EmployeeRef): string => `${pick(person.full_name_ar, person.full_name_en)} · ${person.employee_code}`;
}

/**
 * How a membership is shown: "You" for the signed-in user; else the person's name and employee number
 * when the API sent his employee record (T-0140/T-0141, UAT L5); a short reference only as the fallback
 * (no employee record, e.g. an external approver).
 */
export function useMemberLabel() {
  const { t } = useApprovalsTranslation();
  const me = useMyMembershipId();
  const person = usePersonLabel();
  /** `unnamed`: what to say instead of the short reference (T-0189). */
  return (id: string | null | undefined, employee?: EmployeeRef | null, unnamed?: string): string => {
    if (!id) return employee ? person(employee) : t('common.system');
    if (me && id === me) return t('common.you');
    if (employee) return person(employee);
    return unnamed ?? t('common.member', { ref: shortRef(id) });
  };
}

/** Picks the Arabic or English value for the active language. */
export function usePick() {
  const { i18n } = useTranslation();
  const locale = currentLocale(i18n);
  return (ar: string, en: string) => (locale === 'ar' ? ar || en : en || ar);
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
  if (useThemeScope()) return <ScopedBadge tone={tone} icon={Icon}>{children}</ScopedBadge>;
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

const STATUS_LOOK: Record<RequestStatus, { tone: Tone; icon: LucideIcon }> = {
  IN_APPROVAL: { tone: 'info', icon: ClockIcon },
  APPROVED: { tone: 'success', icon: CircleCheckIcon },
  REJECTED: { tone: 'danger', icon: CircleXIcon },
  RETURNED: { tone: 'warning', icon: Undo2Icon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
};

/** `takenBack`: approved, and the leave or short absence was taken back since (T-0230). The approval itself stays. */
export function StatusBadge({ status, takenBack }: { status: RequestStatus; takenBack?: string | null }) {
  const { t } = useApprovalsTranslation();
  if (status === 'APPROVED' && takenBack) {
    return (
      <Badge tone="muted" icon={CircleMinusIcon}>
        {t('status.takenBack')}
      </Badge>
    );
  }
  const look = STATUS_LOOK[status] ?? STATUS_LOOK.IN_APPROVAL;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`status.${status}`)}
    </Badge>
  );
}

export function OverdueBadge() {
  const { t } = useApprovalsTranslation();
  return (
    <Badge tone="danger" icon={CircleAlertIcon}>
      {t('detail.overdue')}
    </Badge>
  );
}

/** True when a step's due time has passed. */
export function isOverdue(dueAt: string | null | undefined, now: number = Date.now()): boolean {
  return !!dueAt && Date.parse(dueAt) < now;
}

/** The roles every company starts with: their names are the same everywhere. */
const DEFAULT_ROLES = ['owner', 'hr_admin', 'hr_officer', 'manager', 'employee'] as const;

/**
 * The company's role list, asked for only when one of these codes is a role the company made itself.
 * Null while loading, for a reader who may not see the roles, or when no list is needed.
 */
export function useRoleNamesFor(codes: ReadonlyArray<string | null | undefined>): readonly RoleView[] | null {
  const client = useApiClient();
  const needed = codes.some((code) => !!code && !DEFAULT_ROLES.some((known) => known === code));
  const { state } = useApiLoad<{ roles: readonly RoleView[] }>(
    () => (needed ? approvalsApi.listRoles(client) : Promise.resolve({ data: { roles: [] }, response: new Response() })),
    [client, needed],
  );
  return state.status === 'ready' ? state.data.roles : null;
}

/** A role by its name: the company's own name for it, else the name of a default role. Never the code (T-0184). */
export function useRoleName(roles?: readonly RoleView[] | null) {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  return (code: string | null | undefined): string => {
    const role = roles?.find((candidate) => candidate.code === code);
    if (role) return pick(role.name_ar, role.name_en);
    const known = DEFAULT_ROLES.find((candidate) => candidate === code);
    return t(`detail.role.${known ?? 'other'}`);
  };
}

/** "Direct manager", "Role: HR admin", "User #1A2B3C4D"… for a chain step. */
export function useStepActorLabel(roles?: readonly RoleView[] | null) {
  const { t } = useApprovalsTranslation();
  const member = useMemberLabel();
  const roleName = useRoleName(roles);
  /** `people`: whom the path names, as the server knows them. */
  return (step: StepSpec, people: Chain['people'] = []): string => {
    switch (step.actor) {
      case 'PERSON':
        return member(step.membership_id, people.find((one) => one.membership_id === step.membership_id)?.person);
      case 'ROLE':
        return t('actor.roleNamed', { role: roleName(step.role_code) });
      case 'DIRECT_MANAGER': {
        const level = Math.min(Math.max(step.manager_level ?? 1, 1), MAX_MANAGER_LEVEL);
        return level === 1 ? t('actor.DIRECT_MANAGER') : t(`actor.DIRECT_MANAGER_${level as 2 | 3 | 4 | 5}`);
      }
      case 'AUTO_APPROVE':
      case 'AUTO_REJECT':
      case 'MAIN_DEPARTMENT_HEAD':
      case 'BRANCH_MANAGER':
      case 'AREA_MANAGER':
      case 'BUSINESS_UNIT_MANAGER':
      case 'GROUP_MANAGER':
        return t(`actor.${step.actor}`);
      default:
        return t('actor.DEPARTMENT_HEAD');
    }
  };
}

/** What the steps of this type may not say, and why; nothing for a type without such a rule. */
export function StepRulesNote({ rules }: { rules: StepRules }) {
  const { t } = useApprovalsTranslation();
  if (!rules.silence) return null;
  const key = rules.silence === 'money' ? 'chains.moneyNote' : rules.silence === 'amount' ? 'chains.amountNote' : rules.rejects ? 'chains.personDecidesNote' : 'chains.personApprovesNote';
  return <InlineMessage tone="info">{t(key)}</InlineMessage>;
}

/** The name the server gives to the path every request type starts with. */
const SEEDED_PATH_NAMES: readonly string[] = ['Default', 'Fallback'];

/** A path's name as the company reads it: the seeded English name is said in the active language. */
export function useChainName() {
  const { t } = useApprovalsTranslation();
  return (name: string): string => (SEEDED_PATH_NAMES.includes(name) ? t('chains.defaultName') : name);
}

/** "—" for a missing value, read out as "Not set". */
export function NotSet() {
  const { t } = useApprovalsTranslation();
  return (
    <span className="text-muted-foreground">
      <span aria-hidden="true">—</span>
      <span className="sr-only">{t('common.notSet')}</span>
    </span>
  );
}

/** A code / reference shown left-to-right inside Arabic text. */
export function Ltr({ children }: { children: ReactNode }) {
  return (
    <bdi dir="ltr" className="font-mono tabular-nums">
      {children}
    </bdi>
  );
}

/** A polite live region for "saved" / "decided" confirmations; `warning`: saved, and something of it still has to be done. */
export function Notice({ text, tone = 'success' }: { text: string | null; tone?: 'success' | 'warning' }) {
  return (
    <div role="status" aria-live="polite">
      {text ? (
        <InlineMessage tone={tone} className="mb-4">
          {text}
        </InlineMessage>
      ) : null}
    </div>
  );
}

/**
 * The shell of every approvals form dialog: title, error summary or save failure, fields,
 * Save / Cancel. Closing is blocked while saving. After a failed check, focus moves to the first
 * invalid field. `wide` = the drawer layout (chain editor).
 */
export function FormDialog({
  title,
  description,
  saving,
  failure,
  hasErrors,
  onClose,
  onSubmit,
  submitLabel,
  submitVariant = 'default',
  dismissLabel,
  wide = false,
  stickyActions = false,
  savingLabel,
  hideCancel = false,
  hideSubmit = false,
  submitDisabled = false,
  denied,
  beforeActions,
  children,
}: {
  title: string;
  description?: ReactNode;
  saving: boolean;
  failure: ApiFailure | null;
  /** Names the missing right of a plain 403 ({@link SaveFailureMessage}). */
  denied?: string;
  hasErrors: boolean;
  onClose: () => void;
  /** Returns true when the form had errors (focus then moves to the first one). */
  onSubmit: () => Promise<boolean> | boolean;
  submitLabel?: string;
  submitVariant?: 'default' | 'destructive';
  /** Names the first button where "Cancel" would read like the action itself. */
  dismissLabel?: string;
  wide?: boolean;
  /** A long form: full height on a phone, with Save / Cancel always in view. */
  stickyActions?: boolean;
  /** Replaces "Saving…" while `saving`. */
  savingLabel?: string;
  /** The record is saved already: nothing is left to cancel. */
  hideCancel?: boolean;
  /** Nothing can be sent yet, or at all: the dialog only tells. */
  hideSubmit?: boolean;
  /** The action is refused as things stand; the form says why in one line. */
  submitDisabled?: boolean;
  /** Stands with the buttons: what has to be seen before saving, also from the top of a long form. */
  beforeActions?: ReactNode;
  children?: ReactNode;
}) {
  const { t } = useApprovalsTranslation();
  const formRef = useRef<HTMLFormElement>(null);
  // Opened from state, not from a Radix trigger: the button that opened it gets the focus back here.
  const [opener] = useState(() => document.activeElement);

  function restoreFocus(event: Event) {
    event.preventDefault();
    const taken = document.activeElement !== null && document.activeElement !== document.body;
    if (!taken && opener instanceof HTMLElement && opener.isConnected) opener.focus();
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    const invalid = await onSubmit();
    if (invalid) {
      // The frame lets the errors render first. Someone already in another field by then stays there:
      // a field loses its error as it is typed in, so "the first invalid one" may be the next field (T-0184).
      const from = document.activeElement;
      requestAnimationFrame(() => {
        const form = formRef.current;
        const moved = document.activeElement !== from && form?.contains(document.activeElement);
        if (!moved) form?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
      });
    }
  }

  return (
    <Dialog open onOpenChange={(open) => (!open && !saving ? onClose() : undefined)}>
      <DialogContent
        closeLabel={t('common.close')}
        className={cn(wide && 'max-w-3xl', stickyActions && 'max-sm:min-h-full')}
        onCloseAutoFocus={restoreFocus}
        // Escape in a field with an open list of suggestions closes the list, not the form.
        onEscapeKeyDown={(event) => {
          const field = event.target;
          if (field instanceof HTMLElement && field.matches('[role="combobox"][aria-expanded="true"]')) event.preventDefault();
        }}
      >
        <DialogTitle>{title}</DialogTitle>
        {description ? <DialogDescription>{description}</DialogDescription> : null}
        <form ref={formRef} noValidate onSubmit={(event) => void submit(event)} className={cn('flex flex-col gap-4', stickyActions && 'grow')}>
          {hasErrors ? (
            <InlineMessage tone="danger" role="alert">
              {t('form.summary')}
            </InlineMessage>
          ) : failure ? (
            <SaveFailureMessage failure={failure} denied={denied} />
          ) : null}
          {children}
          <div className={stickyActions ? 'sticky -bottom-6 -mx-6 -mb-6 mt-auto border-t border-border bg-card px-6 py-3' : undefined}>
            {beforeActions}
            <DialogFooter>
              {hideCancel ? null : (
                <Button type="button" variant="outline" onClick={onClose} disabled={saving}>
                  {dismissLabel ?? t('common.cancel')}
                </Button>
              )}
              {hideSubmit ? null : (
                <Button type="submit" variant={submitVariant} disabled={saving || submitDisabled}>
                  {saving ? (savingLabel ?? t('common.saving')) : (submitLabel ?? t('common.save'))}
                </Button>
              )}
            </DialogFooter>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** "Show more" under a cursor-paged table (with the failure of the last attempt, if any). */
export function LoadMore({
  hasMore,
  loading,
  failure,
  onClick,
}: {
  hasMore: boolean;
  loading: boolean;
  failure: ApiFailure | null;
  onClick: () => void;
}) {
  const { t } = useApprovalsTranslation();
  if (!hasMore) return null;
  return (
    <div className="mt-4 flex flex-col items-center gap-2">
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      <Button type="button" variant="outline" onClick={onClick} disabled={loading}>
        {loading ? t('common.loadingMore') : t('common.loadMore')}
      </Button>
    </div>
  );
}

/** A table in a focusable, labelled scroll region (narrow screens scroll the table, not the page). */
export function TableRegion({ label, className, children }: { label: string; className?: string; children: ReactNode }) {
  return (
    <div
      className={cn('overflow-x-auto rounded-card border border-border outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background', className)}
      role="region"
      aria-label={label}
      tabIndex={0}
    >
      {children}
    </div>
  );
}

/** Tabs as a row of buttons with `aria-pressed` (simple filters over one list, not separate panels). */
export function FilterTabs<K extends string>({
  label,
  tabs,
  value,
  onChange,
}: {
  label: string;
  tabs: ReadonlyArray<{ key: K; label: string }>;
  value: K;
  onChange: (key: K) => void;
}) {
  return (
    <div role="group" aria-label={label} className="mb-4 flex flex-wrap gap-2">
      {tabs.map((tab) => (
        <Button
          key={tab.key}
          type="button"
          size="sm"
          variant={tab.key === value ? 'secondary' : 'ghost'}
          aria-pressed={tab.key === value}
          onClick={() => onChange(tab.key)}
        >
          {tab.label}
        </Button>
      ))}
    </div>
  );
}

/** A labelled on/off checkbox row. */
export function CheckboxField({
  label,
  checked,
  onChange,
  name,
  disabled = false,
  invalid = false,
  describedBy,
}: {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  name: string;
  disabled?: boolean;
  /** A required box left empty: FormDialog moves the focus to it (`aria-invalid`). */
  invalid?: boolean;
  /** The id of the message that explains the error. */
  describedBy?: string;
}) {
  return (
    <label className={`flex min-h-(--control-height) items-center gap-2 text-sm font-medium${disabled ? ' text-muted-foreground' : ''}`}>
      <input
        type="checkbox"
        name={name}
        className="size-4 accent-primary"
        disabled={disabled}
        aria-invalid={invalid || undefined}
        aria-describedby={describedBy}
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
      />
      {label}
    </label>
  );
}
