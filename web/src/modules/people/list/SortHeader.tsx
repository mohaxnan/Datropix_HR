import { ArrowDownIcon, ArrowUpDownIcon, ArrowUpIcon, LockIcon } from 'lucide-react';
import { cn } from '@/lib/utils';
import { thClasses } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';

/**
 * A column header that sorts (W1 §5): a button inside the `<th>`; `aria-sort` only on the sorted column.
 * `code` null = a plain header (this column cannot sort). `locked` = a protected column (D5): a lock, heard as text.
 */
export function SortHeader<S extends string>({
  label,
  sortLabel,
  code,
  order,
  onSort,
  locked = false,
  className,
}: {
  label: string;
  /** What the button says when the column sorts by something other than its heading. */
  sortLabel?: string;
  code: S | null;
  locked?: boolean;
  order: { sort: S; descending: boolean };
  onSort: (code: S) => void;
  className?: string;
}) {
  const { t } = usePeopleTranslation();
  if (!code) {
    return (
      <th scope="col" className={cn(thClasses, className)} title={locked ? t('list.colLocked') : undefined}>
        <span className="inline-flex items-center gap-1">
          {label}
          {locked ? (
            <>
              <LockIcon className="size-3.5 shrink-0" aria-hidden="true" />
              <span className="sr-only">{t('list.colLocked')}</span>
            </>
          ) : null}
        </span>
      </th>
    );
  }
  const sorted = order.sort === code;
  const Icon = !sorted ? ArrowUpDownIcon : order.descending ? ArrowDownIcon : ArrowUpIcon;
  return (
    <th scope="col" aria-sort={sorted ? (order.descending ? 'descending' : 'ascending') : undefined} className={cn(thClasses, 'py-1.5', className)}>
      <button
        type="button"
        aria-label={sortLabel ?? t('list.sort.by', { column: label })}
        title={sortLabel}
        onClick={() => onSort(code)}
        className="-mx-2 inline-flex min-h-11 items-center gap-1 rounded-input px-2 text-start font-medium outline-none hover:bg-accent hover:text-accent-foreground focus-visible:ring-2 focus-visible:ring-ring md:min-h-9"
      >
        {label}
        <Icon className={cn('size-3.5 shrink-0', !sorted && 'opacity-50')} aria-hidden="true" />
      </button>
    </th>
  );
}
