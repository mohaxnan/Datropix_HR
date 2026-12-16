import { FileTextIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FilterTabs, FormDialog, LoadMore, Ltr, Notice } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { ForChosenEmployee } from '@/modules/people/ForChosenEmployee';
import { useEmployeeDirectory, useMyEmployee } from '@/modules/time/timeUi';
import { lettersApi } from './lettersApi';
import { DownloadButton, LettersTable, useLetterDownload } from './lettersUi';
import { LETTER_STATUSES, type Letter, type LetterStatus } from './lettersTypes';
import { LETTERS_PATHS } from './paths';
import { RequestLetterDialog } from './RequestLetterDialog';
import { useLettersTranslation } from './useLettersTranslation';

type Filter = 'ALL' | LetterStatus;
const FILTERS: Filter[] = ['ALL', ...LETTER_STATUSES];

/** `/letters/mine` — the signed-in employee's letters, their status and the PDF, + "Request a letter". */
export function MyLettersPage() {
  const { t } = useLettersTranslation();
  const me = useMyEmployee();
  if (me.state.status === 'loading') return <LoadingState lines={5} />;
  if (me.state.status === 'failed') return <ApiFailureState failure={me.state.failure} onRetry={me.reload} />;
  const employeeId = me.state.data.employee_id;
  if (!employeeId) {
    return (
      <>
        <PageHeader title={t('mine.title')} subtitle={t('mine.subtitle')} />
        <InlineMessage tone="info">{t('mine.notLinked')}</InlineMessage>
      </>
    );
  }
  return <MyLetters employeeId={employeeId} />;
}

function MyLetters({ employeeId }: { employeeId: string }) {
  const { t } = useLettersTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const list = usePaged((cursor) => lettersApi.list(client, { employee_id: employeeId, cursor }), [client, employeeId]);
  const downloads = useLetterDownload();
  const [requesting, setRequesting] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const mayRequest = permissions.can(PERMISSION.lettersRequest);
  const requestButton = (variant: 'default' | 'outline') =>
    mayRequest ? (
      <Button type="button" variant={variant} onClick={() => setRequesting(true)}>
        <PlusIcon aria-hidden="true" />
        {t('mine.request')}
      </Button>
    ) : null;

  function created(letter: Letter) {
    setRequesting(false);
    list.update((items) => [letter, ...items.filter((item) => item.id !== letter.id)]);
    setNotice(t('mine.sent', { reference: letter.reference }));
  }

  return (
    <>
      <PageHeader title={t('mine.title')} subtitle={t('mine.subtitle')} actions={requestButton('default')} />
      <Notice text={notice} />
      {list.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={FileTextIcon} title={t('mine.emptyTitle')} description={t('mine.empty')} action={requestButton('outline') ?? undefined} />
      ) : (
        <>
          <LettersTable
            letters={list.items}
            caption={t('mine.caption')}
            failureFor={(letter) => (downloads.failed?.id === letter.id ? downloads.failed.failure : null)}
            actions={(letter) => (
              <DownloadButton letter={letter} busy={downloads.busy === letter.id} onClick={() => void downloads.download(letter)} />
            )}
          />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {requesting ? <RequestLetterDialog onBehalf={false} onClose={() => setRequesting(false)} onCreated={created} /> : null}
    </>
  );
}

/** `/letters/manage` — every letter of the company (HR): filter by status, download, revoke, file for an employee. */
export function LettersPage() {
  const { t } = useLettersTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const directory = useEmployeeDirectory();
  const [filter, setFilter] = useState<Filter>('ALL');
  const list = usePaged((cursor) => lettersApi.list(client, { status: filter === 'ALL' ? undefined : filter, cursor }), [client, filter]);
  const downloads = useLetterDownload();
  const [requesting, setRequesting] = useState(false);
  const [revoking, setRevoking] = useState<Letter | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const mayFile = permissions.can(PERMISSION.lettersRequestOnBehalf);
  const mayRevoke = permissions.can(PERMISSION.lettersRevoke);

  function replace(letter: Letter) {
    list.update((items) => items.map((item) => (item.id === letter.id ? letter : item)));
  }

  function filed(letter: Letter) {
    setRequesting(false);
    if (filter === 'ALL' || filter === 'PENDING') list.update((items) => [letter, ...items]);
    setNotice(t('manage.filed', { reference: letter.reference }));
  }

  return (
    <>
      <PageHeader
        title={t('manage.title')}
        subtitle={t('manage.subtitle')}
        actions={
          mayFile ? (
            <Button type="button" onClick={() => setRequesting(true)}>
              <PlusIcon aria-hidden="true" />
              {t('manage.new')}
            </Button>
          ) : null
        }
      />
      <Notice text={notice} />
      <ForChosenEmployee path={LETTERS_PATHS.manage} allowed={mayFile}>
        {(employee, clear) => (
          <RequestLetterDialog
            onBehalf
            employee={employee}
            onClose={clear}
            onCreated={(letter) => {
              clear();
              filed(letter);
            }}
          />
        )}
      </ForChosenEmployee>
      <FilterTabs
        label={t('manage.filter')}
        tabs={FILTERS.map((key) => ({ key, label: key === 'ALL' ? t('manage.all') : t(`status.${key}`) }))}
        value={filter}
        onChange={setFilter}
      />
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={FileTextIcon} title={filter === 'ALL' ? t('manage.emptyTitle') : t('manage.emptyFiltered')} description={t('manage.empty')} />
      ) : (
        <>
          <LettersTable
            letters={list.items}
            caption={t('manage.caption')}
            employee={(letter) => {
              const person = directory.byId.get(letter.employee_id);
              return (
                <>
                  {directory.name(letter.employee_id) || t('common.unknownEmployee')}
                  {person ? (
                    <span className="block text-xs text-muted-foreground">
                      <Ltr>{person.employee_code}</Ltr>
                    </span>
                  ) : null}
                </>
              );
            }}
            failureFor={(letter) => (downloads.failed?.id === letter.id ? downloads.failed.failure : null)}
            actions={(letter) => (
              <>
                <DownloadButton letter={letter} busy={downloads.busy === letter.id} onClick={() => void downloads.download(letter)} />
                {mayRevoke && letter.status === 'ISSUED' ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    aria-label={`${t('action.revoke')} ${letter.reference}`}
                    onClick={() => setRevoking(letter)}
                  >
                    {t('action.revoke')}
                  </Button>
                ) : null}
              </>
            )}
          />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {requesting ? (
        <RequestLetterDialog
          onBehalf
          onClose={() => setRequesting(false)}
          onCreated={filed}
        />
      ) : null}
      {revoking ? (
        <RevokeDialog
          letter={revoking}
          onClose={() => setRevoking(null)}
          onRevoked={(letter) => {
            setRevoking(null);
            replace(letter);
            setNotice(t('revoke.done', { reference: letter.reference }));
          }}
        />
      ) : null}
    </>
  );
}

/** Revoke an issued letter: the public check answers "not valid" from now on. */
function RevokeDialog({ letter, onClose, onRevoked }: { letter: Letter; onClose: () => void; onRevoked: (letter: Letter) => void }) {
  const { t } = useLettersTranslation();
  const client = useApiClient();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => lettersApi.revoke(client, letter.id));
    setSaving(false);
    if (outcome.ok) onRevoked(outcome.data);
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('revoke.title')}
      description={t('revoke.hint', { reference: letter.reference })}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('revoke.submit')}
      submitVariant="destructive"
    />
  );
}
