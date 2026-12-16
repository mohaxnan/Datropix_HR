import { useState } from 'react';
import { useApiClient } from '@/lib/api';
import type { LoadState } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { nationalityName } from '../nationalities';
import { ExpiryBadge, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { MAX_QUALIFICATIONS, type Qualification, fileApi } from './fileApi';
import { AddButton, FilePart, MissingLine, PartState, RowActions } from './fileUi';
import { DeleteRecordDialog, QualificationDialog } from './recordDialogs';

/** Degrees, professional licences and courses. The page loads the list: the summary counts it too. */
export function QualificationsTab({
  employeeId,
  mayWrite,
  state,
  reload,
}: {
  employeeId: string;
  mayWrite: boolean;
  state: LoadState<{ items: Qualification[] }>;
  reload: () => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const { locale } = useBilingual();
  const [editing, setEditing] = useState<{ kind: 'add' } | { kind: 'edit' | 'delete'; record: Qualification } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const items = state.status === 'ready' ? state.data.items : [];
  const done = (message: string) => {
    setEditing(null);
    setNotice(message);
    reload();
  };
  const add = <AddButton label={t('file.qualification.add')} onClick={() => setEditing({ kind: 'add' })} />;
  return (
    <FilePart
      title={t('file.qualification.title')}
      description={t('file.qualification.about')}
      notice={notice}
      action={mayWrite && items.length > 0 && items.length < MAX_QUALIFICATIONS ? add : null}
    >
      <PartState state={state} reload={reload}>
        {() =>
          items.length === 0 ? (
            <MissingLine text={t('file.qualification.missing')} action={mayWrite ? add : null} />
          ) : (
            <ul className="flex flex-col divide-y divide-border">
              {items.map((item) => (
                <li key={item.id} className="flex flex-wrap items-start justify-between gap-2 py-3 first:pt-0 last:pb-0">
                  <div className="flex min-w-0 flex-col gap-1">
                    <span className="flex flex-wrap items-center gap-2 text-sm font-medium">
                      <bdi>{item.subject}</bdi>{' '}
                      <span className="font-normal text-muted-foreground">{t(`file.level.${item.level}`)}</span>
                      {item.expires_on ? <ExpiryBadge expiry={item.expires_on} today={today} /> : null}
                    </span>
                    <span className="text-sm text-muted-foreground">
                      {item.institution || item.country ? (
                        <bdi>
                          {[item.institution, item.country ? nationalityName(item.country, locale) : null]
                            .filter(Boolean)
                            .join(locale === 'ar' ? '، ' : ', ')}
                        </bdi>
                      ) : (
                        t('file.qualification.noInstitution')
                      )}
                    </span>
                    <span className="flex flex-wrap gap-x-4 text-xs text-muted-foreground">
                      <span>
                        {item.obtained_on
                          ? t('file.qualification.obtainedOn', { date: dates.civil(item.obtained_on) })
                          : t('file.qualification.noDate')}
                      </span>
                      {item.expires_on ? <span>{t('file.qualification.expiresOn', { date: dates.civil(item.expires_on) })}</span> : null}
                    </span>
                  </div>
                  {mayWrite ? (
                    <RowActions
                      name={item.subject}
                      onEdit={() => setEditing({ kind: 'edit', record: item })}
                      onDelete={() => setEditing({ kind: 'delete', record: item })}
                    />
                  ) : null}
                </li>
              ))}
            </ul>
          )
        }
      </PartState>
      {editing?.kind === 'delete' ? (
        <DeleteRecordDialog
          title={t('file.deleteTitle', { name: editing.record.subject })}
          description={t('file.qualification.deleteDescription')}
          remove={() => fileApi.deleteQualification(client, employeeId, editing.record.id)}
          onClose={() => setEditing(null)}
          onDeleted={() => done(t('file.deleted'))}
        />
      ) : editing ? (
        <QualificationDialog
          employeeId={employeeId}
          record={editing.kind === 'edit' ? editing.record : null}
          onClose={() => setEditing(null)}
          onSaved={() => done(t('file.saved'))}
        />
      ) : null}
    </FilePart>
  );
}
