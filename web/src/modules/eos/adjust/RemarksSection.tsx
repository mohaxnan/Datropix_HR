import { PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { Attachments } from '@/components/attachments';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { textareaClasses } from '@/modules/time/scheduleUi';
import { eosApi } from '../eosApi';
import type { Settlement, SettlementRemark } from '../eosTypes';
import { useEosTranslation } from '../useEosTranslation';
import { type DraftDialogProps, type DraftSectionProps, FilesButton, FilesDialog, MadeBy, SaveNotes, Section, useFilesAfterSave } from './DraftParts';
import { BODY_MAX, FILES_OF, MOST, added, bodyProblem, isRemark, remarksOf } from './adjustModel';
import { useDraftSave } from './useDraftSave';

type Open = { what: 'add' } | { what: 'edit' | 'delete' | 'files'; remark: SettlementRemark };

/** What whoever prepares the settlement writes for whoever reads it here. Not on the printed settlement. */
export function RemarksSection({ settlement: s, editable, onOpen, onChange, onDone, onReload }: DraftSectionProps) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const [open, setOpen] = useState<Open | null>(null);
  const remarks = remarksOf(s);
  if (!editable && remarks.length === 0 && open === null) return null;
  const show = (next: Open) => {
    onOpen();
    setOpen(next);
  };
  const dialog = {
    settlement: s,
    onRead: onChange,
    onClose: (inDoubt: boolean) => {
      setOpen(null);
      if (inDoubt) onReload();
    },
  };
  const done = (said: string) => (now: Settlement) => {
    setOpen(null);
    onDone(now, t(said));
  };
  const full = remarks.length >= MOST;

  return (
    <Section
      title={t('adjust.remarks.title')}
      hint={t('adjust.remarks.hint')}
      action={
        editable ? (
          <Button type="button" variant="outline" size="sm" className="max-sm:h-11" disabled={full} onClick={() => show({ what: 'add' })}>
            <PlusIcon aria-hidden="true" />
            {t('adjust.remarks.add')}
          </Button>
        ) : null
      }
    >
      {remarks.length === 0 ? <p className="text-sm text-muted-foreground">{t('adjust.remarks.none')}</p> : null}
      <ul className="divide-y divide-border text-sm">
        {remarks.map((remark, index) => {
          const of = t('adjust.remarks.nth', { n: index + 1 });
          return (
            <li key={remark.id} className="flex flex-col gap-1 py-2">
              <p className="break-words whitespace-pre-line">{remark.body}</p>
              <MadeBy by={remark.created_by} at={remark.created_at} />
              <div className="flex flex-wrap gap-1 empty:hidden">
                <FilesButton record={remark} editable={editable} of={of} onOpen={() => show({ what: 'files', remark })} />
                {editable ? (
                  <>
                    <Button type="button" variant="ghost" size="sm" className="max-sm:h-11" onClick={() => show({ what: 'edit', remark })}>
                      <PencilIcon aria-hidden="true" />
                      {t('adjust.edit')} <span className="sr-only">{of}</span>
                    </Button>
                    <Button type="button" variant="ghost" size="sm" className="max-sm:h-11" onClick={() => show({ what: 'delete', remark })}>
                      <Trash2Icon aria-hidden="true" />
                      {t('adjust.delete')} <span className="sr-only">{of}</span>
                    </Button>
                  </>
                ) : null}
              </div>
            </li>
          );
        })}
      </ul>
      {editable && full ? <p className="text-sm text-muted-foreground">{t('adjust.remarks.full', { n: MOST })}</p> : null}
      {open?.what === 'add' ? <AddRemarkDialog {...dialog} onDone={done('adjust.remarks.added')} /> : null}
      {open?.what === 'edit' ? <EditRemarkDialog {...dialog} remark={open.remark} onDone={done('adjust.remarks.changed')} /> : null}
      {open?.what === 'delete' ? <DeleteRemarkDialog {...dialog} remark={open.remark} onDone={done('adjust.remarks.deleted')} /> : null}
      {open?.what === 'files' ? (
        <FilesDialog
          kind="remark"
          id={open.remark.id}
          title={t('adjust.remarks.files')}
          editable={editable}
          onClose={() => {
            setOpen(null);
            if (editable) void callApi(() => eosApi.get(client, s.id)).then((now) => (now.ok ? onChange(now.data) : undefined));
          }}
        />
      ) : null}
    </Section>
  );
}

function BodyField({ value, error, onChange }: { value: string; error?: string; onChange: (value: string) => void }) {
  const { t } = useEosTranslation();
  return (
    <Field label={t('adjust.remarks.body')} hint={t('adjust.remarks.bodyHint', { max: BODY_MAX })} required error={error ? t(error) : undefined}>
      {(control) => <textarea {...control} name="body" rows={4} className={textareaClasses} value={value} onChange={(event) => onChange(event.target.value)} />}
    </Field>
  );
}

function AddRemarkDialog({ settlement, onRead, onDone, onClose }: DraftDialogProps) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const [before] = useState(() => remarksOf(settlement));
  const [text, setText] = useState('');
  const files = useFilesAfterSave((now, withFiles) => {
    if (!withFiles) return onDone(now);
    // The files came after the record: their number is read again.
    void callApi(() => eosApi.get(client, settlement.id)).then((fresh) => onDone(fresh.ok ? fresh.data : now));
  });
  const { saving, errors, setErrors, refused, failure, unsure, save } = useDraftSave({
    settlement,
    fields: ['body'] as const,
    onRead,
    onDone: (now) => files.finish(now, added(remarksOf(now), before, isRemark(text.trim()))?.id ?? null),
  });

  function submit() {
    const problem = bodyProblem(text);
    if (problem) {
      setErrors({ body: problem });
      return true;
    }
    const body = text.trim();
    return save((key) => eosApi.addRemark(client, settlement.id, { body, idempotency_key: key }), (now) => added(remarksOf(now), before, isRemark(body)) !== null);
  }

  return (
    <FormDialog
      title={t('adjust.remarks.add')}
      description={t('adjust.remarks.hint')}
      saving={saving || files.uploading}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={() => (files.saved ? files.close() : onClose(unsure))}
      onSubmit={submit}
      submitDisabled={refused !== null}
      hideSubmit={files.saved}
      dismissLabel={files.saved ? t('adjust.files.done') : undefined}
      submitLabel={unsure ? t('adjust.again') : t('adjust.save')}
    >
      <SaveNotes unsure={unsure} refused={refused} />
      <fieldset disabled={unsure || saving || files.saved} className="contents">
        <BodyField value={text} error={errors.body} onChange={setText} />
      </fieldset>
      <Attachments ownerType={FILES_OF.remark} ownerId={files.id} onSummaryChange={files.onSummaryChange} />
      {files.saved ? null : <p className="text-xs text-muted-foreground">{t('adjust.files.audience')}</p>}
      <div role="status">{files.said ? <InlineMessage tone={files.uploading ? 'success' : 'warning'}>{t(files.said)}</InlineMessage> : null}</div>
    </FormDialog>
  );
}

function EditRemarkDialog({ settlement, remark, onRead, onDone, onClose }: DraftDialogProps & { remark: SettlementRemark }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const [text, setText] = useState(remark.body);
  const { saving, errors, setErrors, refused, failure, unsure, save } = useDraftSave({ settlement, fields: ['body'] as const, onRead, onDone });

  function submit() {
    const problem = bodyProblem(text);
    if (problem) {
      setErrors({ body: problem });
      return true;
    }
    const body = text.trim();
    return save(
      () => eosApi.changeRemark(client, settlement.id, remark.id, { body, expected_version: remark.version }),
      (now) => remarksOf(now).some((one) => one.id === remark.id && one.version === remark.version + 1 && one.body === body),
    );
  }

  return (
    <FormDialog
      title={t('adjust.remarks.editTitle')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={() => onClose(unsure)}
      onSubmit={submit}
      submitDisabled={refused !== null}
      submitLabel={unsure ? t('adjust.again') : t('adjust.save')}
    >
      <SaveNotes unsure={unsure} refused={refused} />
      <fieldset disabled={unsure || saving} className="contents">
        <BodyField value={text} error={errors.body} onChange={setText} />
      </fieldset>
    </FormDialog>
  );
}

function DeleteRemarkDialog({ settlement, remark, onRead, onDone, onClose }: DraftDialogProps & { remark: SettlementRemark }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const { saving, refused, failure, unsure, save } = useDraftSave({ settlement, fields: [] as const, onRead, onDone });
  return (
    <FormDialog
      title={t('adjust.remarks.deleteTitle')}
      description={t('adjust.remarks.deleteHint')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={() => onClose(unsure)}
      onSubmit={() => save(() => eosApi.deleteRemark(client, settlement.id, remark.id, remark.version), (now) => !remarksOf(now).some(({ id }) => id === remark.id))}
      submitDisabled={refused !== null}
      submitLabel={unsure ? t('adjust.again') : t('adjust.deleteYes')}
      submitVariant="destructive"
    >
      <blockquote className="border-s-2 border-border ps-3 text-sm break-words whitespace-pre-line">{remark.body}</blockquote>
      <SaveNotes unsure={unsure} refused={refused} />
    </FormDialog>
  );
}
