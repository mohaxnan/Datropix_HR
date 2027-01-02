import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { payGroupsApi } from './payGroupsApi';
import type { PayGroup } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';

interface GroupCutoff {
  group: PayGroup;
  day: number | null;
}

/**
 * Before somebody moves between groups whose attendance months end on other days: the cut-off day of each (T-0288). No day
 * of his is counted twice or lost, the server sees to it; what changes is the length of his first month.
 */
export function MoveCutoffs({ groups }: { groups: readonly PayGroup[] }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const groupName = useGroupName();
  const { state } = useApiLoad<GroupCutoff[]>(async () => {
    const answers = await Promise.all(groups.map((group) => payGroupsApi.settings(client, group.id)));
    const failed = answers.find((answer) => !answer.data);
    // Nothing is said of a day that could not be read; the move itself does not depend on it.
    if (failed) return { ...failed, data: undefined } as ClientResult<GroupCutoff[]>;
    return { response: answers[0]?.response ?? new Response(), data: answers.map((answer, index) => ({ group: groups[index]!, day: answer.data!.cutoff_day ?? null })) };
  }, [client, groups.map(({ id }) => id).join()]);
  if (state.status !== 'ready' || new Set(state.data.map(({ day }) => day)).size < 2) return null;
  return (
    <InlineMessage tone="info">
      <p className="font-semibold">{t('paySettings.cutoff.move.title')}</p>
      <ul className="my-1 list-disc ps-5">
        {state.data.map(({ group, day }) => (
          <li key={group.id}>
            <bdi>{groupName(group)}</bdi>: {day === null ? t('paySettings.cutoff.none') : t('paySettings.payDay.monthly', { n: day })}
          </li>
        ))}
      </ul>
      <p>{t('paySettings.cutoff.move.text')}</p>
    </InlineMessage>
  );
}
