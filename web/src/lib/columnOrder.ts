// The shown columns of a table as a list of ids in their order (T-0201, T-0210).

/** Shows a column at its standard place among the others, or hides it. */
export function withColumn<Id extends string>(columns: readonly Id[], id: Id, on: boolean, offered: readonly Id[]): Id[] {
  const rest = columns.filter((one) => one !== id);
  if (!on) return rest;
  const after = rest.findIndex((one) => offered.indexOf(one) > offered.indexOf(id));
  return after < 0 ? [...rest, id] : [...rest.slice(0, after), id, ...rest.slice(after)];
}

/** Moves a column one place; a remembered column that is not offered now is jumped over. */
export function movedColumn<Id extends string>(columns: readonly Id[], id: Id, step: 1 | -1, offered: readonly Id[]): Id[] {
  const visible = columns.filter((one) => offered.includes(one));
  const neighbour = visible[visible.indexOf(id) + step];
  if (!visible.includes(id) || !neighbour) return [...columns];
  const rest = columns.filter((one) => one !== id);
  rest.splice(rest.indexOf(neighbour) + (step === 1 ? 1 : 0), 0, id);
  return rest;
}
