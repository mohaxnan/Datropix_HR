import { type FormEvent, type RefObject, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { CheckboxField } from '@/modules/approvals/approvalsUi';
import { peopleApi } from '../peopleApi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { type EmployeeView, type ListScreen, VIEW_NAME_MAX, type ViewProblem, viewInput, viewProblem } from './viewModel';

const FIELD_PROBLEMS: readonly ViewProblem[] = ['name', 'nameTaken'];

/**
 * "Save as a new view" (the screen as it is now) and "Rename" (the stored view with another name).
 * Every refusal of the States table of W3 lands here; the typed name is kept.
 */
export function ViewNameDialog({
  mode,
  view,
  screen,
  mayShare,
  onDone,
  returnFocus,
}: {
  mode: 'new' | 'rename';
  view: EmployeeView | null;
  screen: ListScreen;
  mayShare: boolean;
  onDone: (saved: EmployeeView | null) => void;
  returnFocus: RefObject<HTMLElement | null>;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const [name, setName] = useState(view?.name ?? '');
  const [share, setShare] = useState(false);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState<{ problem: ViewProblem | null; failure: ApiFailure } | null>(null);
  const typedWrong = name.trim().length > VIEW_NAME_MAX;

  async function save(event?: FormEvent, sharing = share) {
    event?.preventDefault();
    if (busy) return;
    if (!name.trim() || typedWrong) {
      setRefused({ problem: 'name', failure: { kind: 'error', code: 'VALIDATION_FAILED', requestId: null, details: [] } });
      return;
    }
    setBusy(true);
    setRefused(null);
    const outcome = await callApi(() =>
      mode === 'rename' && view
        ? peopleApi.updateEmployeeView(client, view.id, { name: name.trim(), shared: view.shared, columns: view.columns, filters: view.filters, sort: view.sort }, view.version)
        : peopleApi.createEmployeeView(client, viewInput(name, sharing, screen)),
    );
    setBusy(false);
    if (outcome.ok) {
      onDone(outcome.data);
      return;
    }
    const problem = viewProblem(outcome.failure, mode === 'new' && sharing, mode === 'rename');
    if (problem === 'shareRefused') setShare(false);
    setRefused({ problem, failure: outcome.failure });
  }

  const problem = refused?.problem ?? null;
  const fieldError = problem && FIELD_PROBLEMS.includes(problem) ? t(`list.views.error.${problem}`) : typedWrong ? t('list.views.error.name') : undefined;
  return (
    <Dialog open onOpenChange={(open) => (open ? null : onDone(null))}>
      <DialogContent
        closeLabel={t('nav.close', { ns: 'common' })}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          returnFocus.current?.focus();
        }}
      >
        <DialogTitle>{mode === 'rename' && view ? t('list.views.renameTitle', { name: view.name }) : t('list.views.dialogTitle')}</DialogTitle>
        {mode === 'new' ? <DialogDescription>{t('list.views.whatIsSaved')}</DialogDescription> : <DialogDescription className="sr-only">{t('list.views.name')}</DialogDescription>}
        <form onSubmit={(event) => void save(event)} className="flex flex-col gap-4">
          <Field label={t('list.views.name')} error={fieldError} required>
            {(control) => <Input {...control} maxLength={VIEW_NAME_MAX + 20} value={name} onChange={({ target }) => setName(target.value)} />}
          </Field>
          {mode === 'new' && mayShare ? (
            <div>
              <CheckboxField name="view-shared" label={t('list.views.shareBox')} checked={share} onChange={setShare} />
              <p className="text-xs text-muted-foreground">{t('list.views.shareHint')}</p>
            </div>
          ) : null}
          {problem === 'shareRefused' ? (
            <InlineMessage tone="warning" role="alert" className="flex flex-col items-start gap-2">
              <p>{t('list.views.error.shareRefused')}</p>
              <Button type="button" variant="outline" size="sm" onClick={() => void save(undefined, false)}>
                {t('list.views.saveMineOnly')}
              </Button>
            </InlineMessage>
          ) : problem && !FIELD_PROBLEMS.includes(problem) ? (
            <InlineMessage tone="warning" role="alert">
              {t(problem === 'gone' ? 'list.views.gone' : `list.views.error.${problem}`)}
            </InlineMessage>
          ) : refused && !problem ? (
            <SaveFailureMessage failure={refused.failure} />
          ) : null}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => onDone(null)}>
              {t('common.cancel')}
            </Button>
            <Button type="submit" aria-disabled={busy}>
              {busy ? t('common.saving') : t(mode === 'rename' ? 'list.views.renameAction' : 'list.views.saveAction')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** Delete one of the reader's own views after a confirmation; the version he saw goes with it. */
export function DeleteViewDialog({
  view,
  onDone,
  returnFocus,
}: {
  view: EmployeeView;
  onDone: (deleted: boolean, failure?: ApiFailure) => void;
  returnFocus: RefObject<HTMLElement | null>;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const [busy, setBusy] = useState(false);
  async function remove() {
    if (busy) return;
    setBusy(true);
    const outcome = await callApi(() => peopleApi.deleteEmployeeView(client, view.id, view.version));
    setBusy(false);
    onDone(outcome.ok, outcome.ok ? undefined : outcome.failure);
  }
  return (
    <Dialog open onOpenChange={(open) => (open ? null : onDone(false))}>
      <DialogContent
        closeLabel={t('nav.close', { ns: 'common' })}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          returnFocus.current?.focus();
        }}
      >
        <DialogTitle>{t('list.views.deleteTitle', { name: view.name })}</DialogTitle>
        <DialogDescription>{t('list.views.deleteBody')}</DialogDescription>
        <DialogFooter>
          <Button type="button" variant="outline" onClick={() => onDone(false)}>
            {t('common.cancel')}
          </Button>
          <Button type="button" variant="destructive" aria-disabled={busy} onClick={() => void remove()}>
            {t('list.views.deleteConfirm')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
