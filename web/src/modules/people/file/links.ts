/** Tap to write or to call. */
export const mailHref = (address: string) => `mailto:${encodeURIComponent(address).replace('%40', '@')}`;
export const telHref = (phone: string, extension?: string | null) => `tel:${phone}${extension ? `;ext=${extension}` : ''}`;

export const contactLinkClasses =
  'inline-flex min-h-6 items-center gap-1.5 rounded-input text-sm text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring';
