import { clsx, type ClassValue } from 'clsx';
import { extendTailwindMerge } from 'tailwind-merge';

/** tailwind-merge taught our token radius names so `rounded-card` and `rounded-input` merge correctly. */
const mergeClasses = extendTailwindMerge({
  extend: { theme: { radius: ['card', 'input', 'badge'] } },
});

export function cn(...inputs: ClassValue[]): string {
  return mergeClasses(clsx(inputs));
}
