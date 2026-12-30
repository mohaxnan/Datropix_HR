import { MergeIcon, PencilIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/field';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useMonthLabel } from '@/modules/time/timeUi';
import { useCompanyNames } from '../../EntryNamesPage';
import { nameContains, nameKey } from '../../entryName';
import { ENTRY_TYPES } from '../../payrollModel';
import type { CompanyEntryName } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { ItemsTable, type PayItem, RowSwitch } from './itemsUi';
import { lineNames } from './lineNames';

type Kind = 'ADDITION' | 'DEDUCTION';
/** With more names than this the card has a search. */
const FEW_NAMES = 8;

/** The additions or the deductions somebody enters by hand: the names of the company, then those every company has. */
export function NamesCard({ kind }: { kind: Kind }) {
  return usePermissions().can(PERMISSION.payrollRunManage) ? <CompanyNamesCard kind={kind} /> : <Frame kind={kind} rows={[]} hidden />;
}

function Frame({ kind, rows, hidden = false, before, children }: { kind: Kind; rows: readonly PayItem[]; /** The company's own names are not for this reader. */ hidden?: boolean; before?: ReactNode; children?: ReactNode }) {
  const { t } = usePayrollTranslation();
  const ready = ENTRY_TYPES[kind].map((code): PayItem => ({ key: code, ...lineNames(code), state: 'on', about: t('paySettings.items.ready') }));
  return (
    <SettingsCard id={`pay-names-${kind}`} title={t(`paySettings.items.${kind}`)} about={t(`paySettings.items.about.${kind}`)}>
      <p className="text-sm text-muted-foreground">{t(hidden ? 'paySettings.items.ownHidden' : 'paySettings.items.howToAdd')}</p>
      {before}
      <ItemsTable label={t(`paySettings.items.${kind}`)} rows={[...rows, ...ready]} />
      {children}
    </SettingsCard>
  );
}

function CompanyNamesCard({ kind }: { kind: Kind }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const { state, reload, all, open, mayJoin, message, dialog } = useCompanyNames();
  const [search, setSearch] = useState('');
  const own = all.filter((name) => name.kind === kind);
  const rank = (name: CompanyEntryName) => (name.joined_into ? 2 : name.stopped_at ? 1 : 0);
  const found = own.filter((name) => nameContains(name, nameKey(search))).sort((a, b) => rank(a) - rank(b));

  const rows = found.map((name): PayItem => {
    const stopped = name.stopped_at !== null;
    const into = name.joined_into ? (all.find(({ code }) => code === name.joined_into)?.name_ar ?? t('join.another')) : null;
    const button = (what: 'edit' | 'join', icon: ReactNode) => (
      <Button type="button" variant="ghost" size="icon" className="max-md:size-11" title={t(`names.${what}`)} onClick={() => open({ what, name })}>
        {icon}
        <span className="sr-only">
          {t(`names.${what}`)}: {name.name_ar}
        </span>
      </Button>
    );
    return {
      key: name.code,
      name_ar: name.name_ar,
      name_en: name.name_en,
      state: stopped ? 'off' : 'on',
      stateText: into ? t('paySettings.items.state.joined') : undefined,
      about: (
        <>
          <span className="block">
            {into ? t('join.wentInto', { name: into }) : name.last_month ? t('names.usedPhone', { n: name.entry_count, month: monthLabel(name.last_month) }) : t('names.notUsed')}
          </span>
          {kind === 'DEDUCTION' && !into ? (
            <span className="block text-muted-foreground">{name.legal_basis ? t('basis.is', { basis: t(`basis.name.${name.legal_basis}`) }) : t('basis.missing')}</span>
          ) : null}
        </>
      ),
      // Joined for good: there is nothing left to do with this name.
      actions: into ? undefined : (
        <>
          {mayJoin(name) ? button('join', <MergeIcon aria-hidden="true" />) : null}
          {button('edit', <PencilIcon aria-hidden="true" />)}
          <RowSwitch on={!stopped} label={t('paySettings.items.use', { name: name.name_ar })} onPress={() => open({ what: stopped ? 'resume' : 'stop', name })} />
        </>
      ),
    };
  });

  return (
    <div>
      {message}
      <Frame
        kind={kind}
        rows={rows}
        before={
          state.status === 'loading' ? (
            <LoadingState lines={3} />
          ) : state.status === 'failed' ? (
            <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />
          ) : own.length > FEW_NAMES ? (
            <Input type="search" className="max-w-sm max-md:h-11" aria-label={t('names.search')} placeholder={t('names.search')} value={search} onChange={(event) => setSearch(event.target.value)} />
          ) : null
        }
      >
        {own.length > 0 && found.length === 0 ? <p role="status" className="text-sm text-muted-foreground">{t('paySettings.items.noneFound')}</p> : null}
        {kind === 'DEDUCTION' && own.length > 0 ? <p className="max-w-prose text-sm text-muted-foreground">{t('names.basis')}</p> : null}
      </Frame>
      {dialog}
    </div>
  );
}
