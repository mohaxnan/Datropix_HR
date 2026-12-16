import { LockIcon, PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { Fragment, type ReactNode, useEffect, useId, useRef, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import type { ApiFailure, LoadState } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';

/** A titled part of the file: what it is for, its action, and the result of the last one. */
export function FilePart({
  title,
  description,
  action,
  notice,
  children,
}: {
  title: string;
  description?: ReactNode;
  action?: ReactNode;
  notice?: string | null;
  children: ReactNode;
}) {
  const id = useId();
  const ref = useRef<HTMLElement>(null);
  // The button that opened a dialog may be gone after saving (the part is no longer empty): keep the place.
  useEffect(() => {
    if (notice && document.activeElement === document.body) ref.current?.focus({ preventScroll: true });
  }, [notice]);
  return (
    <section
      ref={ref}
      tabIndex={-1}
      aria-labelledby={id}
      className={cn('flex flex-col gap-3 rounded-card border border-border p-4', focusRingClasses)}
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-1">
          <h2 id={id} className="text-base font-semibold">
            {title}
          </h2>
          {description ? <p className="text-sm text-muted-foreground">{description}</p> : null}
        </div>
        {action}
      </div>
      <div role="status" aria-live="polite" className="empty:hidden">
        {notice ? <InlineMessage tone="success">{notice}</InlineMessage> : null}
      </div>
      {children}
    </section>
  );
}

/** `Example Institute, Saudi Arabia`: each part keeps its own direction, the empty ones are left out. */
export function JoinedParts({ parts }: { parts: ReadonlyArray<string | null | undefined> }) {
  const { locale } = useBilingual();
  return parts.filter(Boolean).map((part, index) => (
    <Fragment key={index}>
      {index > 0 ? (locale === 'ar' ? '، ' : ', ') : null}
      <bdi>{part}</bdi>
    </Fragment>
  ));
}

/** What is not filled in yet, said in words, with the one thing to do about it. */
export function MissingLine({ text, action }: { text: string; action?: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 rounded-input border border-dashed border-border px-4 py-3 text-sm">
      <span>{text}</span>
      {action}
    </div>
  );
}

export function AddButton({ label, onClick }: { label: string; onClick: () => void }) {
  return (
    <Button variant="outline" size="sm" onClick={onClick}>
      <PlusIcon aria-hidden="true" />
      {label}
    </Button>
  );
}

/** "Edit" and "Delete" of one line; `name` is read out with them. */
export function RowActions({ name, onEdit, onDelete }: { name: string; onEdit: () => void; onDelete?: () => void }) {
  const { t } = usePeopleTranslation();
  return (
    <div className="flex shrink-0 gap-1">
      <Button variant="ghost" size="sm" onClick={onEdit}>
        <PencilIcon aria-hidden="true" />
        {t('common.edit')} <span className="sr-only">{name}</span>
      </Button>
      {onDelete ? (
        <Button variant="ghost" size="sm" onClick={onDelete}>
          <Trash2Icon aria-hidden="true" />
          {t('docForm.delete')} <span className="sr-only">{name}</span>
        </Button>
      ) : null}
    </div>
  );
}

/** Said instead of an empty part: the data is closed to this user, it may well be there. */
export function ClosedPart() {
  const { t } = usePeopleTranslation();
  return (
    <p className="flex items-start gap-2 rounded-input bg-muted px-4 py-3 text-sm text-muted-foreground">
      <LockIcon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
      <span>{t('file.private.closed')}</span>
    </p>
  );
}

/** Nothing is asked from the server before the user opens the part: every opening is written to the audit log. */
export function PrivatePart({
  title,
  description,
  mayRead,
  children,
}: {
  title: string;
  description: string;
  mayRead: boolean;
  /** Rendered (and loaded) only after "Show". */
  children: () => ReactNode;
}) {
  const { t } = usePeopleTranslation();
  const [open, setOpen] = useState(false);
  if (mayRead && open) return children();
  return (
    <FilePart
      title={title}
      description={description}
      action={
        mayRead ? (
          <Button variant="outline" size="sm" onClick={() => setOpen(true)}>
            {t('file.private.show')} <span className="sr-only">{title}</span>
          </Button>
        ) : null
      }
    >
      {mayRead ? null : <ClosedPart />}
    </FilePart>
  );
}

/** Moves the focus to an opened part: the "Show" button that opened it is gone. */
export function OpenedPart({ label, children }: { label: string; children: ReactNode }) {
  const [focusOnce] = useState(() => (node: HTMLDivElement | null) => node?.focus({ preventScroll: true }));
  return (
    <div ref={focusOnce} tabIndex={-1} role="group" aria-label={label} className={cn('rounded-card', focusRingClasses)}>
      {children}
    </div>
  );
}

/** Loading and failure of one part; a 403 says "closed" like the missing right does. */
export function PartState<T>({
  state,
  reload,
  children,
}: {
  state: LoadState<T>;
  reload: () => void;
  children: (data: T) => ReactNode;
}) {
  if (state.status === 'loading') return <LoadingState lines={2} />;
  if (state.status === 'failed') return <PartFailure failure={state.failure} reload={reload} />;
  return children(state.data);
}

function PartFailure({ failure, reload }: { failure: ApiFailure; reload: () => void }) {
  return failure.kind === 'denied' ? <ClosedPart /> : <ApiFailureState failure={failure} onRetry={reload} headingLevel={3} />;
}
