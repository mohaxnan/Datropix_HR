import { Building2Icon, ChevronDownIcon, ChevronLeftIcon, ChevronRightIcon, UserCogIcon } from 'lucide-react';
import { useEffect } from 'react';
import { Link } from '@/app/router';
import { LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { PEOPLE_PATHS } from '../paths';
import { Badge, Ltr, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import type { ChartNode, ChartPerson } from './chartApi';
import type { ChartControls, Level } from './chartModel';

const levelId = (id: string) => `chart-level-${id}`;

const textLink = 'rounded-input text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring';

/** The names of the managers above the person, from the top down to his direct manager (names only, q667-8). */
export function PathAbove({ person }: { person: ChartPerson }) {
  const { t, i18n } = usePeopleTranslation();
  const { pick } = useBilingual();
  const Forward = i18n.dir() === 'rtl' ? ChevronLeftIcon : ChevronRightIcon;
  const name = pick(person.node.employee.full_name_ar, person.node.employee.full_name_en);
  if (person.above.length === 0) return <p className="text-sm text-muted-foreground">{t('chart.nobodyAbove', { name })}</p>;
  return (
    <nav aria-label={t('chart.pathLabel', { name })} className="rounded-card border border-border bg-muted px-4 py-3">
      <p className="mb-1 text-xs text-muted-foreground">{t('chart.pathHelp')}</p>
      <ol className="flex flex-wrap items-center gap-x-1 gap-y-1 text-sm">
        {person.above.map((manager) => (
          <li key={manager.id} className="flex items-center gap-1">
            <bdi>{pick(manager.full_name_ar, manager.full_name_en)}</bdi>
            <Forward className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
          </li>
        ))}
        <li className="font-semibold">
          <bdi>{name}</bdi>
        </li>
      </ol>
    </nav>
  );
}

/** One opened level: its people, "show more" while the server has more, or why it could not be read. */
export function ChartLevelList({
  id,
  level,
  ownerName,
  controls,
  retry,
}: {
  id: string;
  level: Level | undefined;
  /** Whose direct reports these are; null for the reader's top level. */
  ownerName: string | null;
  controls: ChartControls;
  retry: (id: string) => void;
}) {
  const { t } = usePeopleTranslation();
  const label = ownerName ? t('chart.reportsOf', { name: ownerName }) : t('chart.topHeading');
  return (
    <div id={levelId(id)} className="flex flex-col gap-2">
      {!level || level.status === 'loading' ? (
        <LoadingState lines={2} label={ownerName ? t('chart.loadingReports', { name: ownerName }) : t('chart.loading')} />
      ) : level.status === 'failed' ? (
        <InlineMessage tone="danger" role="alert">
          <span className="flex flex-wrap items-center gap-2">
            {level.failure?.code === 'NOT_FOUND'
              ? t('chart.levelGone')
              : level.failure?.kind === 'denied'
                ? t('chart.levelDenied')
                : t('chart.levelFailed')}
            <Button type="button" size="sm" variant="outline" onClick={() => retry(id)}>
              {t('chart.retry')}
            </Button>
          </span>
        </InlineMessage>
      ) : level.items.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('chart.noReports')}</p>
      ) : (
        <>
          <ul className="flex flex-col gap-2" aria-label={label}>
            {level.items.map((node) => (
              <PersonBranch key={node.employee.id} node={node} controls={controls} retry={retry} />
            ))}
          </ul>
          {level.moreFailure ? <SaveFailureMessage failure={level.moreFailure} /> : null}
          {level.next ? (
            <div>
              <Button type="button" size="sm" variant="outline" onClick={() => controls.more(id)} disabled={level.loadingMore}>
                {level.loadingMore ? (
                  t('common.loadingMore')
                ) : (
                  <>
                    <span aria-hidden="true">{t('common.loadMore')}</span>
                    <span className="sr-only">{ownerName ? t('chart.moreOf', { name: ownerName }) : t('chart.moreTop')}</span>
                  </>
                )}
              </Button>
            </div>
          ) : null}
        </>
      )}
    </div>
  );
}

/** One person and, once opened, his direct reports under him (read on the first opening only). */
export function PersonBranch({
  node,
  controls,
  retry,
  isRoot = false,
}: {
  node: ChartNode;
  controls: ChartControls;
  retry: (id: string) => void;
  /** The person the chart starts from: no "open the chart from here" link to himself. */
  isRoot?: boolean;
}) {
  const { pick } = useBilingual();
  const id = node.employee.id;
  const isOpen = controls.open.has(id) && node.direct_reports > 0;
  const loaded = controls.levels.has(id);
  const { load } = controls;
  useEffect(() => {
    if (isOpen && !loaded) load(id);
  }, [isOpen, loaded, load, id]);
  const name = pick(node.employee.full_name_ar, node.employee.full_name_en);
  return (
    <li className="flex flex-col gap-2">
      <NodeCard node={node} name={name} isOpen={isOpen} isRoot={isRoot} controls={controls} />
      {isOpen ? (
        <div className="border-s-2 border-border ps-4 md:ps-6">
          <ChartLevelList id={id} level={controls.levels.get(id)} ownerName={name} controls={controls} retry={retry} />
        </div>
      ) : null}
    </li>
  );
}

function NodeCard({ node, name, isOpen, isRoot, controls }: { node: ChartNode; name: string; isOpen: boolean; isRoot: boolean; controls: ChartControls }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const id = node.employee.id;
  const place = [node.position && pick(node.position.name_ar, node.position.name_en), node.org_unit && pick(node.org_unit.name_ar, node.org_unit.name_en)]
    .filter(Boolean)
    .join(' · ');
  return (
    <div className="flex flex-wrap items-start gap-3 rounded-card border border-border bg-card px-3 py-3 md:px-4">
      {node.direct_reports > 0 ? (
        <button
          type="button"
          aria-expanded={isOpen}
          aria-controls={isOpen ? levelId(id) : undefined}
          onClick={() => controls.toggle(id)}
          className="inline-flex size-(--control-height-sm) shrink-0 items-center justify-center rounded-input outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
        >
          <ChevronDownIcon className={cn('size-4 transition-transform motion-reduce:transition-none', !isOpen && 'ltr:-rotate-90 rtl:rotate-90')} aria-hidden="true" />
          <span className="sr-only">{t('chart.toggle', { name, n: node.direct_reports })}</span>
        </button>
      ) : (
        <span className="inline-block size-(--control-height-sm) shrink-0" aria-hidden="true" />
      )}
      <div className="flex min-w-0 grow basis-48 flex-col gap-1">
        <span className="flex flex-wrap items-baseline gap-x-2">
          <Link href={PEOPLE_PATHS.employee(id)} className={cn(textLink, 'font-medium')}>
            <bdi>{name}</bdi>
          </Link>
          <span className="text-xs text-muted-foreground">
            <Ltr>{node.employee.employee_code}</Ltr>
          </span>
        </span>
        {place ? <span className="text-sm text-muted-foreground">{place}</span> : null}
        <span className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
          {node.top_of_company ? (
            <Badge tone="info" icon={Building2Icon}>
              {t('chart.topOfCompany')}
            </Badge>
          ) : null}
          <span>{t('chart.directReports', { n: node.direct_reports })}</span>
          {isRoot ? null : (
            <Link href={PEOPLE_PATHS.chartPerson(id)} className={textLink}>
              <span aria-hidden="true">{t('chart.fromHere')}</span>
              <span className="sr-only">{t('chart.fromHereOf', { name })}</span>
            </Link>
          )}
        </span>
      </div>
      {controls.assign ? (
        <Button type="button" size="sm" variant="outline" onClick={() => controls.assign?.(node)}>
          <UserCogIcon aria-hidden="true" />
          <span aria-hidden="true">{t('chart.assignManager')}</span>
          <span className="sr-only">{t('chart.assignManagerOf', { name })}</span>
        </Button>
      ) : null}
    </div>
  );
}
