/**
 * Appends a fetched page to a cursor list, skipping rows already shown (by `id`). A row the user created
 * on this screen is added locally and can come back again in a later page — it must not show twice.
 */
export function appendUnique<T extends { id: string }>(current: readonly T[], page: readonly T[]): T[] {
  const seen = new Set(current.map((item) => item.id));
  return [...current, ...page.filter((item) => !seen.has(item.id))];
}
