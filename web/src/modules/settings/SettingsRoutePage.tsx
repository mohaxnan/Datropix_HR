import { Suspense, lazy, useEffect } from 'react';
import { navigate, usePathname } from '@/app/router';
import { LoadingState } from '@/components/states';
import { SettingsSectionPage } from './SettingsSectionPage';
import { VIEW_SLUGS, isKeySection, sectionBySlug } from './settingsSections';

// The payroll sections are a part of the payroll settings, with their look and strings (T-0280 S1).
const PayComponentsPage = lazy(() => import('@/modules/payroll/paySettings/PaySections').then((module) => ({ default: module.PayComponentsPage })));
const EosSettingsPage = lazy(() => import('@/modules/payroll/paySettings/PaySections').then((module) => ({ default: module.EosSettingsPage })));
const AttendancePoliciesPage = lazy(() => import('@/modules/payroll/paySettings/PaySections').then((module) => ({ default: module.AttendancePoliciesPage })));
const PAY_PAGES = { 'pay-components': PayComponentsPage, eos: EosSettingsPage, payroll: AttendancePoliciesPage } as const;

const PREFIX = '/admin/settings/';

/**
 * `/admin/settings/<slug>`: a key section page, a rules view, or an alias of a section that lives
 * elsewhere (`/admin/settings/roles` → `/admin/roles`). An unknown slug goes back to the hub — old or
 * mistyped addresses never end on a dead page (spec 08 §4, D3).
 */
export function SettingsRoutePage() {
  const pathname = usePathname();
  const inside = pathname.startsWith(PREFIX);
  const slug = inside ? pathname.replace(/\/+$/, '').slice(PREFIX.length) : '';
  const def = sectionBySlug(slug);
  const ownPage = def && (isKeySection(def) || (VIEW_SLUGS as readonly string[]).includes(slug));
  // Outside the prefix: the redirect already happened, this page is on its way out.
  const target = !inside || ownPage ? null : (def?.href ?? '/admin/settings');

  useEffect(() => {
    if (target) navigate(target, { replace: true });
  }, [target]);

  if (!def || !ownPage) return <LoadingState />;
  const PayPage = Object.hasOwn(PAY_PAGES, slug) ? PAY_PAGES[slug as keyof typeof PAY_PAGES] : null;
  if (PayPage) {
    return (
      <Suspense fallback={<LoadingState />}>
        <PayPage def={def} />
      </Suspense>
    );
  }
  return <SettingsSectionPage def={def} />;
}
