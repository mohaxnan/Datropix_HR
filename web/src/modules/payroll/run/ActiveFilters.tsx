import { XIcon } from 'lucide-react';
import type { RefObject } from 'react';
import { Button } from '@/components/ui/button';
import { usePayrollTranslation } from '../usePayrollTranslation';

/** What a list is filtered by now, each with its way out, under the tools of the list; the focus goes back to the filter button. */
export function ActiveFilters({
  active,
  onClear,
  clearLabel,
  button,
}: {
  active: ReadonlyArray<{ key: string; label: string; remove: () => void }>;
  /** All of them at once; absent where something else offers it. */
  onClear?: () => void;
  clearLabel: string;
  button: RefObject<HTMLButtonElement | null>;
}) {
  const { t } = usePayrollTranslation();
  if (active.length === 0) return null;
  return (
    <ul aria-label={t('view.active')} className="flex basis-full flex-wrap gap-2">
      {active.map(({ key, label, remove }) => (
        <li key={key}>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="max-w-full max-md:h-11"
            onClick={() => {
              remove();
              button.current?.focus();
            }}
          >
            <span className="sr-only">{t('view.remove')}</span> <span className="truncate">{label}</span>
            <XIcon aria-hidden="true" />
          </Button>
        </li>
      ))}
      {onClear ? (
        <li>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="max-md:h-11"
            onClick={() => {
              onClear();
              button.current?.focus();
            }}
          >
            {clearLabel}
          </Button>
        </li>
      ) : null}
    </ul>
  );
}
