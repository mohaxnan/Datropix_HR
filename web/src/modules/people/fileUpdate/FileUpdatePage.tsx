import { FileUpIcon, SearchCheckIcon } from 'lucide-react';
import { type ReactNode, useEffect, useId, useRef } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { DeniedState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { PEOPLE_PATHS } from '../paths';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { ExportStep } from './ExportStep';
import { FileUpdateResultView } from './FileUpdateResultView';
import { columnOfField } from './fileUpdateModel';
import { type FileUpdate, useFileUpdate } from './useFileUpdate';

/**
 * `/people/file-update` — many employee files completed from one Excel file (T-0151 S2): download the file with the
 * chosen columns → fill it in → check (old and new values, rejected rows; nothing saved) → save after a confirmation
 * → the rejected rows as a file. The file and its values stay in the memory of this page only.
 */
export function FileUpdatePage() {
  const { t } = usePeopleTranslation();
  const { can } = usePermissions();
  const allowed = can(PERMISSION.employeeRead) && (can(PERMISSION.employeeWrite) || can(PERMISSION.personalWrite));
  if (!allowed) {
    return (
      <>
        <PageHeader title={t('fileUpdate.title')} />
        <DeniedState />
      </>
    );
  }
  return <Flow />;
}

function Step({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex flex-col gap-4 rounded-card border border-border bg-card p-4">
      <h2 id={id} className="text-base font-semibold">
        {title}
      </h2>
      {children}
    </section>
  );
}

function Flow() {
  const { t } = usePeopleTranslation();
  const state = useFileUpdate();
  const { result, busy } = state;
  const resultRef = useRef<HTMLDivElement>(null);

  // The answer is read out and in view (after the dialog that asked for it gave the focus back).
  useEffect(() => {
    if (!result) return;
    const frame = requestAnimationFrame(() => resultRef.current?.focus());
    return () => cancelAnimationFrame(frame);
  }, [result]);

  const said = busy === 'check' ? 'checking' : busy === 'commit' ? 'saving' : busy === 'rejected' ? 'downloading' : state.downloaded ? 'rejectedDownloaded' : null;
  return (
    <>
      <Link href={PEOPLE_PATHS.employees} className="mb-3 inline-block text-sm text-primary underline-offset-4 hover:underline">
        {t('fileUpdate.back')}
      </Link>
      <PageHeader title={t('fileUpdate.title')} subtitle={t('fileUpdate.subtitle')} />
      <div className="flex max-w-4xl flex-col gap-4">
        <div className="flex flex-col gap-1 text-sm">
          <p className="text-muted-foreground">{t('fileUpdate.privacy')}</p>
          <p className="font-medium">{t('fileUpdate.deleteFiles')}</p>
        </div>
        <Step title={t('fileUpdate.step1')}>
          <ExportStep />
        </Step>
        <Step title={t('fileUpdate.step2')}>
          <ul className="list-disc space-y-1 ps-5 text-sm">
            <li>{t('fileUpdate.rule.empty')}</li>
            <li>
              {t('fileUpdate.rule.clear')} <kbd className="rounded-input border border-border bg-muted px-2 font-mono">-</kbd>
            </li>
            <li>{t('fileUpdate.rule.masked')}</li>
            <li>{t('fileUpdate.rule.stamp')}</li>
          </ul>
          <div className="flex flex-wrap items-center gap-2">
            <FilePicker state={state} />
            {state.file ? (
              <Button type="button" className="max-sm:h-11" disabled={!!busy} onClick={() => void state.check()}>
                <SearchCheckIcon aria-hidden="true" />
                {t(result || state.unsure ? 'fileUpdate.checkAgain' : 'fileUpdate.check')}
              </Button>
            ) : null}
          </div>
          {state.file ? (
            <p className="text-sm">
              {t('fileUpdate.chosen')} <bdi className="font-medium break-all">{state.file.name}</bdi>
            </p>
          ) : null}
          <Problem state={state} />
          {/* Always mounted, so that a screen reader hears the progress. */}
          <p role="status" className="text-sm text-muted-foreground empty:hidden">
            {said ? t(`fileUpdate.${said}`) : null}
          </p>
        </Step>
        {result ? (
          <div ref={resultRef} tabIndex={-1} className="outline-none">
            <Step title={t(result.committed ? 'fileUpdate.step3Saved' : 'fileUpdate.step3')}>
              <FileUpdateResultView key={String(result.committed)} state={state} result={result} />
            </Step>
          </div>
        ) : null}
      </div>
    </>
  );
}

/** A native file input under a button that stays a real button for the keyboard. */
function FilePicker({ state }: { state: FileUpdate }) {
  const { t } = usePeopleTranslation();
  const ref = useRef<HTMLInputElement>(null);
  const label = t(state.file ? 'fileUpdate.chooseOther' : 'fileUpdate.choose');
  return (
    <>
      <Button type="button" variant={state.file ? 'outline' : 'default'} className="max-sm:h-11" disabled={!!state.busy} onClick={() => ref.current?.click()}>
        <FileUpIcon aria-hidden="true" />
        {label}
      </Button>
      <input
        ref={ref}
        type="file"
        hidden
        aria-label={label}
        accept=".xlsx,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        onChange={(event) => {
          const picked = event.target.files?.[0];
          // The same file, corrected, can be chosen again.
          event.target.value = '';
          if (picked) void state.choose(picked);
        }}
      />
    </>
  );
}

/** Why the last step did not go through: the file as a whole, no answer, no right, or anything else. */
function Problem({ state: { refusal, failure, unsure } }: { state: FileUpdate }) {
  const { t } = usePeopleTranslation();
  if (refusal) {
    const named = (field: string) => {
      const column = columnOfField(field);
      return column ? t(`fileUpdate.column.${column}`) : t(`fileUpdate.fileColumn.${field}`, { defaultValue: field });
    };
    return (
      <InlineMessage tone="danger" role="alert">
        {t(`fileUpdate.file.${refusal.code}`, { columns: refusal.columns.map(named).join(t('fileUpdate.comma')) })}
      </InlineMessage>
    );
  }
  if (unsure) {
    return (
      <InlineMessage tone="warning" role="alert">
        {t(unsure === 'commit' ? 'fileUpdate.unsure' : 'fileUpdate.unsureCheck')}
      </InlineMessage>
    );
  }
  return failure ? <SaveFailureMessage failure={failure} denied={t('fileUpdate.denied')} /> : null;
}
