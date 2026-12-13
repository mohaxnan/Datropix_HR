import { TriangleAlertIcon } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, NETWORK_FAILURE, failureFromResponse, useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import { scheduleApi } from './scheduleApi';
import { type Message, cellKind, clock12, hoursOf, refusalOf, warningMessage } from './scheduleModel';
import type { PatternPeriod, PatternWarning, ScheduleDay, WorkPattern } from './scheduleTypes';
import { useScheduleTranslation } from './useScheduleTranslation';

export const textareaClasses =
  'min-h-20 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border';

/** A labelled group of radio buttons, each with optional help under it. */
export function RadioGroup<V extends string>({
  legend,
  name,
  value,
  options,
  onChange,
  disabled = false,
}: {
  legend: string;
  name: string;
  value: V;
  options: ReadonlyArray<{ value: V; label: string; help?: string; disabled?: boolean }>;
  onChange: (value: V) => void;
  disabled?: boolean;
}) {
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="mb-1 text-sm font-medium">{legend}</legend>
      {options.map((option) => (
        <label key={option.value} className="flex min-h-(--control-height) items-start gap-2 text-sm">
          <input
            type="radio"
            name={name}
            value={option.value}
            checked={value === option.value}
            disabled={disabled || option.disabled}
            onChange={() => onChange(option.value)}
            className="mt-1 size-4 shrink-0 accent-primary"
          />
          <span>
            {option.label}
            {option.help ? <span className="block text-xs text-muted-foreground">{option.help}</span> : null}
          </span>
        </label>
      ))}
    </fieldset>
  );
}

export const scheduleThClasses = 'px-3 py-3 text-start font-medium';
export const scheduleTdClasses = 'px-3 py-3 text-start align-top';

/** Static class names, so Tailwind sees every token (`shift-1` … `shift-8`, design-tokens T-0144w). */
const SWATCH_CLASSES = ['bg-shift-1', 'bg-shift-2', 'bg-shift-3', 'bg-shift-4', 'bg-shift-5', 'bg-shift-6', 'bg-shift-7', 'bg-shift-8'];

/** The pattern's colour square. Decorative: the name is always written next to it. */
export function PatternSwatch({ color, className }: { color: number | null | undefined; className?: string }) {
  if (!color) return null;
  return (
    <span
      aria-hidden="true"
      className={cn('inline-block size-3 shrink-0 print:hidden', SWATCH_CLASSES[(color - 1) % 8], className)}
    />
  );
}

/** Translates a model `Message`; a `weekday` value becomes the weekday's name as `day`. */
export function useMessage() {
  const { t } = useScheduleTranslation();
  return (message: Message) => {
    const values: Record<string, string | number> = { ...message.values };
    if (typeof values.weekday === 'number' && values.weekday > 0) values.day = t(`weekday.${values.weekday}`);
    return t(message.key, values);
  };
}

/** "8 hours" / "7.5 ساعة" from minutes. */
export function useHours() {
  const { t } = useScheduleTranslation();
  return (minutes: number) => t('common.hours', { count: hoursOf(minutes) });
}

/** "8:00 ص – 5:00 م" for one time pair, and the periods of a day joined by " + ". */
export function useClock() {
  const { t } = useScheduleTranslation();
  const time = (value: string) => clock12(value, t('common.am'), t('common.pm'));
  const period = (start: string, end: string, nextDay: boolean) =>
    `${time(start)} – ${time(end)}${nextDay ? ` ${t('patterns.summary.nextDay')}` : ''}`;
  const periods = (list: readonly Pick<PatternPeriod, 'start_time' | 'end_time' | 'ends_next_day'>[]) =>
    list.map((item) => period(item.start_time, item.end_time, item.ends_next_day)).join(' + ');
  return { time, period, periods };
}

/** The company's patterns (active only, or all) with an id → pattern lookup. */
export function usePatterns({ includeInactive = false }: { includeInactive?: boolean } = {}) {
  const client = useApiClient();
  const pick = usePick();
  const load = useApiLoad(() => scheduleApi.listPatterns(client, includeInactive), [client, includeInactive]);
  const list: WorkPattern[] = load.state.status === 'ready' ? load.state.data.items : [];
  const byId = new Map(list.map((pattern) => [pattern.id, pattern]));
  const name = (id: string | null | undefined) => {
    const pattern = id ? byId.get(id) : undefined;
    return pattern ? pick(pattern.name_ar, pattern.name_en) : null;
  };
  return { load, list, byId, name };
}

/** One person-day as text: «مكتبي 8:00 ص – 5:00 م», «مؤقت: …», «راحة», «مفتوح 8 ساعات»… */
export function useDayText() {
  const { t } = useScheduleTranslation();
  const pick = usePick();
  const hours = useHours();
  const clock = useClock();
  return (day: ScheduleDay, { withTimes = false }: { withTimes?: boolean } = {}) => {
    const kind = cellKind(day);
    const name = day.pattern_name_ar ? pick(day.pattern_name_ar, day.pattern_name_en ?? day.pattern_name_ar) : t('roster.cell.custom');
    const times = withTimes && day.periods.length > 0 ? ` ${clock.periods(day.periods)}` : '';
    switch (kind) {
      case 'leave':
        return t('roster.cell.leave');
      case 'holiday':
        return t('roster.cell.holiday');
      case 'exempt':
        return t('roster.cell.exempt');
      case 'rest':
        return day.temporary ? `${t('roster.cell.temp')}: ${t('roster.cell.rest')}` : t('roster.cell.rest');
      case 'none':
        return t('roster.cell.none');
      case 'open':
        return `${day.temporary ? `${t('roster.cell.temp')}: ` : ''}${t('roster.cell.open', { hours: hours(day.open_required_minutes ?? 0) })}`;
      case 'temp':
        return `${t('roster.cell.temp')}: ${name}${times}`;
      default:
        return `${name}${times}`;
    }
  };
}

/** The labour-law notices (D7: shown with their legal reason, never blocking). */
export function WarningList({ warnings, title, note }: { warnings: readonly PatternWarning[]; title: string; note?: string }) {
  const message = useMessage();
  return (
    <div role="status" aria-live="polite">
      {warnings.length > 0 ? (
        <InlineMessage tone="warning">
          <p className="flex items-center gap-2 font-medium">
            <TriangleAlertIcon className="size-4 shrink-0" aria-hidden="true" />
            {title}
          </p>
          <ul className="mt-2 list-disc ps-5">
            {warnings.map((warning, index) => (
              <li key={`${warning.code}-${warning.weekday ?? 'w'}-${index}`}>{message(warningMessage(warning.code, warning.weekday))}</li>
            ))}
          </ul>
          {note ? <p className="mt-2 text-xs">{note}</p> : null}
        </InlineMessage>
      ) : null}
    </div>
  );
}

/** A failed save: a known refusal code gets its own sentence; anything else the shared message. */
export function RefusalMessage({ failure }: { failure: ApiFailure }) {
  const { t } = useScheduleTranslation();
  const refusal = refusalOf(failure);
  if (!refusal) return <SaveFailureMessage failure={failure} />;
  return (
    <InlineMessage tone="danger" role="alert">
      <p>{t(`error.${refusal}`)}</p>
    </InlineMessage>
  );
}

/** A yes / no dialog for one action; the action's failure stays in the dialog. */
export function ConfirmDialog({
  title,
  children,
  confirmLabel,
  destructive = false,
  onConfirm,
  onClose,
}: {
  title: string;
  children: ReactNode;
  confirmLabel: string;
  destructive?: boolean;
  /** Returns the failure to show, or null when done (the caller closes the dialog). */
  onConfirm: () => Promise<ApiFailure | null>;
  onClose: () => void;
}) {
  const { t } = useScheduleTranslation();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function confirm() {
    setBusy(true);
    setFailure(null);
    const outcome = await onConfirm();
    setBusy(false);
    if (outcome) setFailure(outcome);
  }

  return (
    <Dialog open onOpenChange={(open) => (!open && !busy ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.close')}>
        <DialogTitle>{title}</DialogTitle>
        <DialogDescription asChild>
          <div className="flex flex-col gap-2">{children}</div>
        </DialogDescription>
        {failure ? <RefusalMessage failure={failure} /> : null}
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose} disabled={busy}>
            {t('common.cancel')}
          </Button>
          <Button type="button" variant={destructive ? 'destructive' : 'default'} onClick={() => void confirm()} disabled={busy}>
            {busy ? t('common.working') : confirmLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** Runs a call whose success has no body (204): the failure, or null. */
export async function callNoContent(run: () => Promise<{ response: Response; error?: unknown }>): Promise<ApiFailure | null> {
  try {
    const result = await run();
    return result.response.ok ? null : failureFromResponse(result.response, result.error);
  } catch {
    return NETWORK_FAILURE;
  }
}

/** Hands a text file to the browser (export). */
export function downloadText(fileName: string, content: string, type: string): void {
  const url = URL.createObjectURL(new Blob([content], { type }));
  const link = document.createElement('a');
  link.href = url;
  link.download = fileName;
  document.body.append(link);
  link.click();
  link.remove();
  URL.revokeObjectURL(url);
}

/** True at ≥ 768 px (`md`): the roster grid; below it the day / employee lists (spec D5). */
export function useIsWide(query = '(min-width: 768px)'): boolean {
  const [wide, setWide] = useState(() => typeof window !== 'undefined' && window.matchMedia(query).matches);
  useEffect(() => {
    const media = window.matchMedia(query);
    const update = () => setWide(media.matches);
    update();
    media.addEventListener('change', update);
    return () => media.removeEventListener('change', update);
  }, [query]);
  return wide;
}

/** A localStorage that may be blocked (private mode, policies): null then. */
export function safeLocalStorage(): Storage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}
