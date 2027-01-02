import { useState } from 'react';
import { MegaphoneIcon } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, isUnsure } from '@/lib/apiResult';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { PeoplePicker } from '../groups/groupUi';
import { type PayChangeTold, peopleApi } from '../peopleApi';
import { usePeopleTranslation } from '../usePeopleTranslation';

const MOST = 50;
const NOBODY: ReadonlyMap<string, string> = new Map();

/**
 * Tells chosen people that the pay of an employee changed (T-0280 S7, #1119). They learn the day, never the amount, the reason or the
 * paper; who may open those is said after it. Somebody is told once per change, so after a lost answer it can be sent again.
 */
export function TellPeople({ employeeId, eventId, of }: { employeeId: string; eventId: string; /** What changed and from which day. */ of: string }) {
  const { t } = usePeopleTranslation();
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button type="button" size="sm" variant="outline" className="self-start max-md:h-11" aria-haspopup="dialog" onClick={() => setOpen(true)}>
        <MegaphoneIcon aria-hidden="true" />
        {t('tell.open')} <span className="sr-only">({of})</span>
      </Button>
      {open ? <TellDialog employeeId={employeeId} eventId={eventId} of={of} onClose={() => setOpen(false)} /> : null}
    </>
  );
}

function TellDialog({ employeeId, eventId, of, onClose }: { employeeId: string; eventId: string; of: string; onClose: () => void }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const pick = usePick();
  const [ids, setIds] = useState<string[]>([]);
  const [missing, setMissing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [said, setSaid] = useState<'unsure' | 'own' | 'gone' | 'person' | null>(null);
  const [told, setTold] = useState<readonly PayChangeTold[] | null>(null);

  async function submit(): Promise<boolean> {
    if (ids.length === 0) {
      setMissing(true);
      return true;
    }
    setSaving(true);
    setFailure(null);
    setSaid(null);
    const outcome = await callApi(() => peopleApi.tellPayChange(client, employeeId, eventId, ids));
    setSaving(false);
    if (outcome.ok) {
      setTold(outcome.data.items);
      return false;
    }
    const { failure: failed } = outcome;
    const has = (field: string, code: string) => failed.details.some((one) => one.field === field && one.code === code);
    if (isUnsure(failed)) setSaid('unsure');
    else if (failed.code === 'NOT_FOUND') setSaid('gone');
    else if (has('employee_id', 'OWN_RECORD')) setSaid('own');
    else if (has('employee_ids', 'NOT_FOUND')) setSaid('person');
    else setFailure(failed);
    return false;
  }

  return (
    <FormDialog
      title={t('tell.title', { of })}
      description={told ? undefined : t('tell.about')}
      saving={saving}
      failure={failure}
      denied={t('tell.denied')}
      hasErrors={missing}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('tell.send')}
      hideSubmit={told !== null || said === 'gone' || said === 'own'}
      dismissLabel={told ? t('tell.close') : undefined}
    >
      {told ? (
        <ul aria-label={t('tell.result')} className="flex flex-col gap-2 text-sm" role="status">
          {told.map(({ employee, state, opens_paper }) => (
            <li key={employee.id} data-told={state} className="border-b border-border pb-2 last:border-0">
              <p className="font-semibold wrap-anywhere">{pick(employee.full_name_ar, employee.full_name_en)}</p>
              <p>{t(`tell.state.${state}`)}</p>
              {state === 'NO_USER' ? null : <p className="text-muted-foreground">{t(opens_paper ? 'tell.opens' : employee.id === employeeId ? 'tell.opensNotOwn' : 'tell.opensNot')}</p>}
            </li>
          ))}
        </ul>
      ) : (
        <>
          <InlineMessage>{t('tell.learn')}</InlineMessage>
          <PeoplePicker
            label={t('tell.people')}
            name="tell_people"
            ids={ids}
            known={NOBODY}
            max={MOST}
            error={missing ? t('tell.missing') : undefined}
            onChange={(next) => {
              setIds(next);
              setMissing(false);
            }}
          />
        </>
      )}
      {said ? (
        <InlineMessage tone="warning" role="alert">
          {t(`tell.refused.${said}`)}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
