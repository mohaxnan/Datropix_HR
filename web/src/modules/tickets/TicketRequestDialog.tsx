import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, isUnsure, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { FormDialog, useMyMembershipId, usePick } from '@/modules/approvals/approvalsUi';
import type { DirectoryEmployee } from '@/modules/people/employeeDirectory';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import { Facts, PolicyLink, Sar, usePaidBefore } from './TicketParts';
import { type TicketErrors, type TicketField, blockedBy, isSame, readRefusal } from './ticketModel';
import type { Ticket, TicketForm, TicketInput } from './ticketTypes';
import { ticketsApi } from './ticketsApi';
import { useTicketsTranslation } from './useTicketsTranslation';

const NOTHING: ClientResult<null> = { data: null, response: new Response() };

/**
 * Ask for the flight tickets of a year (T-0297): his own, and those of the family members his policy and his file allow. The year, the
 * most family members and what one ticket costs are the server's answer. `onBehalf`: for somebody else, `employee` when he was chosen
 * before.
 */
export function TicketRequestDialog({
  onBehalf,
  ownId,
  employee,
  onClose,
  onDoubt,
  onSubmitted,
}: {
  onBehalf: boolean;
  /** The reader himself, for his own tickets. */
  ownId?: string;
  employee?: Pick<DirectoryEmployee, 'id' | 'full_name_ar' | 'full_name_en'>;
  onClose: () => void;
  /** It is closed without knowing whether the request is there: the list is read again. */
  onDoubt: () => void;
  onSubmitted: (ticket: Ticket) => void;
}) {
  const { t } = useTicketsTranslation();
  const client = useApiClient();
  const me = useMyMembershipId();
  const pick = usePick();
  const [chosen, setChosen] = useState(employee?.id ?? '');
  /** As typed; until then the most he may ask for. */
  const [family, setFamily] = useState<number | null>(null);
  const [errors, setErrors] = useState<TicketErrors>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [doubt, setDoubt] = useState(false);
  const [saving, setSaving] = useState(false);
  const askedFor = onBehalf ? chosen : undefined;
  const ready = !onBehalf || chosen !== '';
  const load = useApiLoad<TicketForm | null>(() => (ready ? ticketsApi.form(client, askedFor) : Promise.resolve(NOTHING)), [client, ready, askedFor]);
  // For one render after another employee was chosen the hook still holds the form of the one before.
  const form = load.state.status === 'ready' && (!onBehalf || load.state.data?.employee.id === chosen) ? load.state.data : null;
  const blocked = form && blockedBy(form);
  const most = form?.max_family_members ?? 0;
  const members = Math.min(family ?? most, most);

  async function submit(): Promise<boolean> {
    setFailure(null);
    setErrors(ready ? {} : { employee_id: 'form.required' });
    if (!ready) return true;
    if (!form || blocked) return false;
    const input: TicketInput = { ...(askedFor ? { employee_id: askedFor } : {}), year: form.year, family_members: members };
    setSaving(true);
    const outcome = await callApi(() => ticketsApi.submit(client, input));
    // No answer, or "there is one for this year already" after such a try: the list tells whether it is that one.
    const unsure = !outcome.ok && isUnsure(outcome.failure);
    const taken = !outcome.ok && outcome.failure.details.some(({ code }) => code === 'ONE_A_YEAR');
    const who = askedFor ?? ownId;
    const there = who && (unsure || (doubt && taken)) ? await callApi(() => ticketsApi.list(client, { employee_id: who })) : null;
    setSaving(false);
    const sent = outcome.ok ? outcome.data : there?.ok ? there.data.items.find((ticket) => isSame(ticket, input, me)) : undefined;
    if (sent) {
      onSubmitted(sent);
      return false;
    }
    if (outcome.ok) return false;
    setDoubt(unsure && !there?.ok);
    const refused = readRefusal(outcome.failure.details);
    setErrors(refused);
    if (Object.keys(refused).length > 0) {
      // Something is not as it was when the form opened: it is read again.
      load.reload();
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  const error = (field: TicketField) => (errors[field] ? t(errors[field]) : undefined);
  const name = employee ? pick(employee.full_name_ar, employee.full_name_en) : null;
  const asksWho = onBehalf && !employee;
  /** What has no field of its own; once the form itself says why nothing can be asked for, that is enough. */
  const general = blocked ? [] : [asksWho ? undefined : error('employee_id'), error('year'), most === 0 ? error('family_members') : undefined].filter(Boolean);

  return (
    <FormDialog
      title={name ? t('form.titleFor', { name }) : t(onBehalf ? 'form.titleOther' : 'form.title')}
      description={t('form.about')}
      saving={saving}
      failure={doubt ? null : failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={() => {
        if (doubt) onDoubt();
        onClose();
      }}
      onSubmit={submit}
      submitLabel={t('form.submit')}
      submitDisabled={ready && (!form || blocked !== null)}
      stickyActions
    >
      {doubt ? (
        <InlineMessage tone="warning" role="alert">
          {t('form.doubt')}
        </InlineMessage>
      ) : null}
      {asksWho ? (
        <EmployeeField
          value={chosen}
          error={blocked ? undefined : error('employee_id')}
          onChange={(id) => {
            setChosen(id);
            setFamily(null);
            setErrors({});
            setFailure(null);
            setDoubt(false);
          }}
        />
      ) : null}
      {general.map((text) => (
        <InlineMessage key={text} tone="danger" role="alert">
          {text}
        </InlineMessage>
      ))}
      {ready && load.state.status === 'loading' ? <p className="text-sm text-muted-foreground">{t('form.reading')}</p> : null}
      {ready && load.state.status === 'failed' ? (
        <InlineMessage tone="warning" role="alert">
          <p>{t(load.state.failure.kind === 'denied' ? 'form.denied' : 'form.readFailed')}</p>
          {load.state.failure.kind === 'denied' ? null : (
            <Button type="button" size="sm" variant="outline" className="mt-2 text-foreground" onClick={load.reload}>
              {t('retry')}
            </Button>
          )}
        </InlineMessage>
      ) : null}
      {form && blocked ? (
        <InlineMessage tone="warning" role="alert">
          {t(`form.blocked.${blocked}${onBehalf ? 'Other' : ''}`, { year: form.year })} {onBehalf && (blocked === 'NO_TICKET_POLICY' || blocked === 'TICKET_BY_CONTRACT_OPEN') ? <PolicyLink /> : null}
        </InlineMessage>
      ) : null}
      {form && !blocked ? (
        <>
          <FormFacts form={form} />
          {most > 0 ? (
            <Field label={t('form.family')} required hint={t(onBehalf ? 'form.familyHintOther' : 'form.familyHint', { max: most })} error={error('family_members')}>
              {(control) => (
                <Select
                  {...control}
                  name="family_members"
                  value={String(members)}
                  onChange={(event) => {
                    setFamily(Number(event.target.value));
                    setErrors((before) => ({ ...before, family_members: undefined }));
                  }}
                >
                  {Array.from({ length: most + 1 }, (_, n) => (
                    <option key={n} value={n}>
                      {n === 0 ? t('form.noFamily') : n}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          ) : (
            <p className="text-sm text-muted-foreground">{t(onBehalf ? 'form.onlyOther' : 'form.only')}</p>
          )}
          <p className="text-sm" role="status">
            {t('form.total', { n: members + 1 })}
          </p>
          {form.problem === 'NO_TICKET_COST' ? (
            <InlineMessage tone="warning" role="status">
              {t('form.noCost')} <PolicyLink />
            </InlineMessage>
          ) : null}
        </>
      ) : null}
    </FormDialog>
  );
}

/** For which year, since when he works here, and, for who may see it, whether a locked run has a ticket for this year and what one costs. */
function FormFacts({ form }: { form: TicketForm }) {
  const { t } = useTicketsTranslation();
  const dates = useDateFormatters();
  const paid = usePaidBefore();
  return (
    <div className="rounded-card border border-border bg-muted px-4 py-3 text-sm">
      <Facts
        items={[
          { label: t('col.year'), value: <span className="tabular-nums">{form.year}</span> },
          { label: t('fact.hired'), value: dates.civil(form.hire_date) },
          { label: t('fact.months'), value: <span className="tabular-nums">{form.service_months}</span> },
          // Hidden with the amounts: then nothing says that there was none.
          ...(form.amounts_shown ? [{ label: t('fact.paid', { year: form.year }), value: paid(form.paid_in_month) }] : []),
          ...(form.amounts_shown && form.cost !== null ? [{ label: t('terms.cost'), value: <Sar halalas={form.cost} /> }] : []),
        ]}
      />
    </div>
  );
}

function EmployeeField({ value, error, onChange }: { value: string; error: string | undefined; onChange: (id: string) => void }) {
  const { t } = useTicketsTranslation();
  const { people, list, truncated } = useEmployeeDirectory({ activeOnly: true });
  return (
    <>
      <Field label={t('col.employee')} required hint={truncated ? t('form.manyPeople') : undefined} error={error}>
        {(control) => <EmployeeSelect control={control} employees={list} value={value} onChange={onChange} placeholder={t(people.state.status === 'loading' ? 'form.reading' : 'form.chooseEmployee')} />}
      </Field>
      {people.state.status === 'failed' ? (
        <InlineMessage tone="warning" role="alert">
          <p>{t('form.peopleFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 text-foreground" onClick={people.reload}>
            {t('retry')}
          </Button>
        </InlineMessage>
      ) : null}
    </>
  );
}
