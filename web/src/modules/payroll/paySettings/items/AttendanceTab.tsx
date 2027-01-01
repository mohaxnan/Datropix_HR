import { type ReactNode, useEffect, useState } from 'react';
import { navigate, useLocationSearch } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { AttendanceItemPage } from './AttendanceItemPage';
import { AttendanceAdditions, AttendanceDeductions } from './AttendanceItems';
import { useSettableGroups } from './ItemValueFields';
import type { Said } from './ItemsCard';
import { VariableTab } from './VariableTab';
import { type AttendanceKind, attendanceKind, groupItemsHref, isAttendanceItem } from './itemPaths';

/**
 * The additions or the deductions: those attendance works out, for the company or the pay group of `&group=`, and those somebody
 * enters by hand. `&item=` opens the form of one in their place. A group wins over the company for what is set for it.
 */
export function AttendanceTab({ kind, head, first, last }: { kind: AttendanceKind; head: ReactNode; /** Cards before and after the lists. */ first?: ReactNode; last?: ReactNode }) {
  const { t } = usePayrollTranslation();
  const groups = useSettableGroups();
  const asked = new URLSearchParams(useLocationSearch());
  const inAddress = asked.get('group');
  const item = asked.get('item');
  // The forms of the other items have no group in their address: the one chosen here stays for the way back.
  const [chosen, setChosen] = useState(inAddress ?? '');
  if (inAddress !== null && inAddress !== chosen) setChosen(inAddress);
  const [said, setSaid] = useState<Said | null>(null);
  const [left, setLeft] = useState<string | null>(null);
  const opened = isAttendanceItem(item) && attendanceKind(item) === kind ? item : null;
  useEffect(() => {
    if (!item) return;
    setSaid(null);
    setLeft(opened);
  }, [item, opened]);

  // An address may name a group that was deleted or stopped since: it is said, and the address is that of the company again.
  const known = !groups.loading && !groups.failed;
  const settable = groups.groups.some(({ id }) => id === inAddress);
  const inUse = inAddress !== null && groups.inUse(inAddress);
  useEffect(() => {
    if (!inAddress || !known || settable) return;
    setLeft(null);
    setChosen('');
    if (!inUse) setSaid((now) => now ?? { tone: 'warning', text: t('paySettings.items.amount.notHere') });
    navigate(groupItemsHref(kind, ''), { replace: true });
  }, [inAddress, known, settable, inUse, kind, t]);

  // A form opened straight from its address may come before the groups, and says itself when the group is not there.
  if (opened) return <AttendanceItemPage key={`${opened} ${inAddress ?? ''}`} code={opened} group={inAddress ?? ''} groups={groups} onSaid={setSaid} />;

  const group = groups.loading || groups.groups.some(({ id }) => id === chosen) ? chosen : '';
  function choose(id: string) {
    setSaid(null);
    setLeft(null);
    setChosen(id);
    navigate(groupItemsHref(kind, id), { replace: true });
  }

  const scope = groups.failed ? (
    <InlineMessage tone="warning">
      <p>{t('paySettings.items.value.groupsFailed')}</p>
      <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={groups.reload}>
        {t('landing.retry')}
      </Button>
    </InlineMessage>
  ) : groups.groups.length > 0 ? (
    <div className="max-w-md">
      <Field label={t('paySettings.items.amount.group')} hint={t('paySettings.items.amount.groupHint')}>
        {(control) => (
          <Select {...control} className="max-md:h-11" value={group} onChange={({ target }) => choose(target.value)}>
            <option value="">{t('paySettings.items.value.wholeCompany')}</option>
            {groups.groups.map(({ id }) => (
              <option key={id} value={id}>
                {groups.nameOf(id)}
              </option>
            ))}
          </Select>
        )}
      </Field>
    </div>
  ) : groups.loading ? (
    <p role="status" className="text-sm text-muted-foreground">
      {t('paySettings.items.amount.groupsLoading')}
    </p>
  ) : undefined;

  const FromAttendance = kind === 'ADDITION' ? AttendanceAdditions : AttendanceDeductions;
  return (
    <VariableTab
      kind={kind}
      head={head}
      scope={scope}
      group={group ? { id: group, name: groups.nameOf(group) ?? '' } : undefined}
      onGroupGone={groups.reload}
      before={
        <>
          {first}
          <FromAttendance group={group} groupName={groups.nameOf(group) ?? ''} said={said} onSaid={setSaid} returnTo={left} onGone={groups.reload} />
        </>
      }
      after={last}
    />
  );
}
