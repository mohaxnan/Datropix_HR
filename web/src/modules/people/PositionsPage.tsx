import { BriefcaseIcon, PencilIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { PositionDialog } from './OrgDialogs';
import { peopleApi } from './peopleApi';
import type { Position } from './peopleTypes';
import { Ltr, NotSet, tdClasses, thClasses, useBilingual } from './peopleUi';
import { usePeopleTranslation } from './usePeopleTranslation';

/** `/people/positions` — job titles with their SSCO codes and active headcount; add / edit for writers. */
export function PositionsPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { pick, other, otherLang } = useBilingual();
  const { state, reload } = useApiLoad(() => peopleApi.listPositions(client), [client]);
  const [editing, setEditing] = useState<{ position: Position | null } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const mayWrite = can(PERMISSION.employeeWrite);

  const addButton =
    mayWrite && state.status === 'ready' ? (
      <Button onClick={() => setEditing({ position: null })}>
        <PlusIcon aria-hidden="true" />
        {t('orgForm.addPosition')}
      </Button>
    ) : null;

  return (
    <>
      <PageHeader title={t('positions.title')} subtitle={t('positions.subtitle')} actions={addButton} />
      <div role="status" aria-live="polite">
        {notice ? (
          <InlineMessage tone="success" className="mb-4">
            {notice}
          </InlineMessage>
        ) : null}
      </div>
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.items.length === 0 ? (
        <EmptyState icon={BriefcaseIcon} title={t('positions.emptyTitle')} description={t('positions.empty')} />
      ) : (
        <div
          className={cn('overflow-x-auto rounded-card border border-border', focusRingClasses)}
          role="region"
          aria-label={t('positions.caption')}
          tabIndex={0}
        >
          <table className="w-full text-sm">
            <caption className="sr-only">{t('positions.caption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{t('positions.col.title')}</th>
                <th scope="col" className={thClasses}>{t('positions.col.ssco')}</th>
                <th scope="col" className={thClasses}>{t('positions.col.count')}</th>
                {mayWrite ? (
                  <th scope="col" className={thClasses}>
                    <span className="sr-only">{t('docForm.actions')}</span>
                  </th>
                ) : null}
              </tr>
            </thead>
            <tbody>
              {state.data.items.map((position) => {
                const title = pick(position.title_ar, position.title_en);
                return (
                  <tr key={position.id} className="border-t border-border">
                    <th scope="row" className={thClasses}>
                      <span className="block">{title}</span>
                      <bdi lang={otherLang} className="block text-xs font-normal text-muted-foreground">
                        {other(position.title_ar, position.title_en)}
                      </bdi>
                    </th>
                    <td className={tdClasses}>{position.ssco_code ? <Ltr>{position.ssco_code}</Ltr> : <NotSet />}</td>
                    <td className={cn(tdClasses, 'tabular-nums')}>{position.active_employee_count}</td>
                    {mayWrite ? (
                      <td className={tdClasses}>
                        <Button variant="ghost" size="sm" onClick={() => setEditing({ position })}>
                          <PencilIcon aria-hidden="true" />
                          <span aria-hidden="true">{t('common.edit')}</span>
                          <span className="sr-only">{t('orgForm.editNamed', { name: title })}</span>
                        </Button>
                      </td>
                    ) : null}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
      {editing ? (
        <PositionDialog
          position={editing.position}
          onClose={() => setEditing(null)}
          onSaved={() => {
            setNotice(t(editing.position ? 'orgForm.positionUpdated' : 'orgForm.positionCreated'));
            setEditing(null);
            reload();
          }}
        />
      ) : null}
    </>
  );
}
