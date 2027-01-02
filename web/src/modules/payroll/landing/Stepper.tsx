import { CheckIcon } from 'lucide-react';
import type { Ref } from 'react';
import { cn } from '@/lib/utils';
import { usePayrollTranslation } from '../usePayrollTranslation';

/** Where the reader is on a way of several steps. */
export function Stepper({ names, current, label }: { names: readonly string[]; current: number; /** What the steps are of; without it a new pay group. */ label?: string }) {
  const { t } = usePayrollTranslation();
  return (
    <ol aria-label={label ?? t('landing.create.steps')} className="mt-9 mb-9 flex flex-wrap items-center justify-center gap-2.5 border-b border-border pb-4.5">
      {names.map((name, index) => (
        <li key={name} aria-current={index === current ? 'step' : undefined} className="flex items-center gap-2.5 text-sm">
          {index > 0 ? <span className={cn('h-0.5 w-10 bg-border', /* They do not fit in one line there. */ names.length > 3 && 'max-sm:hidden')} aria-hidden="true" /> : null}
          <span className="flex items-center gap-2">
            <span className={cn('inline-flex size-6.5 items-center justify-center rounded-badge text-control', index <= current ? 'bg-primary text-primary-foreground' : 'bg-chip-neutral')} aria-hidden={index < current || undefined}>
              {index < current ? <CheckIcon className="size-3.5" /> : index + 1}
            </span>
            <span className={index === current ? 'font-semibold' : 'text-muted-foreground'}>{name}</span>
            {index < current ? <span className="sr-only">({t('landing.create.stepDone')})</span> : null}
          </span>
        </li>
      ))}
    </ol>
  );
}

/** What a step is for. */
export function StepHead({ title, text, headingRef }: { title: string; text: string; headingRef?: Ref<HTMLHeadingElement> }) {
  return (
    <div className="mb-2 text-center">
      <h2 ref={headingRef} tabIndex={headingRef ? -1 : undefined} className="text-xl font-semibold wrap-anywhere outline-none">{title}</h2>
      <p className="text-sm text-muted-foreground">{text}</p>
    </div>
  );
}
