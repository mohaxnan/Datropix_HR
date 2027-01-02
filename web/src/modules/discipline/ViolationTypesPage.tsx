import { CircleMinusIcon, PencilIcon, PlusIcon, ScaleIcon, SearchIcon, TriangleAlertIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, Input } from '@/components/ui/field';
import { Switch } from '@/components/ui/switch';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { Badge, FilterTabs, Ltr, Notice, TableRegion } from '@/modules/approvals/approvalsUi';
import { type Categories, useCategories } from './categories';
import { CategoriesDialog } from './CategoryDialogs';
import { disciplineApi } from './disciplineApi';
import type { ViolationType } from './disciplineTypes';
import { SeverityBadge, tdClasses, thClasses, usePenaltyLabel, useTypeName } from './disciplineUi';
import { RuleDrawer } from './RuleDrawer';
import { countCategories, isOwnStep, matchesRule, penaltyAt } from './ruleModel';
import { useDisciplineTranslation } from './useDisciplineTranslation';

/** The steps with a column of their own; more stand under the last of them. */
const COLUMNS = 4;

/**
 * `/discipline/table`: the rules, by category (T-0299): the penalty of each time within 180 days, the last one for every
 * later time. Everyone reads it; HR admins switch a rule on and off, change it, add their own and remove those again.
 * Recorded violations keep the penalty they were recorded with.
 */
export function ViolationTypesPage() {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const typeName = useTypeName();
  const named = useCategories();
  const [sorting, setSorting] = useState(false);
  const { state, reload, setData } = useApiLoad(() => disciplineApi.listTypes(client), [client]);
  const [category, setCategory] = useState('ALL');
  const [search, setSearch] = useState('');
  const [editing, setEditing] = useState<ViolationType | 'new' | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [switching, setSwitching] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const mayManage = can(PERMISSION.disciplineRuleManage);

  const items = state.status === 'ready' ? state.data.items : [];
  const categories = countCategories(items, named.items.map(({ code }) => code));
  // The last rule of a category may be gone.
  const chosen = categories.some((one) => one.category === category) ? category : 'ALL';
  const shown = items.filter((type) => (chosen === 'ALL' || type.category === chosen) && matchesRule(type, search));
  const at = editing && editing !== 'new' ? shown.findIndex((type) => type.code === editing.code) : -1;
  const allOn = items.filter((type) => type.active).length;

  async function turn(type: ViolationType, active: boolean) {
    setSwitching(type.code);
    setFailure(null);
    setNotice(null);
    const outcome = await callApi(() => disciplineApi.switchType(client, type.code, active));
    setSwitching(null);
    if (!outcome.ok) return setFailure(outcome.failure);
    setData({ items: items.map((one) => (one.code === type.code ? outcome.data : one)) });
    setNotice(t(active ? 'rule.switchedOn' : 'rule.switchedOff', { name: typeName(type) }));
  }

  return (
    <>
      <PageHeader
        title={t('table.title')}
        subtitle={t('table.subtitle')}
        actions={
          mayManage ? (
            <>
              <Button type="button" variant="outline" disabled={state.status !== 'ready'} onClick={() => setSorting(true)}>
                {t('categories.title')}
              </Button>
              <Button type="button" onClick={() => setEditing('new')}>
                <PlusIcon aria-hidden="true" />
                {t('table.add')}
              </Button>
            </>
          ) : null
        }
      />
      <Notice text={notice} />
      {failure ? (
        <div className="mb-4">
          <SaveFailureMessage failure={failure} />
        </div>
      ) : null}
      {items.some((item) => item.needs_verification) ? (
        <InlineMessage tone="warning" className="mb-4">
          {t('table.needsVerification')}
        </InlineMessage>
      ) : null}
      {state.status === 'loading' ? (
        <LoadingState lines={8} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : items.length === 0 ? (
        <EmptyState icon={ScaleIcon} title={t('table.emptyTitle')} description={t('table.empty')} />
      ) : (
        <>
          <div className="relative mb-4 sm:max-w-96">
            <SearchIcon className="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden="true" />
            <Input type="search" name="rule_search" className="ps-9" aria-label={t('rule.search')} placeholder={t('rule.searchPlaceholder')} value={search} onChange={(event) => setSearch(event.target.value)} />
          </div>
          <FilterTabs
            label={t('rule.categories')}
            tabs={[
              { key: 'ALL', label: t('rule.count', { name: t('list.all'), on: allOn, total: items.length }) },
              ...categories.map((one) => ({ key: one.category, label: t('rule.count', { name: named.name(one.category), on: one.on, total: one.total }) })),
            ]}
            value={chosen}
            onChange={setCategory}
          />
          {shown.length === 0 ? (
            <EmptyState icon={SearchIcon} title={t('rule.noneFound')} />
          ) : (
            <RuleList items={shown} categories={named} mayManage={mayManage} switching={switching} onSwitch={(type, active) => void turn(type, active)} onEdit={setEditing} />
          )}
        </>
      )}
      <p className="mt-4 text-xs text-muted-foreground">{t('table.footnote')}</p>
      {sorting ? <CategoriesDialog categories={named} used={items.map((type) => type.category)} rulesIn={(code) => items.filter((type) => type.category === code).length} onClose={() => setSorting(false)} /> : null}
      {editing ? (
        <RuleDrawer
          key={editing === 'new' ? 'new' : editing.code}
          type={editing === 'new' ? null : editing}
          categories={named}
          step={{ previous: shown[at - 1] ?? null, next: at < 0 ? null : (shown[at + 1] ?? null) }}
          onStep={setEditing}
          onClose={() => setEditing(null)}
          onSaved={(saved) => {
            setEditing(null);
            setNotice(t('table.saved', { name: typeName(saved) }));
            reload();
          }}
          onRemoved={(gone) => {
            setEditing(null);
            setNotice(t('rule.removed', { name: typeName(gone) }));
            reload();
          }}
        />
      ) : null}
    </>
  );
}

interface RuleListProps {
  categories: Categories;
  items: readonly ViolationType[];
  mayManage: boolean;
  /** The code of the rule that is being switched. */
  switching: string | null;
  onSwitch: (type: ViolationType, active: boolean) => void;
  onEdit: (type: ViolationType) => void;
}

/** Number, whose rule it is, and what else is true of it. */
function Marks({ type, categories }: { type: ViolationType; categories: Categories }) {
  const { t } = useDisciplineTranslation();
  return (
    <span className="mt-1 flex flex-wrap items-center gap-1.5 text-xs font-normal text-muted-foreground">
      {type.number ? <Ltr>{type.number}</Ltr> : null}
      {type.number ? <span aria-hidden="true">·</span> : null}
      {categories.name(type.category)}
      {type.source ? (
        <>
          <span aria-hidden="true">·</span>
          {t(`rule.source.${type.source}`)}
        </>
      ) : null}
      {type.severity ? <SeverityBadge severity={type.severity} /> : null}
      {type.active ? null : (
        <Badge tone="muted" icon={CircleMinusIcon}>
          {t('table.inactive')}
        </Badge>
      )}
      {type.needs_verification ? (
        <Badge tone="warning" icon={TriangleAlertIcon}>
          {t('table.verify')}
        </Badge>
      ) : null}
    </span>
  );
}

function RuleList({ items, categories, mayManage, switching, onSwitch, onEdit }: RuleListProps) {
  const { t } = useDisciplineTranslation();
  const typeName = useTypeName();
  const penaltyLabel = usePenaltyLabel();
  const caption = t('table.caption');
  const turn = (type: ViolationType) => (
    <Switch checked={type.active} disabled={switching !== null} aria-label={t('rule.switch', { name: typeName(type) })} onCheckedChange={(active) => onSwitch(type, active)} />
  );
  const edit = (type: ViolationType) => (
    <Button type="button" size="sm" variant="outline" aria-label={`${t('table.edit')} ${typeName(type)}`} onClick={() => onEdit(type)}>
      <PencilIcon aria-hidden="true" />
      {t('table.edit')}
    </Button>
  );
  const own = (type: ViolationType, index: number) => (isOwnStep(type, index) ? <span className="block text-xs text-muted-foreground">{t('rule.ownStep')}</span> : null);
  return (
    <>
      <ul aria-label={caption} className="flex flex-col gap-3 md:hidden">
        {items.map((type) => (
          <li key={type.id} className="flex flex-col gap-3 rounded-card border border-border bg-card p-3 text-sm">
            <div className="flex items-start justify-between gap-3">
              <div className="min-w-0 font-medium">
                {typeName(type)}
                <Marks type={type} categories={categories} />
              </div>
              {mayManage ? turn(type) : null}
            </div>
            <ol className="flex flex-col gap-1">
              {type.penalties.map((penalty, index) => (
                <li key={index} className="flex justify-between gap-3">
                  <span className="shrink-0 text-muted-foreground">{t(`occurrence.${index + 1}`)}</span>
                  <span className="text-end">
                    {penaltyLabel(penalty)}
                    {own(type, index)}
                  </span>
                </li>
              ))}
            </ol>
            {mayManage ? <div>{edit(type)}</div> : null}
          </li>
        ))}
      </ul>
      <div className="hidden md:block">
        <TableRegion label={caption}>
          <table className="w-full text-sm">
            <caption className="sr-only">{caption}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{t('table.col.violation')}</th>
                {Array.from({ length: COLUMNS }, (_, index) => (
                  <th key={index} scope="col" className={thClasses}>
                    {t(`occurrence.${index + 1}`)}
                  </th>
                ))}
                {mayManage ? <th scope="col" className={thClasses}>{t('rule.on')}</th> : null}
                {mayManage ? (
                  <th scope="col" className={thClasses}>
                    <span className="sr-only">{t('table.col.actions')}</span>
                  </th>
                ) : null}
              </tr>
            </thead>
            <tbody>
              {items.map((type) => (
                <tr key={type.id} className="border-t border-border">
                  <th scope="row" className={cn(thClasses, 'min-w-56')}>
                    {typeName(type)}
                    <Marks type={type} categories={categories} />
                  </th>
                  {Array.from({ length: COLUMNS }, (_, index) => {
                    const penalty = penaltyAt(type, index);
                    const more = index === COLUMNS - 1 ? type.penalties.length - COLUMNS : 0;
                    return (
                      <td key={index} className={cn(tdClasses, index >= type.penalties.length && 'text-muted-foreground')}>
                        {penalty ? penaltyLabel(penalty) : '—'}
                        {own(type, index)}
                        {more > 0 ? <span className="block text-xs text-muted-foreground">{t('rule.moreSteps', { n: more })}</span> : null}
                      </td>
                    );
                  })}
                  {mayManage ? <td className={tdClasses}>{turn(type)}</td> : null}
                  {mayManage ? <td className={tdClasses}>{edit(type)}</td> : null}
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      </div>
    </>
  );
}
