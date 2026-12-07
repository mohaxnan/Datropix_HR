// Shared helpers for the design-system lint rules: find the string content of a node and split
// Tailwind class lists into tokens with their variants removed.

/** Stands in for `${expression}` so a template literal is checked as ONE string (`bg-[${v}]` → `bg-[__expr__]`). */
export const EXPRESSION_PLACEHOLDER = '__expr__';

/** Returns the static text of a string Literal or a whole TemplateLiteral, or null. */
export function stringValueOf(node) {
  if (node.type === 'Literal' && typeof node.value === 'string') return node.value;
  if (node.type === 'TemplateLiteral') {
    return node.quasis.map((quasi) => quasi.value.cooked ?? quasi.value.raw).join(EXPRESSION_PLACEHOLDER);
  }
  return null;
}

/** Index of the colon that ends the variant prefix (`md:`, `[&_svg]:`, `data-[state=open]:`), or -1. */
function lastVariantColon(token) {
  let depth = 0;
  let lastColon = -1;
  for (let index = 0; index < token.length; index += 1) {
    const char = token[index];
    if (char === '[' || char === '(') depth += 1;
    else if (char === ']' || char === ')') depth -= 1;
    else if (char === ':' && depth === 0) lastColon = index;
  }
  return lastColon;
}

/** Strips variants, `!` and a leading `-` (negative values). */
export function utilityOf(token) {
  return token
    .slice(lastVariantColon(token) + 1)
    .replace(/^!/, '')
    .replace(/!$/, '')
    .replace(/^-/, '');
}

/** The variant names of a token: `md:rtl:-translate-x-2` → ['md', 'rtl']. */
export function variantsOf(token) {
  const colon = lastVariantColon(token);
  return colon < 0 ? [] : token.slice(0, colon).split(':');
}

export function tokensOf(text) {
  return text.split(/\s+/).filter(Boolean);
}
