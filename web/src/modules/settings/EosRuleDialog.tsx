import { PlusIcon, Trash2Icon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { controlClasses, Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, isUnsure } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { cn } from '@/lib/utils';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useEosTranslation } from '@/modules/eos/useEosTranslation';
import { useRuleValueName } from '@/modules/eos/useRuleValueName';
import { type AwardPolicy, type EosRulesInput, type EosRulesVersion, LAW, type RuleErrors, type RuleValues, SHARES, USES, isSaved, nextAfter, policiesOf, readRules, refusedRules, sameRules, standing, startFrom, usedOn, versionOn } from './eosRulesModel';

/**
 * A new version of the end-of-service rules (`POST /v1/eos/rules`), with the legal minimum beside every value. Versions are
 * never changed or deleted. One version starts on a day; one that is wrong is corrected for its own day, with a reason, and
 * stays readable. After a lost answer the list tells whether it is there.
 */
export function EosRuleDialog({
  versions,
  today,
  correct,
  onClose,
  onFresh,
  onSaved,
}: {
  versions: readonly EosRulesVersion[];
  today: string;
  /** The version to correct; none = a new version. */
  correct?: EosRulesVersion;
  onClose: () => void;
  /** The list of now, when nothing was saved. */
  onFresh: (versions: EosRulesVersion[]) => void;
  onSaved: (versions: EosRulesVersion[] | null, saved: EosRulesInput) => void;
}) {
  const { t } = useAdminTranslation();
  const { t: eos } = useEosTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const nameOf = useRuleValueName();
  const [corrected, setCorrected] = useState(correct);
  const reasonRef = useRef<HTMLTextAreaElement>(null);
  const [start, setStart] = useState(() => (correct ? startFrom(correct, correct.effective_from) : startFrom(versionOn(versions, today), '')));
  const [values, setValues] = useState<RuleValues>(start.values);
  const [touched, setTouched] = useState(false);
  const [errors, setErrors] = useState<RuleErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<'notSaved' | 'unknown' | 'unchanged' | 'replaced' | 'replacedUnread' | null>(null);

  function forget(keep: (key: string) => boolean) {
    setErrors((now) => Object.fromEntries(Object.entries(now).filter(([key]) => keep(key))));
    setFailure(null);
    setNotice(null);
  }
  /** Most versions change one value of the one before: until a value is typed, the form shows the version of the chosen day. */
  function chooseDay(day: string) {
    if (!touched && day) {
      const next = startFrom(versionOn(versions, day), day);
      setStart(next);
      setValues(next.values);
    } else setValues((now) => ({ ...now, effective_from: day }));
    forget((key) => key !== 'effective_from');
  }
  // The button that turns the form into a correction goes away with it: the focus goes to what is asked next.
  useEffect(() => {
    if (corrected && !correct) reasonRef.current?.focus();
  }, [corrected, correct]);
  function set(change: Partial<RuleValues>) {
    setTouched(true);
    setValues((now) => ({ ...now, ...change }));
    // The values of the award hang together: a word on one may be settled by another.
    forget((key) => key === 'effective_from');
  }
  const setTier = (index: number, change: Partial<RuleValues['tiers'][number]>) => set({ tiers: values.tiers.map((tier, at) => (at === index ? { ...tier, ...change } : tier)) });

  async function submit(): Promise<boolean> {
    const { input, errors: wrong } = readRules(values, corrected);
    setErrors(wrong);
    setFailure(null);
    setNotice(null);
    if (!input) return true;
    if (corrected && sameRules(input.rules, corrected.rules)) {
      setNotice('unchanged');
      return false;
    }
    setSaving(true);
    const sent = await callApi(() => client.POST('/v1/eos/rules', { body: input }));
    const list = await callApi(() => client.GET('/v1/eos/rules'));
    setSaving(false);
    if (sent.ok) {
      onSaved(list.ok ? list.data.items : null, input);
      return false;
    }
    const lost = isUnsure(sent.failure);
    const duplicate = sent.failure.details.some(({ code }) => code === 'DUPLICATE');
    const replaced = sent.failure.details.some(({ code }) => code === 'REPLACED');
    // "There is one from that day" or "corrected already" can be his own, which arrived after an answer that was lost.
    if ((lost || duplicate || replaced) && list.ok && isSaved(list.data.items, input)) {
      onSaved(list.data.items, input);
      return false;
    }
    if (list.ok) onFresh(list.data.items);
    if (lost) {
      setNotice(list.ok ? 'notSaved' : 'unknown');
      return false;
    }
    if (replaced) {
      setNotice(list.ok ? 'replaced' : 'replacedUnread');
      return false;
    }
    const refused = refusedRules(sent.failure.details);
    if (duplicate && !list.ok) refused.effective_from = 'duplicateUnread';
    setErrors(refused);
    setFailure(sent.failure);
    return Object.keys(refused).length > 0;
  }

  const error = (key: string) => (errors[key] ? t(`hub.eos.add.error.${errors[key]}`) : undefined);
  const number = (key: 'days_per_year' | 'first_years' | 'first_rate_bp' | 'after_rate_bp' | 'leave_days_per_month') => (
    <Field label={t(`hub.eos.add.${key}`)} hint={t(`hub.eos.add.law.${key}`)} error={error(key)} required>
      {(control) => <Input {...control} name={key} inputMode="decimal" value={values[key]} disabled={saving} onChange={({ target }) => set({ [key]: target.value })} />}
    </Field>
  );
  const day = values.effective_from;
  const taken = corrected ? undefined : standing(versions).find((one) => one.effective_from === day);
  const used = corrected ? usedOn(versions, corrected) : null;
  const next = day ? nextAfter(versions, day) : null;
  const shareText = (share: string) => (share === '0/1' ? t('hub.eos.add.nothing') : share === '1/1' ? t('hub.eos.add.whole') : share);
  const open = Object.keys(LAW.awards).filter((type) => policiesOf(type).length > 1);

  return (
    <FormDialog wide stickyActions title={corrected ? t('hub.eos.correct.title', { date: dates.civil(day) }) : t('hub.eos.add.title')} description={t(corrected ? 'hub.eos.correct.about' : 'hub.eos.add.about')} saving={saving} failure={failure} hasErrors={Object.keys(errors).length > 0} onClose={onClose} onSubmit={submit} submitLabel={t(corrected ? 'hub.eos.correct.save' : 'hub.eos.add.save')}>
      {notice ? (
        <InlineMessage tone="warning" role="alert">
          {t(`hub.eos.${notice === 'notSaved' || notice === 'unknown' ? 'add' : 'correct'}.${notice}`)}
        </InlineMessage>
      ) : null}
      {corrected ? (
        <>
          <Field label={t('hub.eos.correct.reason')} hint={t('hub.eos.correct.reasonHint')} error={error('correction_reason')} required>
            {(control) => (
              <textarea
                {...control}
                ref={reasonRef}
                name="correction_reason"
                rows={2}
                maxLength={500}
                className={cn(controlClasses, 'h-auto py-2')}
                value={values.reason}
                disabled={saving}
                onChange={({ target }) => {
                  setValues((now) => ({ ...now, reason: target.value }));
                  forget((key) => key !== 'correction_reason');
                }}
              />
            )}
          </Field>
          {errors.effective_from ? (
            <InlineMessage tone="danger" role="alert">
              {error('effective_from')}
            </InlineMessage>
          ) : null}
        </>
      ) : (
        <>
          <InlineMessage tone="warning">{t('hub.eos.add.final')}</InlineMessage>
          <Field label={t('hub.eos.add.from')} error={error('effective_from')} required>
            {(control) => <Input {...control} name="effective_from" type="date" value={day} disabled={saving} onChange={({ target }) => chooseDay(target.value)} />}
          </Field>
        </>
      )}
      <div role="status" aria-live="polite" className="empty:hidden">
        {day ? (
          <InlineMessage tone="info">
            <p>{next ? t('hub.eos.add.countsUntil', { from: dates.civil(day), next: dates.civil(next) }) : t('hub.eos.add.counts', { from: dates.civil(day) })}</p>
            {used ? null : <p>{t('hub.eos.add.drafts')}</p>}
          </InlineMessage>
        ) : null}
      </div>
      {taken ? (
        <InlineMessage tone="warning">
          <p>{t('hub.eos.correct.taken')}</p>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="mt-2 max-md:h-11"
            disabled={saving}
            onClick={() => {
              setCorrected(taken);
              forget(() => false);
            }}
          >
            {t('hub.eos.correct.instead')}
          </Button>
        </InlineMessage>
      ) : null}
      {used ? (
        <section aria-labelledby="eos-used" className="rounded-card border border-border p-4 text-sm">
          <h3 id="eos-used" className="mb-2 font-semibold">
            {t('hub.eos.correct.used')}
          </h3>
          {USES.some((key) => used[key] > 0) ? (
            <dl className="flex flex-col gap-2">
              {USES.filter((key) => used[key] > 0).map((key) => (
                <div key={key} className="grid grid-cols-2 gap-x-3 sm:grid-cols-3">
                  <dt className="font-medium">
                    {t(`hub.eos.correct.use.${key}`)} <span className="tabular-nums">{used[key]}</span>
                  </dt>
                  <dd className="text-muted-foreground sm:col-span-2">{t(key === 'drafts' ? 'hub.eos.correct.takes' : 'hub.eos.correct.keeps')}</dd>
                </div>
              ))}
            </dl>
          ) : (
            <p className="text-muted-foreground">{t('hub.eos.correct.unused')}</p>
          )}
        </section>
      ) : null}
      {start.raised.length > 0 ? (
        <InlineMessage tone="warning">
          <p>{t(corrected ? 'hub.eos.correct.raised' : 'hub.eos.add.raised')}</p>
          <ul className="list-disc ps-5">
            {start.raised.map((field) => (
              <li key={field}>{nameOf(field)}</li>
            ))}
          </ul>
        </InlineMessage>
      ) : null}
      <fieldset className="flex flex-col gap-4">
        <legend className="mb-2 font-semibold">{t('hub.eos.title_award')}</legend>
        <div className="grid gap-4 sm:grid-cols-2">
          {number('first_years')}
          {number('first_rate_bp')}
          {number('after_rate_bp')}
          {number('days_per_year')}
        </div>
        <p className="text-sm text-muted-foreground">{t('hub.eos.add.wage')}</p>
      </fieldset>
      <fieldset aria-describedby="eos-tiers-law" className="flex flex-col gap-3">
        <legend className="mb-2 font-semibold">{t('hub.eos.tiers')}</legend>
        <p id="eos-tiers-law" className="text-sm text-muted-foreground">
          {t('hub.eos.add.law.tiers')}
        </p>
        {errors.resignation_tiers ? (
          <InlineMessage tone="danger" role="alert">
            {error('resignation_tiers')}
          </InlineMessage>
        ) : null}
        {values.tiers.map((tier, index) => (
          <div key={index} className="grid grid-cols-2 items-start gap-3 sm:grid-cols-3">
            {index === 0 ? (
              <p className="col-span-2 self-center text-sm sm:col-span-2">{t('hub.eos.add.fromStart')}</p>
            ) : (
              <>
                <Field label={t('hub.eos.add.when')}>
                  {(control) => (
                    <Select {...control} value={tier.exceeding ? 'more' : 'from'} disabled={saving} onChange={({ target }) => setTier(index, { exceeding: target.value === 'more' })}>
                      <option value="from">{t('hub.eos.add.atLeast')}</option>
                      <option value="more">{t('hub.eos.add.moreThan')}</option>
                    </Select>
                  )}
                </Field>
                <Field label={t('hub.eos.add.years')} error={error(`tier.${index}`)} required>
                  {(control) => <Input {...control} inputMode="numeric" value={tier.years} disabled={saving} onChange={({ target }) => setTier(index, { years: target.value })} />}
                </Field>
              </>
            )}
            <div className="col-span-2 flex items-end gap-2 sm:col-span-1">
              <Field label={t('hub.eos.add.share')} className="min-w-0 flex-1">
                {(control) => (
                  <Select {...control} value={tier.share} disabled={saving} onChange={({ target }) => setTier(index, { share: target.value })}>
                    {[...new Set([...SHARES, tier.share])].map((share) => (
                      <option key={share} value={share}>
                        {shareText(share)}
                      </option>
                    ))}
                  </Select>
                )}
              </Field>
              {index > 0 ? (
                <Button type="button" variant="outline" size="icon" aria-label={t('hub.eos.add.removeTier', { number: index + 1 })} disabled={saving} onClick={() => set({ tiers: values.tiers.filter((_, at) => at !== index) })}>
                  <Trash2Icon aria-hidden="true" />
                </Button>
              ) : null}
            </div>
          </div>
        ))}
        {values.tiers.length < 10 ? (
          <Button type="button" variant="outline" className="self-start" disabled={saving} onClick={() => set({ tiers: [...values.tiers, { years: '', exceeding: false, share: '1/1' }] })}>
            <PlusIcon aria-hidden="true" />
            {t('hub.eos.add.addTier')}
          </Button>
        ) : null}
      </fieldset>
      <fieldset className="flex flex-col gap-4">
        <legend className="mb-2 font-semibold">{t('hub.eos.awards')}</legend>
        <div className="grid gap-4 sm:grid-cols-2">
          {open.map((type) => (
            <Field key={type} label={eos(`type.${type}`)} hint={t('hub.eos.add.law.award', { policy: t(`hub.eos.policy.${LAW.awards[type]}`) })} error={error(`awards.${type}`)}>
              {(control) => (
                <Select {...control} value={values.awards[type]} disabled={saving} onChange={({ target }) => set({ awards: { ...values.awards, [type]: target.value as AwardPolicy } })}>
                  {policiesOf(type).map((policy) => (
                    <option key={policy} value={policy}>
                      {t(`hub.eos.policy.${policy}`)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          ))}
        </div>
        <p className="text-sm text-muted-foreground">{t('hub.eos.add.otherAwards')}</p>
      </fieldset>
      <fieldset className="flex flex-col gap-4">
        <legend className="mb-2 font-semibold">{t('hub.eos.leave_title')}</legend>
        {number('leave_days_per_month')}
        <p className="text-sm text-muted-foreground">{t('hub.eos.add.leaveWage')}</p>
      </fieldset>
    </FormDialog>
  );
}
