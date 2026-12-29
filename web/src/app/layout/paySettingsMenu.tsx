import { deferredControl } from './deferredControl';
import { SideNav } from './SideNav';

// The menu of the payroll settings and its strings are not a part of the start-up JS: they load with those pages.
const load = () => import('@/modules/payroll/paySettings/SettingsMenu');

function MenuPlaceholder() {
  return <div aria-hidden="true" className="hidden w-68 shrink-0 border-e border-sidebar-border bg-sidebar md:block" />;
}

/** In the place of the side nav from `md` up. Without its code the side nav stays, so there is always a menu. */
export const PaySettingsMenu = deferredControl<{ currentPath: string }>(
  () => load().then((module) => module.SettingsMenu),
  <MenuPlaceholder />,
  <SideNav currentPath="" />,
);

/** Below `md`: the way back and the same menu as a drawer, above the page. */
export const PaySettingsBar = deferredControl<{ currentPath: string }>(
  () => load().then((module) => module.SettingsMenuBar),
  <div aria-hidden="true" className="mb-4 h-11 md:hidden" />,
);
