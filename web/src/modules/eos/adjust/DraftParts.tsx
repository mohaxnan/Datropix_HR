import { PaperclipIcon, TriangleAlertIcon } from 'lucide-react';
import { type ReactNode, useEffect, useId, useRef, useState } from 'react';
import type { AttachmentsSummary } from '@/components/attachments';
import { AttachmentsDialog } from '@/components/attachments/AttachmentsDialog';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { usePick } from '@/modules/approvals/approvalsUi';
import type { Settlement, SettlementEntry, SettlementRemark } from '../eosTypes';
import { useEosTranslation } from '../useEosTranslation';
import { FILES_OF } from './adjustModel';

/** What the sections of a draft share: the settlement, whether it can be changed here, and where its changes go. */
export interface DraftSectionProps {
  settlement: Settlement;
  /** After a change what is worked out at reading is not known until it was read again. */
  rest?: 'known' | 'reading' | 'unread';
  editable: boolean;
  /** A dialog opens: what was said about the last one is over. */
  onOpen: () => void;
  onChange: (now: Settlement) => void;
  /** It was saved: what to say about it. */
  onDone: (now: Settlement, said: string) => void;
  /** Left in doubt: everything on the page is read anew. */
  onReload: () => void;
}

export interface DraftDialogProps {
  settlement: Settlement;
  onRead: (now: Settlement) => void;
  onDone: (now: Settlement) => void;
  /** `inDoubt`: it is not known whether the last try was saved. */
  onClose: (inDoubt: boolean) => void;
}

/** Why the last try of a dialog is not the end of it. */
export function SaveNotes({ unsure, refused }: { unsure: boolean; refused: string | null }) {
  const { t } = useEosTranslation();
  return (
    <div role="alert" className="flex flex-col gap-2 empty:hidden">
      {unsure ? <InlineMessage tone="warning">{t('adjust.unsure')}</InlineMessage> : null}
      {refused ? <InlineMessage tone="danger">{t(refused)}</InlineMessage> : null}
    </div>
  );
}

/** "By …, on …" under a record. */
export function MadeBy({ by, at }: { by: { full_name_ar: string; full_name_en: string } | null; at: string }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  const name = by ? pick(by.full_name_ar, by.full_name_en) : '';
  return <p className="text-xs text-muted-foreground">{t(name ? 'adjust.by' : 'adjust.byUnknown', { name, at: dates.instant(at) })}</p>;
}

export function Section({ title, hint, action, children }: { title: string; hint?: string; action?: ReactNode; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 print:hidden">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id={id} className="text-base font-semibold">
          {title}
        </h2>
        <div className="flex flex-wrap gap-2 empty:hidden">{action}</div>
      </div>
      {hint ? <p className="text-sm text-muted-foreground">{hint}</p> : null}
      {children}
    </section>
  );
}

type WithFiles = Pick<SettlementEntry | SettlementRemark, 'id' | 'file_count' | 'unusable_file_count'>;

/** Opens the files of a saved record. Nothing to show: no file, and none can be added. */
export function FilesButton({ record, editable, of, onOpen }: { record: WithFiles; editable: boolean; of: string; onOpen: () => void }) {
  const { t } = useEosTranslation();
  const { file_count: files, unusable_file_count: unusable } = record;
  if (files + unusable === 0 && !editable) return null;
  return (
    <Button type="button" variant="ghost" size="sm" className="max-sm:h-11" onClick={onOpen}>
      <PaperclipIcon aria-hidden="true" />
      {files > 0 ? t('adjust.files.count', { n: files }) : unusable > 0 ? null : t('adjust.files.add')}{' '}
      {unusable > 0 ? (
        <span className="inline-flex items-center gap-1 text-warning-fg">
          <TriangleAlertIcon aria-hidden="true" className="size-3.5 shrink-0" />
          {t('adjust.files.unusable', { n: unusable })}
        </span>
      ) : null}{' '}
      <span className="sr-only">{of}</span>
    </Button>
  );
}

export function FilesDialog({ kind, id, title, editable, onClose }: { kind: keyof typeof FILES_OF; id: string; title: string; editable: boolean; onClose: () => void }) {
  const { t } = useEosTranslation();
  return (
    <AttachmentsDialog
      ownerType={FILES_OF[kind]}
      ownerId={id}
      readOnly={!editable}
      title={title}
      description={`${t('adjust.files.audience')} ${t(editable ? 'adjust.files.hint' : 'adjust.files.readOnly')}`}
      field={t('adjust.files.field')}
      onClose={onClose}
    />
  );
}

const NO_FILES: AttachmentsSummary = { loaded: false, pending: 0, notUploaded: 0, attached: 0, checkFailed: 0 };

/**
 * A form that adds a record with files: the record is saved first, then its files go, and the form stays until they arrived.
 * `leave`: the record is there, `withFiles` when its counts have to be read again.
 */
export function useFilesAfterSave(leave: (now: Settlement, withFiles: boolean) => void) {
  const [files, setFiles] = useState(NO_FILES);
  const latest = useRef(NO_FILES);
  const [saved, setSaved] = useState<{ id: string | null; now: Settlement; files: number } | null>(null);
  const uploading = saved !== null && saved.id !== null && files.pending > 0;
  const arrived = saved !== null && files.loaded && files.pending === 0 && files.notUploaded === 0 && files.attached >= saved.files;
  const leaveNow = useRef(leave);
  useEffect(() => {
    leaveNow.current = leave;
  });
  useEffect(() => {
    if (arrived && saved) leaveNow.current(saved.now, true);
  }, [arrived, saved]);
  return {
    id: saved?.id ?? null,
    saved: saved !== null,
    uploading,
    /** The text under the form once the record is saved. */
    said: saved === null ? null : uploading || arrived ? 'adjust.files.savedUploading' : 'adjust.files.savedNotUploaded',
    onSummaryChange: (summary: AttachmentsSummary) => {
      latest.current = summary;
      setFiles(summary);
    },
    /** `id` null: it was saved, and somebody changed or deleted it since. Its files have nowhere to go, and the form says so. */
    finish: (now: Settlement, id: string | null) => {
      if (latest.current.pending === 0) leave(now, false);
      else setSaved({ id, now, files: latest.current.pending });
    },
    close: () => (saved ? leave(saved.now, true) : undefined),
  };
}
