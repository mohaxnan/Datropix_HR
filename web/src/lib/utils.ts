import { clsx, type ClassValue } from 'clsx';
import { extendTailwindMerge } from 'tailwind-merge';

/** tailwind-merge taught our token names, so `rounded-card` / `rounded-input` and `text-control` (a size, not a colour) merge correctly. */
const mergeClasses = extendTailwindMerge({
  extend: { theme: { radius: ['card', 'input', 'badge'], text: ['control'] } },
});

export function cn(...inputs: ClassValue[]): string {
  return mergeClasses(clsx(inputs));
}
