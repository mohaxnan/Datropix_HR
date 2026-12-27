import { ChevronDownIcon, InfoIcon, SparklesIcon } from 'lucide-react';
import { useId, useMemo, useState } from 'react';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Field, Input, Select } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import {
  DEFAULT_REACH,
  type Draft,
  GRANT_REACHES,
  type GrantReach,
  type PermissionView,
  type TreeView,
  grantAll,
  groupPermissions,
  permissionVisible,
  reachMode,
  removeAll,
} from './rolesModel';
import { Badge, Ltr, SensitiveMark, useGroupLabel, usePermissionLabel, usePermissionNote } from './rolesUi';
import { useRolesTranslation } from './useRolesTranslation';

/**
 * The permission tree of a role (spec 06 §2.1): modules as disclosure groups (not `role="tree"`, §8.5),
 * a checkbox per permission and a reach per granted permission. Only reaches the server accepts are
 * offered: a non-scoped code shows its fixed reach as text with the reason (T-0145 decision 1).
 */
export function PermissionTree({
  catalog,
  draft,
  newCodes,
  editable,
  initialView,
  onChange,
}: {
  catalog: readonly PermissionView[];
  draft: Draft;
  newCodes: ReadonlySet<string>;
  editable: boolean;
  initialView: TreeView;
  onChange: (draft: Map<string, GrantReach>) => void;
}) {
  const { t } = useRolesTranslation();
  const label = usePermissionLabel();
  const groupLabel = useGroupLabel();
  const groups = useMemo(() => groupPermissions(catalog), [catalog]);
  const [query, setQuery] = useState('');
  const [view, setView] = useState<TreeView>(initialView);
  // Collapsed by default except modules with ≥1 grant (spec 06 §2.1).
  const [open, setOpen] = useState<ReadonlySet<string>>(
    () => new Set(groups.filter(({ permissions }) => permissions.some((p) => draft.has(p.code))).map(({ group }) => group)),
  );
  const filtering = query.trim() !== '' || view !== 'all';

  const visible = groups
    .map(({ group, permissions }) => ({
      group,
      permissions,
      shown: permissions.filter((permission) =>
        permissionVisible(permission, { view, query, draft, newCodes, label: label(permission.code) }),
      ),
    }))
    .filter(({ shown }) => shown.length > 0);

  function toggle(group: string) {
    setOpen((current) => {
      const next = new Set(current);
      if (next.has(group)) next.delete(group);
      else next.add(group);
      return next;
    });
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
        <Field label={t('tree.search')}>
          {(control) => <Input {...control} type="search" value={query} onChange={(event) => setQuery(event.target.value)} />}
        </Field>
        <Field label={t('tree.view.label')}>
          {(control) => (
            <Select {...control} value={view} onChange={(event) => setView(event.target.value as TreeView)}>
              {(['all', 'granted', 'notGranted', 'new'] as const).map((key) => (
                <option key={key} value={key}>
                  {t(`tree.view.${key}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <div className="flex flex-wrap items-end gap-2">
          <Button type="button" variant="outline" onClick={() => setOpen(new Set(groups.map(({ group }) => group)))}>
            {t('tree.expandAll')}
          </Button>
          <Button type="button" variant="outline" onClick={() => setOpen(new Set())}>
            {t('tree.collapseAll')}
          </Button>
        </div>
      </div>
      <p className="text-sm text-muted-foreground">{t('reach.help')}</p>

      {visible.length === 0 ? <p className="text-sm text-muted-foreground">{t('tree.noMatch')}</p> : null}
      <ul className="flex flex-col gap-3">
        {visible.map(({ group, permissions, shown }) => {
          const granted = permissions.filter((permission) => draft.has(permission.code)).length;
          // A search or filter opens the groups it found something in.
          const expanded = filtering || open.has(group);
          const anyScoped = permissions.some((permission) => permission.scoped);
          const name = groupLabel(group);
          const panelId = `tree-group-${group}`;
          return (
            <li key={group} className="rounded-card border border-border bg-card">
              <div className="flex flex-wrap items-center gap-2 p-2">
                <button
                  type="button"
                  aria-expanded={expanded}
                  aria-controls={panelId}
                  onClick={() => toggle(group)}
                  className="flex min-h-(--control-height) min-w-0 flex-1 items-center gap-2 rounded-input px-2 text-start font-semibold outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <ChevronDownIcon
                    className={cn('size-4 shrink-0 transition-transform', expanded ? '' : 'ltr:-rotate-90 rtl:rotate-90')}
                    aria-hidden="true"
                  />
                  <span className="min-w-0">{name}</span>
                  {/* On a phone the count goes to its own line (spec 06 §8.5). */}
                  <span className="basis-full text-sm font-normal text-muted-foreground sm:ms-auto sm:basis-auto">
                    {t('tree.count', { granted, total: permissions.length })}
                    {anyScoped ? null : ` · ${t('tree.flatGroup')}`}
                  </span>
                </button>
                {editable ? (
                  <div className="flex flex-wrap gap-2">
                    {anyScoped ? (
                      <DropdownMenu>
                        <DropdownMenuTrigger asChild>
                          <Button type="button" size="sm" variant="outline" aria-label={t('tree.grantAllIn', { group: name })}>
                            {t('tree.grantAll')}
                            <ChevronDownIcon aria-hidden="true" />
                          </Button>
                        </DropdownMenuTrigger>
                        <DropdownMenuContent align="end">
                          {GRANT_REACHES.map((reach) => (
                            <DropdownMenuItem key={reach} onSelect={() => onChange(grantAll(draft, permissions, reach))}>
                              {t('tree.grantAllWith', { reach: t(`reach.${reach}`) })}
                            </DropdownMenuItem>
                          ))}
                        </DropdownMenuContent>
                      </DropdownMenu>
                    ) : (
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        aria-label={t('tree.grantAllIn', { group: name })}
                        onClick={() => onChange(grantAll(draft, permissions, DEFAULT_REACH))}
                      >
                        {t('tree.grantAll')}
                      </Button>
                    )}
                    <Button
                      type="button"
                      size="sm"
                      variant="ghost"
                      aria-label={t('tree.removeAllIn', { group: name })}
                      onClick={() => onChange(removeAll(draft, permissions))}
                    >
                      {t('tree.removeAll')}
                    </Button>
                  </div>
                ) : null}
              </div>
              {expanded ? (
                <ul id={panelId} className="flex flex-col border-t border-border">
                  {shown.map((permission) => (
                    <PermissionRow
                      key={permission.code}
                      permission={permission}
                      reach={draft.get(permission.code) ?? null}
                      draft={draft}
                      isNew={newCodes.has(permission.code)}
                      editable={editable}
                      onChange={(reach) => {
                        const next = new Map(draft);
                        if (reach === null) next.delete(permission.code);
                        else next.set(permission.code, reach);
                        onChange(next);
                      }}
                    />
                  ))}
                </ul>
              ) : null}
            </li>
          );
        })}
      </ul>
    </div>
  );
}

function PermissionRow({
  permission,
  reach,
  draft,
  isNew,
  editable,
  onChange,
}: {
  permission: PermissionView;
  reach: GrantReach | null;
  draft: Draft;
  isNew: boolean;
  editable: boolean;
  onChange: (reach: GrantReach | null) => void;
}) {
  const { t } = useRolesTranslation();
  const label = usePermissionLabel();
  const noteOf = usePermissionNote();
  const [info, setInfo] = useState(false);
  const id = useId();
  const name = label(permission.code);
  const note = noteOf(permission.code);
  const mode = reachMode(permission);
  const granted = reach !== null;
  const missing = granted ? permission.requires.filter((code) => !draft.has(code)) : [];

  return (
    <li className="flex flex-col gap-2 border-b border-border px-4 py-3 last:border-b-0">
      <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
        <label htmlFor={`${id}-check`} className="flex min-h-11 min-w-0 flex-1 items-center gap-3 text-sm sm:min-h-(--control-height)">
          <input
            id={`${id}-check`}
            type="checkbox"
            className="size-4 shrink-0 accent-primary"
            // u708-7: what switching it off does to the company is read with the box.
            aria-describedby={note ? `${id}-note` : undefined}
            checked={granted}
            disabled={!editable}
            onChange={(event) => onChange(event.target.checked ? DEFAULT_REACH : null)}
          />
          <span className="min-w-0">
            {name}
            {permission.sensitive ? <SensitiveMark /> : null}
          </span>
          {isNew ? (
            <Badge tone="info" icon={SparklesIcon}>
              {t('tree.new')}
            </Badge>
          ) : null}
        </label>
        <div className="flex items-center gap-2 sm:w-72">
          <ReachControl mode={mode} reach={reach} name={name} editable={editable} onChange={onChange} />
          <Button
            type="button"
            size="icon"
            variant="ghost"
            aria-expanded={info}
            aria-controls={`${id}-info`}
            aria-label={t('tree.info', { permission: name })}
            onClick={() => setInfo((value) => !value)}
          >
            <InfoIcon aria-hidden="true" />
          </Button>
        </div>
      </div>
      {granted && permission.sensitive ? <p className="text-xs text-warning-fg">{t('sensitiveNote')}</p> : null}
      {note ? (
        <p id={`${id}-note`} className="text-xs text-muted-foreground">
          {note}
        </p>
      ) : null}
      {missing.length > 0 ? (
        <p className="text-xs text-muted-foreground">{t('tree.requiresMissing', { list: missing.map(label).join('، ') })}</p>
      ) : null}
      {info ? (
        <dl id={`${id}-info`} className="grid gap-x-4 gap-y-1 rounded-input bg-muted p-3 text-xs sm:grid-cols-2">
          <div>
            <dt className="font-medium">{t('tree.infoCode')}</dt>
            <dd>
              <Ltr>{permission.code}</Ltr>
            </dd>
          </div>
          <div>
            <dt className="font-medium">{t('tree.infoReach')}</dt>
            <dd>
              {mode === 'select'
                ? t('reach.help')
                : mode === 'self'
                  ? t('reach.ownOnlyHelp')
                  : mode === 'notYet'
                    ? t('reach.notYetHelp')
                    : t('reach.flatHelp')}
            </dd>
          </div>
          <div className="sm:col-span-2">
            <dt className="font-medium">{t('tree.infoRequires')}</dt>
            <dd>{permission.requires.length > 0 ? permission.requires.map(label).join('، ') : t('tree.infoRequiresNone')}</dd>
          </div>
          {permission.sensitive ? <dd className="sm:col-span-2">{t('sensitiveNote')}</dd> : null}
        </dl>
      ) : null}
      {mode === 'notYet' && granted ? <p className="text-xs text-muted-foreground">{t('reach.notYetHelp')}</p> : null}
    </li>
  );
}

/** The reach of one row: a select ONLY for scoped codes; a plain text for the rest (spec 06 §2.1). */
function ReachControl({
  mode,
  reach,
  name,
  editable,
  onChange,
}: {
  mode: ReturnType<typeof reachMode>;
  reach: GrantReach | null;
  name: string;
  editable: boolean;
  onChange: (reach: GrantReach | null) => void;
}) {
  const { t } = useRolesTranslation();
  if (mode === 'select') {
    if (reach === null) {
      return (
        <span className="flex-1 text-sm text-muted-foreground">
          {t('reach.label')}: <span aria-hidden="true">—</span>
          <span className="sr-only">{t('common.notSet')}</span>
        </span>
      );
    }
    return (
      <select
        aria-label={t('reach.aria', { permission: name })}
        className="h-(--control-height) w-full flex-1 rounded-input border border-input bg-card px-3 text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60"
        value={reach}
        disabled={!editable}
        onChange={(event) => onChange(event.target.value as GrantReach)}
      >
        {GRANT_REACHES.map((option) => (
          <option key={option} value={option}>
            {t(`reach.${option}`)}
          </option>
        ))}
      </select>
    );
  }
  const text = mode === 'self' ? t('reach.ownOnly') : mode === 'notYet' ? t('reach.notYet') : t('reach.flat');
  return <span className="flex-1 text-sm text-muted-foreground">{text}</span>;
}
