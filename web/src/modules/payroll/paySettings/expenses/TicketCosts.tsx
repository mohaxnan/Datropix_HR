import { PencilIcon } from 'lucide-react';
import { type FormEvent, useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { TableRegion } from '@/modules/approvals/approvalsUi';
import { nationalityName } from '@/modules/people/nationalities';
import { nameKey } from '../../entryName';
import { sarInputValue } from '../../payrollModel';
import { Sar, tdClasses, thClasses } from '../../payrollUi';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import type { PartProps } from './TicketPolicyPage';
import { costOf, parseCost, saveCost } from './ticketPolicy';

const cell = cn(tdClasses, 'align-middle max-sm:px-2');
const head = cn(thClasses, 'max-sm:px-2');

/** What one ticket costs for the employees of each nationality. One row is changed at a time, and saved by itself. */
export function TicketCosts({ policy, onPolicy, onTyped }: PartProps) {
  const { t } = usePayrollTranslation();
  const locale = useTranslation().i18n.language === 'en' ? 'en' : 'ar';
  const [search, setSearch] = useState('');
  const [editing, setEditing] = useState<string | null>(null);
  const [said, setSaid] = useState<string | null>(null);
  const body = useRef<HTMLTableSectionElement>(null);
  const nameOf = (code: string) => nationalityName(code, locale);
  const wanted = nameKey(search);
  const found = policy.costs.filter(({ nationality: code }) => code === editing || [code, nationalityName(code, 'ar'), nationalityName(code, 'en')].some((name) => nameKey(name).includes(wanted)));

  /** The pencil comes back where the field was. */
  function close(code: string) {
    setEditing(null);
    requestAnimationFrame(() => body.current?.querySelector<HTMLElement>(`[data-nationality="${code}"] button`)?.focus());
  }

  return (
    <SettingsCard id="ticket-costs" title={t('paySettings.expenses.cost.title')} about={t('paySettings.expenses.cost.about')}>
      {policy.costs.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          {t('paySettings.expenses.cost.none')}
        </p>
      ) : (
        <>
          <Input type="search" className="max-w-sm max-md:h-11" aria-label={t('paySettings.expenses.cost.search')} placeholder={t('paySettings.expenses.cost.search')} value={search} onChange={({ target }) => setSearch(target.value)} />
          <div role="status" aria-live="polite" className="empty:hidden">
            {said ? <InlineMessage tone="success">{said}</InlineMessage> : null}
          </div>
          {found.length === 0 ? (
            <p role="status" className="text-sm text-muted-foreground">
              {t('paySettings.items.noneFound')}
            </p>
          ) : (
            <TableRegion label={t('paySettings.expenses.cost.title')}>
              <table className="w-full text-sm">
                <caption className="sr-only">{t('paySettings.expenses.cost.title')}</caption>
                <thead className="bg-muted">
                  <tr>
                    <th scope="col" className={head}>{t('paySettings.expenses.cost.nationality')}</th>
                    <th scope="col" className={head}>{t('paySettings.expenses.cost.amount')}</th>
                    {policy.may_change ? (
                      <th scope="col" className={head}>
                        <span className="sr-only">{t('paySettings.items.col.actions')}</span>
                      </th>
                    ) : null}
                  </tr>
                </thead>
                <tbody ref={body}>
                  {found.map(({ nationality, employee_count: n, amount }) => (
                    <tr key={nationality} data-nationality={nationality} className="border-t border-border">
                      <th scope="row" className={cn(cell, 'font-normal wrap-anywhere')}>
                        <span className="block font-medium">{nameOf(nationality)}</span>{' '}
                        <span className={cn('block text-muted-foreground', n > 0 && 'whitespace-nowrap')}>{n > 0 ? t('paySettings.expenses.cost.employees', { n }) : t('paySettings.expenses.cost.nobody')}</span>
                      </th>
                      {editing === nationality ? (
                        <td className={cell} colSpan={2}>
                          <CostForm
                            policy={policy}
                            onPolicy={onPolicy}
                            onTyped={onTyped}
                            nationality={nationality}
                            name={nameOf(nationality)}
                            onClose={() => close(nationality)}
                            onSaved={(now) => {
                              setSaid(t(now === null ? 'paySettings.expenses.cost.emptied' : 'paySettings.expenses.cost.saved', { name: nameOf(nationality) }));
                              close(nationality);
                            }}
                          />
                        </td>
                      ) : (
                        <>
                          <td className={cell}>{amount === null ? <span className="text-muted-foreground">{t('paySettings.expenses.cost.empty')}</span> : <Sar halalas={amount} unit />}</td>
                          {policy.may_change ? (
                            <td className={cn(cell, 'text-end')}>
                              <Button
                                type="button"
                                variant="ghost"
                                size="icon"
                                className="max-md:size-11"
                                title={t('paySettings.items.act.edit')}
                                // What is typed in another row would be lost.
                                disabled={editing !== null}
                                onClick={() => {
                                  setSaid(null);
                                  setEditing(nationality);
                                }}
                              >
                                <PencilIcon aria-hidden="true" />
                                <span className="sr-only">{t('paySettings.expenses.cost.edit', { name: nameOf(nationality) })}</span>
                              </Button>
                            </td>
                          ) : null}
                        </>
                      )}
                    </tr>
                  ))}
                </tbody>
              </table>
            </TableRegion>
          )}
        </>
      )}
    </SettingsCard>
  );
}

function CostForm({ policy, onPolicy, onTyped, nationality, name, onClose, onSaved }: PartProps & { nationality: string; name: string; onClose: () => void; onSaved: (now: number | null) => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  /** The policy the cost is typed over: the card above may bring a newer one meanwhile. */
  const [from, setFrom] = useState(policy);
  const saved = costOf(from, nationality);
  const start = saved === null ? '' : sarInputValue(saved);
  const [text, setText] = useState(start);
  const [error, setError] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const dirty = text.trim() !== start;

  useEffect(() => input.current?.focus(), []);
  useEffect(() => {
    onTyped(dirty);
    return () => onTyped(false);
  }, [dirty, onTyped]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (saving) return;
    setFailure(null);
    setNotice(null);
    // An emptied field takes the cost away; only what cannot be read is wrong.
    const amount = text.trim() ? parseCost(text) : null;
    if (amount === null && text.trim()) {
      setError(true);
      input.current?.focus();
      return;
    }
    if (amount === saved) return onClose();
    setSaving(true);
    const outcome = await saveCost(client, { from, now: policy }, nationality, amount);
    setSaving(false);
    if (outcome.kind === 'saved') {
      onPolicy(outcome.item);
      onSaved(amount);
    } else if (outcome.kind === 'stale') {
      onPolicy(outcome.item);
      setFrom(outcome.item);
      const now = costOf(outcome.item, nationality);
      setNotice(t('paySettings.items.save.staleOne', { value: now === null ? t('paySettings.expenses.cost.empty') : sarInputValue(now) }));
    } else if (outcome.kind === 'refused') {
      if (outcome.failure.details.some(({ field }) => field === 'amount')) setError(true);
      else setFailure(outcome.failure);
    } else setNotice(t(`paySettings.items.save.${outcome.kind}`));
  }

  return (
    <form
      noValidate
      onSubmit={(event) => void submit(event)}
      onKeyDown={(event) => {
        if (event.key === 'Escape' && !saving) onClose();
      }}
      className="flex flex-col gap-2"
    >
      <div className="flex gap-2 max-sm:flex-col sm:items-center">
        <Input
          ref={input}
          name="amount"
          inputMode="decimal"
          dir="ltr"
          className="w-36 max-md:h-11 max-sm:w-full"
          aria-label={t('paySettings.expenses.cost.amountOf', { name })}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? `${id}-error` : saved === null ? undefined : `${id}-empty`}
          value={text}
          disabled={saving}
          onChange={({ target }) => {
            setText(target.value);
            setError(false);
          }}
        />
        <div className="flex gap-2">
          <Button type="submit" size="sm" className="max-md:h-11" disabled={saving}>
            {saving ? t('paySettings.expenses.saving') : t('paySettings.expenses.cost.save')}
          </Button>
          <Button type="button" size="sm" variant="outline" className="max-md:h-11" disabled={saving} onClick={onClose}>
            {t('paySettings.cancel')}
          </Button>
        </div>
      </div>
      {error ? (
        <p id={`${id}-error`} role="alert" className="text-xs font-medium text-danger-fg">
          {t('paySettings.expenses.cost.invalid')}
        </p>
      ) : saved === null ? null : (
        <p id={`${id}-empty`} className="text-xs text-muted-foreground">
          {t('paySettings.expenses.cost.mayEmpty')}
        </p>
      )}
      {notice ? (
        <InlineMessage tone="warning" role="alert">
          {notice}
        </InlineMessage>
      ) : null}
      {failure ? <SaveFailureMessage failure={failure} /> : null}
    </form>
  );
}
