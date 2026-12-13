/**
 * Settings search (spec 08 §6.2, D5): a static, client-side index over the sections, links and keys the
 * caller may see. No API call; the same index can serve the assistant later.
 */

/** Arabic letter forms and tashkeel folded, Latin lower-cased (spec 08 §6.2 "Normalisation"). */
export function normalize(text: string): string {
  return text
    .normalize('NFKC')
    .replace(/[ً-ٰٟـ]/g, '') // tashkeel, superscript alef, tatweel
    .replace(/[أإآٱ]/g, 'ا')
    .replace(/ة/g, 'ه')
    .replace(/ى/g, 'ي')
    .replace(/ؤ/g, 'و')
    .replace(/ئ/g, 'ي')
    .toLowerCase()
    .replace(/[،,؛;.·›()«»"'/\\-]+/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

export type EntryKind = 'section' | 'setting';

export interface SearchEntry {
  readonly id: string;
  readonly kind: EntryKind;
  readonly label: string;
  /** "{section} › {group}" for a setting, the section name for a link. */
  readonly breadcrumb: string;
  readonly href: string;
  /** Search words: synonyms (Arabic and English), description. */
  readonly words: string;
}

interface Prepared {
  readonly entry: SearchEntry;
  readonly label: string;
  readonly words: string;
}

export interface SearchIndex {
  readonly entries: readonly Prepared[];
}

export function buildIndex(entries: readonly SearchEntry[]): SearchIndex {
  return {
    entries: entries.map((entry) => ({ entry, label: normalize(entry.label), words: normalize(entry.words) })),
  };
}

/**
 * Entries matching every word of `query`, best first: label starts with the query → label contains it →
 * a synonym contains it → the description; index order breaks ties.
 */
export function search(index: SearchIndex, query: string): SearchEntry[] {
  const q = normalize(query);
  if (!q) return [];
  const tokens = q.split(' ');
  const scored: Array<{ entry: SearchEntry; score: number; order: number }> = [];
  index.entries.forEach(({ entry, label, words }, order) => {
    const haystack = `${label} ${words}`;
    if (!tokens.every((token) => haystack.includes(token))) return;
    let score: number;
    if (label.startsWith(q)) score = 0;
    else if (label.includes(q)) score = 1;
    else if (tokens.every((token) => label.includes(token))) score = 2;
    else if (words.includes(q)) score = 3;
    else score = 4;
    scored.push({ entry, score, order });
  });
  return scored
    .sort((a, b) => a.score - b.score || a.order - b.order)
    .map(({ entry }) => entry);
}
