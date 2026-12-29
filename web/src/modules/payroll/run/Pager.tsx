import { ChevronDownIcon, ChevronLeftIcon, ChevronRightIcon, ChevronUpIcon, ChevronsLeftIcon, ChevronsRightIcon, type LucideIcon } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuRadioGroup, DropdownMenuRadioItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { cn } from '@/lib/utils';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { PAGE_SIZES, type PageSize, pageCount, pageNumbers } from './runPageModel';

/** Under the old table: how many a page holds (the list opens upward), how many are shown, and the pages. */
export function Pager({
  size,
  page,
  shown,
  total,
  onSize,
  onPage,
}: {
  size: PageSize;
  page: number;
  /** Rows on this page. */
  shown: number;
  /** Everybody who matches, on all pages. */
  total: number;
  onSize: (next: PageSize) => void;
  onPage: (next: number) => void;
}) {
  const { t } = usePayrollTranslation();
  const pages = pageCount(total, size);
  const nameOf = (one: PageSize) => (one === 'all' ? t('runPage.pager.all') : String(one));
  const step = (label: string, to: number, Icon: LucideIcon) => {
    const closed = to < 1 || to > pages || to === page;
    return (
      // Not `disabled`: on the last page the button just pressed would lose the keyboard's place.
      <Button
        type="button"
        variant="ghost"
        size="icon"
        className="aria-disabled:cursor-default aria-disabled:opacity-50 max-md:size-11"
        aria-label={label}
        aria-disabled={closed || undefined}
        onClick={() => (closed ? undefined : onPage(to))}
      >
        <Icon className="ltr:rotate-180" aria-hidden="true" />
      </Button>
    );
  };
  return (
    <div className="mt-3 flex flex-wrap items-center justify-between gap-x-6 gap-y-3 text-sm">
      <div className="flex items-center gap-3">
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button type="button" variant="outline" className="min-w-18 justify-between max-md:h-11" aria-label={t('runPage.pager.sizeNow', { size: nameOf(size) })}>
              {nameOf(size)}
              <ChevronUpIcon className="hidden in-data-[state=closed]:block" aria-hidden="true" />
              <ChevronDownIcon className="hidden in-data-[state=open]:block" aria-hidden="true" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent side="top" align="start" className="min-w-24" aria-label={t('runPage.pager.size')}>
            <DropdownMenuRadioGroup value={String(size)} onValueChange={(value) => onSize(PAGE_SIZES.find((one) => String(one) === value) ?? size)}>
              {PAGE_SIZES.map((one) => (
                <DropdownMenuRadioItem key={one} value={String(one)}>
                  {nameOf(one)}
                </DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
          </DropdownMenuContent>
        </DropdownMenu>
        <p role="status" className="text-muted-foreground">
          {t('runPage.pager.shown')} <strong className="text-foreground">{shown}</strong> {t('runPage.pager.of')} <strong className="text-foreground">{total}</strong> {t('runPage.pager.people')}
        </p>
      </div>
      {pages > 1 ? (
        <nav aria-label={t('runPage.pager.label')} className="flex flex-wrap items-center gap-1">
          {step(t('runPage.pager.first'), 1, ChevronsRightIcon)}
          {step(t('runPage.pager.previous'), page - 1, ChevronRightIcon)}
          {pageNumbers(page, pages).map((one, index) =>
            one === null ? (
              <span key={`gap-${index}`} className="px-1 text-muted-foreground" aria-hidden="true">
                …
              </span>
            ) : (
              <Button
                key={one}
                type="button"
                variant="ghost"
                size="icon"
                aria-label={t('runPage.pager.page', { n: one })}
                aria-current={one === page ? 'page' : undefined}
                className={cn('max-md:size-11', one === page ? 'border border-foreground font-semibold' : 'text-muted-foreground')}
                onClick={() => onPage(one)}
              >
                {one}
              </Button>
            ),
          )}
          {step(t('runPage.pager.next'), page + 1, ChevronLeftIcon)}
          {step(t('runPage.pager.last'), pages, ChevronsLeftIcon)}
        </nav>
      ) : null}
    </div>
  );
}
