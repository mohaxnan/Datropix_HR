import type { Schemas } from '@datropix/api-client';
import { ChevronLeftIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { Link } from '@/app/router';
import { usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { type SectionDef, permissionKey } from './settingsSections';

export type SettingChanger = Schemas['SettingChanger'];

/** "Who changed it" in the active language; a user without an employee record → «مستخدم». */
export function useChangerName(): (changer: SettingChanger | null | undefined) => string {
  const { t, i18n } = useAdminTranslation();
  const english = i18n.language.startsWith('en');
  return (changer) => {
    if (!changer) return t('settings.history_by_system');
    const name = english ? changer.display_name_en ?? changer.display_name_ar : changer.display_name_ar ?? changer.display_name_en;
    return name ?? t('settings.someone');
  };
}

/** The chevron that points along the reading direction (› in English, ‹ in Arabic). */
export function ForwardChevron({ className = 'size-4' }: { className?: string }) {
  return <ChevronLeftIcon className={cn('shrink-0 ltr:rotate-180', className)} aria-hidden="true" />;
}

/** Label of the permission that changes a section (spec 08 §2.2 "controlled by"). */
export function usePermissionLabel(): (code: string) => string {
  const { t } = useAdminTranslation();
  return (code) => t(`hub.perm.${permissionKey(code)}`, { defaultValue: code });
}

/** Breadcrumb «الإعدادات › {section}», title, one-line purpose and actions of a section page. */
export function SectionHeader({ def, actions }: { def: SectionDef; actions?: ReactNode }) {
  const { t } = useAdminTranslation();
  const title = t(`hub.section.${def.section}`);
  return (
    <header className="mb-6 flex flex-col gap-3">
      <nav aria-label={t('settings.breadcrumb')}>
        <ol className="flex flex-wrap items-center gap-1 text-sm text-muted-foreground">
          <li>
            <Link href="/admin/settings" className="font-medium text-primary underline-offset-4 hover:underline">
              {t('settings.back')}
            </Link>
          </li>
          <li aria-hidden="true">
            <ForwardChevron className="size-3.5" />
          </li>
          <li aria-current="page" className="min-w-0 break-words">
            {title}
          </li>
        </ol>
      </nav>
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-1">
          <h1 className="text-2xl font-semibold break-words">{title}</h1>
          <p className="text-sm text-muted-foreground">{t(`hub.desc.${def.section}`)}</p>
        </div>
        {actions ? <div className="flex flex-wrap gap-2">{actions}</div> : null}
      </div>
    </header>
  );
}

/** "Related lists" rows at the end of a section (spec 08 §2.2 "Links to managed lists"). */
export function SectionLinks({ def }: { def: SectionDef }) {
  const { t } = useAdminTranslation();
  const { can } = usePermissions();
  const links = def.links.filter((link) => link.href !== `/admin/settings/${def.slug}` && (!link.needs || can(link.needs)));
  if (links.length === 0) return null;
  return (
    <section aria-labelledby="settings-links" className="mt-8 flex flex-col gap-2">
      <h2 id="settings-links" className="text-lg font-semibold">
        {t('settings.links')}
      </h2>
      <ul className="flex flex-col divide-y divide-border rounded-card border border-border bg-card">
        {links.map((link) => (
          <li key={link.id}>
            <Link
              href={link.href}
              className="flex min-h-11 items-center justify-between gap-3 px-4 py-2 text-sm font-medium outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
            >
              <span className="min-w-0 break-words">{t(`hub.link.${link.id}`)}</span>
              <ForwardChevron />
            </Link>
          </li>
        ))}
      </ul>
    </section>
  );
}
