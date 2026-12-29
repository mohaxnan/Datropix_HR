import { Ltr } from '@/modules/approvals/approvalsUi';

export const headClasses = 'h-13 px-3.5 text-start text-sm font-semibold';
export const cellClasses = 'px-3.5 py-1.5 text-start align-middle';

/** A person in a table of the pay group settings: the first letter, the name, and his number under it. */
export function PersonCell({ name, code }: { name: string; code: string }) {
  return (
    <th scope="row" className={`${cellClasses} font-normal`}>
      <span className="flex items-center gap-2.5">
        <span className="flex size-7.5 shrink-0 items-center justify-center rounded-badge bg-chip-neutral text-control" aria-hidden="true">
          {[...name.trim()][0]}
        </span>
        <span className="min-w-0">
          <span className="block font-semibold wrap-anywhere">{name}</span>
          <span className="block text-control text-muted-foreground">
            <Ltr>{code}</Ltr>
          </span>
        </span>
      </span>
    </th>
  );
}
