import { Attachments } from '@/components/attachments';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useBilingual } from '@/modules/people/peopleUi';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import { HIRE_PAPER_OWNER_TYPE, prehireApi } from './prehireApi';

/**
 * The papers an employee brought with his pre-hire file (T-0264 S2), on his documents tab: moved there when HR
 * published his file. Opened only (nothing is added to them). Nothing is shown when he brought none.
 */
export function HirePapers({ employeeId }: { employeeId: string }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => prehireApi.hirePapers(client, employeeId), [client, employeeId]);
  if (state.status === 'loading') return <LoadingState lines={1} />;
  if (state.status === 'failed') {
    // Somebody who may not read them, or an employee the server does not know (the page says so), sees nothing here.
    if (state.failure.kind === 'denied' || state.failure.code === 'NOT_FOUND') return null;
    return (
      <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center gap-3">
        <span className="flex-1">{t('prehire.hirePapers.failed')}</span>
        <Button type="button" size="sm" variant="outline" onClick={reload}>
          {t('prehire.panel.retry')}
        </Button>
      </InlineMessage>
    );
  }
  if (state.data.items.length === 0) return null;
  return (
    <section aria-labelledby={`hire-papers-${employeeId}`} className="flex flex-col gap-3">
      <div>
        <h2 id={`hire-papers-${employeeId}`} className="text-base font-semibold">
          {t('prehire.hirePapers.title')}
        </h2>
        <p className="text-sm text-muted-foreground">{t('prehire.hirePapers.text')}</p>
      </div>
      {state.data.items.map((paper) => (
        <Attachments key={paper.id} ownerType={HIRE_PAPER_OWNER_TYPE} ownerId={paper.id} title={pick(paper.name_ar, paper.name_en)} readOnly mayCheckAgain={false} />
      ))}
    </section>
  );
}
