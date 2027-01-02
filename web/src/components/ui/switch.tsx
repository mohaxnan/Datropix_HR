// shadcn/ui Switch (new-york), adapted: token colours, and the knob moves by alignment, so it follows the direction of the page.
import { Switch as SwitchPrimitive } from 'radix-ui';
import type { ComponentProps } from 'react';
import { useControlLook } from '@/lib/themeScope';
import { cn } from '@/lib/utils';

/** On / off with one tap: the knob stands at the start when off and at the end when on. Name it with a label. In the payroll settings an off one is white, with a thin border and a grey knob. */
export function Switch({ className, ...props }: ComponentProps<typeof SwitchPrimitive.Root>) {
  const look = useControlLook();
  return (
    <SwitchPrimitive.Root
      data-slot="switch"
      className={cn(
        'relative inline-flex h-5.5 w-10 shrink-0 cursor-pointer items-center justify-start rounded-badge bg-input px-0.75 outline-none transition-colors data-[state=checked]:justify-end data-[state=checked]:bg-primary focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background disabled:cursor-not-allowed disabled:opacity-60 after:absolute after:-inset-2.5',
        look === 'settings' && 'border border-input bg-card px-0.5 data-[state=checked]:border-primary',
        className,
      )}
      {...props}
    >
      <SwitchPrimitive.Thumb className={cn('size-4 rounded-badge bg-card', look === 'settings' && 'data-[state=unchecked]:bg-input')} />
    </SwitchPrimitive.Root>
  );
}
