import { intlLocaleTag } from '@datropix/i18n';
import {
  BanIcon,
  CameraIcon,
  CheckCircle2Icon,
  ClockIcon,
  DownloadIcon,
  FilePlusIcon,
  type LucideIcon,
  RefreshCwIcon,
  ShieldAlertIcon,
  ShieldQuestionIcon,
  TriangleAlertIcon,
  UploadIcon,
  XIcon,
} from 'lucide-react';
import { type ChangeEvent, useEffect, useId, useLayoutEffect, useRef, useState, useSyncExternalStore } from 'react';
import { currentLocale } from '@/app/i18n';
import { LoadingState } from '@/components/states';
import { type BadgeTone, badgeVariants } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useThemeScope } from '@/lib/themeScope';
import { cn } from '@/lib/utils';
import { type Attachment, AttachmentQueue, type AttachmentState } from './attachmentQueue';
import { createFilesApi } from './filesApi';
import { ACCEPT, ACCEPT_PHOTO, MAX_FILES } from './fileRules';
import type { HeldFile } from './unsentFiles';
import { useAttachmentsTranslation } from './useAttachmentsTranslation';

declare module 'react' {
  interface CSSProperties {
    '--upload-size'?: string;
  }
}

/** What the surrounding screen may want to know, e.g. before it closes a dialog. */
export interface AttachmentsSummary {
  /** The server's list was read: before that (or without storage) `attached` is not known yet. */
  readonly loaded: boolean;
  /** Files still waiting or on their way: keep the control on the screen until this is 0. */
  readonly pending: number;
  /** Files the person has to try again or give up. */
  readonly notUploaded: number;
  /** Files the server holds, checked or not. */
  readonly attached: number;
  /** Those of `attached` that failed the check and never open. */
  readonly checkFailed: number;
}

export interface AttachmentsProps {
  /** Code of the kind of record, as its module registered it with the files service. */
  readonly ownerType: string;
  /** Id of the record; `null` while it is not saved yet. Chosen files are sent when the id arrives. */
  readonly ownerId: string | null;
  /** A closed record (locked month): files can be opened only. */
  readonly readOnly?: boolean;
  /** Replaces the title «المرفقات». */
  readonly title?: string;
  readonly onSummaryChange?: (summary: AttachmentsSummary) => void;
  /** Every file with its state: for a form that names the files it sends (T-0208). Not while the list is being read. */
  readonly onFilesChange?: (files: readonly HeldFile[]) => void;
  /** Fewer files than a record can hold. */
  readonly max?: number;
  /** Only these files of the record (server ids): one file field among several. */
  readonly only?: readonly string[];
  /**
   * Who removes a file the server has: `server` (the default), `none` (this person may only add), or the form
   * itself: it gets the id, and nothing is asked of the server before the form is sent.
   */
  readonly removal?: 'server' | 'none' | ((fileId: string) => void);
  /** Offers to repeat a check that could not be done; by default where files may be added. */
  readonly mayCheckAgain?: boolean;
  /** As a field of a form: marked as required, with its help and its error. */
  readonly required?: boolean;
  readonly help?: string;
  readonly error?: string;
  readonly className?: string;
}

const ICONS: Readonly<Record<AttachmentState, LucideIcon>> = {
  preparing: ClockIcon,
  waiting: ClockIcon,
  uploading: UploadIcon,
  not_uploaded: RefreshCwIcon,
  refused: BanIcon,
  incomplete: RefreshCwIcon,
  checking: ClockIcon,
  ready: CheckCircle2Icon,
  harmful: ShieldAlertIcon,
  check_failed: ShieldQuestionIcon,
};

const TONES: Readonly<Record<AttachmentState, string>> = {
  preparing: 'border-border bg-muted text-foreground',
  waiting: 'border-border bg-muted text-foreground',
  uploading: 'border-info-border bg-info-bg text-info-fg',
  not_uploaded: 'border-warning-border bg-warning-bg text-warning-fg',
  refused: 'border-danger-border bg-danger-bg text-danger-fg',
  incomplete: 'border-warning-border bg-warning-bg text-warning-fg',
  checking: 'border-info-border bg-info-bg text-info-fg',
  ready: 'border-success-border bg-success-bg text-success-fg',
  harmful: 'border-danger-border bg-danger-bg text-danger-fg',
  check_failed: 'border-warning-border bg-warning-bg text-warning-fg',
};

/** The same states in the payroll look. */
const SCOPED_TONES: Readonly<Record<AttachmentState, BadgeTone>> = {
  preparing: 'muted',
  waiting: 'muted',
  uploading: 'info',
  not_uploaded: 'warning',
  refused: 'danger',
  incomplete: 'warning',
  checking: 'info',
  ready: 'success',
  harmful: 'danger',
  check_failed: 'warning',
};

const PENDING: ReadonlySet<AttachmentState> = new Set<AttachmentState>(['preparing', 'waiting', 'uploading']);
const ATTACHED: ReadonlySet<AttachmentState> = new Set<AttachmentState>(['checking', 'ready', 'harmful', 'check_failed']);

function summaryOf(items: readonly Attachment[], loaded: boolean): AttachmentsSummary {
  const count = (test: (item: Attachment) => boolean) => items.filter(test).length;
  return {
    loaded,
    pending: count((item) => PENDING.has(item.state)),
    notUploaded: count((item) => item.state === 'not_uploaded'),
    attached: count((item) => ATTACHED.has(item.state)),
    checkFailed: count((item) => item.state === 'harmful' || item.state === 'check_failed'),
  };
}

/** The attachment control of every record. Screens use `Attachments` from `./index`, which loads this lazily. */
export default function AttachmentControl({
  ownerType,
  ownerId,
  readOnly = false,
  title,
  onSummaryChange,
  onFilesChange,
  max = MAX_FILES,
  only,
  removal = readOnly ? 'none' : 'server',
  mayCheckAgain = !readOnly,
  required = false,
  help,
  error,
  className,
}: AttachmentsProps) {
  const { t } = useAttachmentsTranslation();
  const client = useApiClient();
  const [queue] = useState(() => new AttachmentQueue(createFilesApi(client, ownerType), ownerType));
  const { load, items: all, checkPaused, announcements } = useSyncExternalStore(queue.subscribe, queue.getSnapshot);
  const items = only ? all.filter((item) => item.fileId !== null && only.includes(item.fileId)) : all;
  const titleId = useId();
  const hintId = useId();
  const errorId = useId();
  const fileInput = useRef<HTMLInputElement>(null);
  const photoInput = useRef<HTMLInputElement>(null);
  const root = useRef<HTMLDivElement>(null);
  /** The file whose removal is being confirmed. */
  const [confirming, setConfirming] = useState<string | null>(null);

  useEffect(() => {
    queue.start(ownerId);
    return () => queue.stop();
  }, [queue, ownerId]);

  useEffect(() => queue.setMax(max), [queue, max]);

  const summary = summaryOf(items, load === 'ready');
  // While the list is being read again there may be nothing to see yet: that is not "no files".
  const known = load === 'ready' || items.length > 0;
  const fingerprint = known ? JSON.stringify(items.map(({ fileId, name, state }) => [fileId, name, state])) : null;
  const tellFiles = useRef(onFilesChange);
  useEffect(() => {
    tellFiles.current = onFilesChange;
  });
  useEffect(() => {
    if (fingerprint === null) return;
    const files = JSON.parse(fingerprint) as Array<[string | null, string, AttachmentState]>;
    tellFiles.current?.(files.map(([id, name, state]) => ({ id, name, state })));
  }, [fingerprint]);

  const report = useRef(onSummaryChange);
  useEffect(() => {
    report.current = onSummaryChange;
  });
  useEffect(() => {
    report.current?.({
      loaded: summary.loaded,
      pending: summary.pending,
      notUploaded: summary.notUploaded,
      attached: summary.attached,
      checkFailed: summary.checkFailed,
    });
  }, [summary.loaded, summary.pending, summary.notUploaded, summary.attached, summary.checkFailed]);

  // A pressed button may leave with its file or its state. The focus then goes to the file's row, or to the
  // control when the row left too, never to the top of the page (WCAG 2.4.3).
  const focusedRow = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (focusedRow.current === null || document.activeElement !== document.body) return;
    const row = root.current?.querySelector<HTMLElement>(`[data-attachment="${focusedRow.current}"]`);
    (row ?? root.current)?.focus();
  });

  const choose = (event: ChangeEvent<HTMLInputElement>) => {
    const files = [...(event.target.files ?? [])];
    // So that the same file can be chosen again after it was removed.
    event.target.value = '';
    if (files.length > 0) void queue.add(files);
  };

  const places = items.filter((item) => item.state !== 'refused').length;
  const full = places >= max;
  const canAdd = !readOnly && load !== 'denied' && load !== 'off' && load !== 'failed';

  return (
    <div
      ref={root}
      role="group"
      aria-labelledby={titleId}
      aria-describedby={error ? errorId : undefined}
      aria-invalid={error ? true : undefined}
      tabIndex={-1}
      className={cn('relative flex flex-col gap-3 rounded-card border border-border bg-card p-4', error && 'border-danger-border', focusRingClasses, className)}
      onFocus={(event) => {
        const row = (event.target as HTMLElement).closest<HTMLElement>('[data-attachment]');
        focusedRow.current = row?.dataset.attachment ?? null;
      }}
      onBlur={(event) => {
        if (event.relatedTarget) focusedRow.current = null;
      }}
    >
      <div className="flex flex-col gap-1">
        <p id={titleId} className="text-sm font-medium">
          {title ?? t('title')}
          {required ? (
            <>
              <span aria-hidden="true" className="text-danger-fg">
                {' '}*
              </span>{' '}
              <span className="sr-only">{t('required')}</span>
            </>
          ) : null}
        </p>
        {help ? <p className="text-xs whitespace-pre-line text-muted-foreground">{help}</p> : null}
        {canAdd ? (
          <p id={hintId} className="text-xs text-muted-foreground">
            {full ? t('limit_reached', { n: max }) : t('hint', { n: max })}
            {ownerId === null ? ` ${t('after_save')}` : null}
          </p>
        ) : null}
      </div>

      {canAdd ? (
        <div className="flex flex-wrap gap-2">
          <input
            ref={fileInput}
            type="file"
            multiple={max > 1}
            accept={ACCEPT}
            className="sr-only"
            tabIndex={-1}
            aria-hidden="true"
            data-testid="attachments-file"
            onChange={choose}
          />
          <input
            ref={photoInput}
            type="file"
            accept={ACCEPT_PHOTO}
            capture="environment"
            className="sr-only"
            tabIndex={-1}
            aria-hidden="true"
            data-testid="attachments-photo"
            onChange={choose}
          />
          <Button type="button" variant="outline" disabled={full} aria-describedby={hintId} onClick={() => fileInput.current?.click()}>
            <FilePlusIcon aria-hidden="true" />
            {t('choose')}
          </Button>
          {/* Only where a finger is the pointer: phones and tablets have the camera. */}
          <Button
            type="button"
            variant="outline"
            disabled={full}
            aria-describedby={hintId}
            className="hidden pointer-coarse:inline-flex"
            onClick={() => photoInput.current?.click()}
          >
            <CameraIcon aria-hidden="true" />
            {t('photo')}
          </Button>
        </div>
      ) : null}

      {load === 'off' || load === 'failed' ? (
        <InlineMessage tone="warning" className="flex flex-wrap items-center gap-3">
          <span className="flex-1">{t(load === 'off' ? (readOnly ? 'off_readonly' : required ? 'off_required' : 'off') : 'failed')}</span>
          <Button type="button" variant="outline" size="sm" onClick={() => queue.retryAll()}>
            <RefreshCwIcon aria-hidden="true" />
            {t('retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {load === 'denied' ? <InlineMessage tone="info">{t('denied')}</InlineMessage> : null}

      {items.length > 0 ? (
        <ul aria-labelledby={titleId} className="flex flex-col divide-y divide-border">
          {items.map((item) => (
            <AttachmentRow
              key={item.key}
              item={item}
              queue={queue}
              max={max}
              readOnly={readOnly}
              removal={removal}
              mayCheckAgain={mayCheckAgain}
              saved={ownerId !== null}
              checkPaused={checkPaused}
              confirming={confirming === item.key}
              onConfirming={(on) => setConfirming(on ? item.key : null)}
              onChooseAgain={canAdd ? () => fileInput.current?.click() : null}
            />
          ))}
        </ul>
      ) : load === 'loading' || (load === 'idle' && ownerId !== null) ? (
        <LoadingState lines={2} label={t('loading')} />
      ) : load === 'ready' || load === 'idle' ? (
        <p className="text-sm text-muted-foreground">{t('empty')}</p>
      ) : null}
      {error ? (
        <p id={errorId} className="text-xs font-medium text-danger-fg">
          {error}
        </p>
      ) : null}

      <div role="log" aria-live="polite" className="sr-only">
        {announcements.map((entry) => (
          <p key={entry.id}>
            {entry.kind === 'problem'
              ? t('say.problem', { name: isolate(entry.name), problem: t(`problem.${entry.problem ?? 'OTHER'}`, { n: max }) })
              : t(`say.${entry.kind}`, { name: isolate(entry.name) })}
          </p>
        ))}
      </div>
    </div>
  );
}

/** Keeps a file name in its own direction inside a sentence of the other one. */
const isolate = (name: string) => `\u2068${name}\u2069`;

interface RowProps {
  item: Attachment;
  queue: AttachmentQueue;
  max: number;
  readOnly: boolean;
  removal: NonNullable<AttachmentsProps['removal']>;
  mayCheckAgain: boolean;
  saved: boolean;
  checkPaused: boolean;
  confirming: boolean;
  onConfirming: (on: boolean) => void;
  onChooseAgain: (() => void) | null;
}

function AttachmentRow({ item, queue, max, readOnly, removal, mayCheckAgain, saved, checkPaused, confirming, onConfirming, onChooseAgain }: RowProps) {
  const { t, i18n } = useAttachmentsTranslation();
  const scope = useThemeScope();
  const keep = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (confirming) keep.current?.focus();
  }, [confirming]);

  const { key, state, percent, problem, busy } = item;
  const Icon = ICONS[state];
  const moving = PENDING.has(state);
  // Not with the server yet: everybody may give up his own.
  const removable = moving || state === 'refused' || state === 'not_uploaded' ? !readOnly : removal !== 'none';
  const paused = state === 'checking' && checkPaused;
  const megabytes = new Intl.NumberFormat(intlLocaleTag(currentLocale(i18n)), { maximumFractionDigits: 1 });
  const size =
    item.size >= 1024 * 1024
      ? t('size.mb', { n: megabytes.format(item.size / (1024 * 1024)) })
      : t('size.kb', { n: megabytes.format(Math.max(1, Math.round(item.size / 1024))) });

  const help =
    state === 'checking'
      ? t(paused ? 'help.check_paused' : 'help.checking')
      : state === 'harmful' || state === 'check_failed'
        ? t(`help.${state}`)
        : null;
  const advice =
    (state === 'harmful' && !readOnly && removal !== 'none') || (state === 'check_failed' && mayCheckAgain) || (state === 'incomplete' && !readOnly)
      ? t(`advice.${state}`)
      : state === 'harmful' && !readOnly
        ? t('advice.harmful_add')
        : null;
  const status =
    state === 'waiting' && !saved
      ? t('state.waiting_save')
      : state === 'uploading' && percent !== null
        ? t('state.uploading_percent', { n: percent })
        : t(`state.${state}`);

  // Each button names its file for a screen reader; the space stays outside, or the name loses it.
  const of = (
    <>
      {' '}
      <span className="sr-only">
        <bdi>{item.name}</bdi>
      </span>
    </>
  );

  return (
    <li data-attachment={key} tabIndex={-1} className={cn('flex flex-col gap-2 py-3 first:pt-0 last:pb-0', focusRingClasses)}>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <div className="min-w-0 flex-1 basis-48">
          <p className="text-sm font-medium wrap-anywhere">
            <bdi>{item.name}</bdi>
          </p>
          <p className="text-xs text-muted-foreground">{size}</p>
        </div>
        <span
          className={
            scope ? badgeVariants({ tone: SCOPED_TONES[state] }) : cn('inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-xs font-medium', TONES[state])
          }
        >
          <Icon aria-hidden="true" className="size-3.5 shrink-0" />
          {status}
        </span>
      </div>

      {state === 'uploading' && percent !== null ? (
        <div
          role="progressbar"
          aria-label={t('progress', { name: isolate(item.name) })}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={percent}
          className="h-1.5 overflow-hidden rounded-full bg-muted"
        >
          <div className="h-full w-(--upload-size) rounded-full bg-primary" style={{ '--upload-size': `${percent}%` }} />
        </div>
      ) : null}

      {help || advice ? <p className="text-xs text-muted-foreground">{[help, advice].filter(Boolean).join(' ')}</p> : null}
      {item.opened ? <p className="text-xs text-muted-foreground">{t('opened')}</p> : null}
      {problem ? (
        <p className="flex items-start gap-1.5 text-xs font-medium text-danger-fg">
          <TriangleAlertIcon aria-hidden="true" className="size-3.5 shrink-0" />
          {t(`problem.${problem}`, { n: max })}
        </p>
      ) : null}

      {confirming && !moving && removable ? (
        <div role="group" aria-label={t('confirm.question', { name: isolate(item.name) })} className="flex flex-wrap items-center gap-2">
          <span className="text-sm" aria-hidden="true">
            {t('confirm.question', { name: isolate(item.name) })}
          </span>
          <Button ref={keep} type="button" variant="outline" size="sm" onClick={() => onConfirming(false)}>
            {t('confirm.keep')}
          </Button>
          <Button
            type="button"
            variant="destructive"
            size="sm"
            onClick={() => {
              onConfirming(false);
              if (typeof removal === 'function' && item.fileId) removal(item.fileId);
              else void queue.remove(key);
            }}
          >
            {t('confirm.remove')}
          </Button>
        </div>
      ) : (
        <div className="flex flex-wrap gap-2 empty:hidden">
          {state === 'ready' ? (
            <Button type="button" variant="outline" size="sm" aria-disabled={busy !== null} onClick={() => void queue.open(key)}>
              <DownloadIcon aria-hidden="true" />
              {t(busy === 'opening' ? 'opening' : 'open')}
              {of}
            </Button>
          ) : null}
          {paused ? (
            <Button type="button" variant="outline" size="sm" onClick={() => queue.checkNow()}>
              <RefreshCwIcon aria-hidden="true" />
              {t('check_now')}
              {of}
            </Button>
          ) : null}
          {mayCheckAgain && state === 'check_failed' ? (
            <Button type="button" variant="outline" size="sm" aria-disabled={busy !== null} onClick={() => void queue.checkAgain(key)}>
              <RefreshCwIcon aria-hidden="true" />
              {t(busy === 'checking_again' ? 'checking_again' : 'check_again')}
              {of}
            </Button>
          ) : null}
          {!readOnly && state === 'not_uploaded' ? (
            <Button type="button" variant="outline" size="sm" aria-disabled={busy !== null} onClick={() => queue.retry(key)}>
              <RefreshCwIcon aria-hidden="true" />
              {t('retry')}
              {of}
            </Button>
          ) : null}
          {state === 'incomplete' && onChooseAgain ? (
            <Button type="button" variant="outline" size="sm" onClick={onChooseAgain}>
              <FilePlusIcon aria-hidden="true" />
              {t('choose_again')}
              {of}
            </Button>
          ) : null}
          {removable ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              aria-disabled={busy !== null}
              onClick={() => {
                // Nothing is lost by cancelling, or by clearing a file that was never attached.
                if (moving || state === 'refused') void queue.remove(key);
                else if (busy === null) onConfirming(true);
              }}
            >
              <XIcon aria-hidden="true" />
              {t(busy === 'removing' ? 'removing' : moving ? 'cancel' : state === 'refused' ? 'clear' : 'remove')}
              {of}
            </Button>
          ) : null}
        </div>
      )}
    </li>
  );
}
