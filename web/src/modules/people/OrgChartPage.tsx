import { ChevronDownIcon, NetworkIcon, PencilIcon, PlusIcon, UsersIcon } from 'lucide-react';
import { useState } from 'react';
import { usePeopleTranslation } from './usePeopleTranslation';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { OrgUnitDialog } from './OrgDialogs';
import { peopleApi } from './peopleApi';
import { PEOPLE_PATHS } from './paths';
import type { OrgUnit } from './peopleTypes';
import { useBilingual } from './peopleUi';

export interface OrgNode {
  unit: OrgUnit;
  children: OrgNode[];
}

/**
 * Flat units (each with `parent_id`) → a tree. A unit whose parent is missing (not visible to the
 * user, or a data error) becomes a root, so nothing silently disappears.
 */
export function buildOrgTree(units: readonly OrgUnit[]): OrgNode[] {
  const nodes = new Map(units.map((unit) => [unit.id, { unit, children: [] as OrgNode[] }]));
  const roots: OrgNode[] = [];
  for (const node of nodes.values()) {
    const parent = node.unit.parent_id ? nodes.get(node.unit.parent_id) : undefined;
    if (parent && parent !== node) parent.children.push(node);
    else roots.push(node);
  }
  return roots;
}

/** What the unit dialog is doing: add (optionally under a parent) or edit. */
type UnitEdit = { unit: OrgUnit | null; parentId?: string };

/** `/people/org` — departments as an expandable tree (a native `<ul>` tree with disclosure buttons). */
export function OrgChartPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { state, reload } = useApiLoad(() => peopleApi.listOrgUnits(client), [client]);
  const [editing, setEditing] = useState<UnitEdit | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const mayWrite = can(PERMISSION.employeeWrite);
  const units = state.status === 'ready' ? state.data.items : [];

  const addButton = mayWrite ? (
    <Button onClick={() => setEditing({ unit: null })}>
      <PlusIcon aria-hidden="true" />
      {t('orgForm.addUnit')}
    </Button>
  ) : null;

  return (
    <>
      <PageHeader title={t('org.title')} subtitle={t('org.subtitle')} actions={state.status === 'ready' ? addButton : null} />
      <div role="status" aria-live="polite">
        {notice ? (
          <InlineMessage tone="success" className="mb-4">
            {notice}
          </InlineMessage>
        ) : null}
      </div>
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.items.length === 0 ? (
        <EmptyState icon={NetworkIcon} title={t('org.emptyTitle')} description={t('org.empty')} />
      ) : (
        <ul aria-label={t('org.tree')} className="flex flex-col gap-2">
          {buildOrgTree(state.data.items).map((node) => (
            <OrgBranch key={node.unit.id} node={node} depth={0} onEdit={mayWrite ? setEditing : null} />
          ))}
        </ul>
      )}
      {editing ? (
        <OrgUnitDialog
          unit={editing.unit}
          parentId={editing.parentId}
          units={units}
          onClose={() => setEditing(null)}
          onSaved={() => {
            setNotice(t(editing.unit ? 'orgForm.unitUpdated' : 'orgForm.unitCreated'));
            setEditing(null);
            reload();
          }}
        />
      ) : null}
    </>
  );
}

function OrgBranch({ node, depth, onEdit }: { node: OrgNode; depth: number; onEdit: ((edit: UnitEdit) => void) | null }) {
  const { t } = usePeopleTranslation();
  const { pick, other, otherLang } = useBilingual();
  const [open, setOpen] = useState(depth < 2);
  const name = pick(node.unit.name_ar, node.unit.name_en);
  const childrenId = `org-children-${node.unit.id}`;
  const hasChildren = node.children.length > 0;
  return (
    <li className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center gap-3 rounded-card border border-border bg-card px-4 py-3">
        {hasChildren ? (
          <button
            type="button"
            aria-expanded={open}
            aria-controls={childrenId}
            onClick={() => setOpen((value) => !value)}
            className="inline-flex size-(--control-height-sm) items-center justify-center rounded-input outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
          >
            <ChevronDownIcon className={cn('size-4 transition-transform', !open && 'ltr:-rotate-90 rtl:rotate-90')} aria-hidden="true" />
            <span className="sr-only">{name}</span>
          </button>
        ) : (
          <span className="inline-block size-(--control-height-sm)" aria-hidden="true" />
        )}
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="font-medium">{name}</span>
          <bdi lang={otherLang} className="text-xs text-muted-foreground">
            {other(node.unit.name_ar, node.unit.name_en)}
          </bdi>
        </div>
        <Link
          href={`${PEOPLE_PATHS.employees}?org_unit_id=${encodeURIComponent(node.unit.id)}`}
          className="inline-flex items-center gap-1.5 rounded-input text-sm text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
        >
          <UsersIcon className="size-4" aria-hidden="true" />
          <span aria-hidden="true">{t('org.employees', { n: node.unit.active_employee_count })}</span>
          <span className="sr-only">{t('org.showEmployees', { name })}</span>
        </Link>
        {onEdit ? (
          <div className="flex gap-1">
            <Button variant="ghost" size="sm" onClick={() => onEdit({ unit: null, parentId: node.unit.id })}>
              <PlusIcon aria-hidden="true" />
              <span aria-hidden="true">{t('orgForm.addChild')}</span>
              <span className="sr-only">{t('orgForm.addChildOf', { name })}</span>
            </Button>
            <Button variant="ghost" size="sm" onClick={() => onEdit({ unit: node.unit })}>
              <PencilIcon aria-hidden="true" />
              <span aria-hidden="true">{t('common.edit')}</span>
              <span className="sr-only">{t('orgForm.editNamed', { name })}</span>
            </Button>
          </div>
        ) : null}
      </div>
      {hasChildren && open ? (
        <ul id={childrenId} className="flex flex-col gap-2 border-s-2 border-border ps-6">
          {node.children.map((child) => (
            <OrgBranch key={child.unit.id} node={child} depth={depth + 1} onEdit={onEdit} />
          ))}
        </ul>
      ) : null}
    </li>
  );
}
