// Forbids design values outside @datropix/design-tokens:
// - color literals (hex, rgb(), hsl(), oklch(), ...) in any string or template literal;
// - Tailwind arbitrary values like `bg-[#fff]`, `rounded-[3px]`, `font-[Tahoma]`, `[color:red]`, `bg-[${v}]`;
// - Tailwind DEFAULT palette colors (`text-red-500`, `bg-white`): the palette is reset, so they would
//   silently produce no CSS — fail loudly instead;
// - inline `style={{…}}` values that are not design tokens. Allowed: `var(--token)` strings, and custom
//   properties (`'--progress': value`) that a token-aware utility consumes (`w-(--progress)`).
// Allowed: token utilities (`bg-primary`) and CSS-variable shorthands (`w-(--sidebar-width)`).
import { stringValueOf, tokensOf, utilityOf } from './class-tokens.js';

const HEX_COLOR = /(?:^|[^\w&#/])#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})(?![\w-])/i;
const COLOR_FUNCTION = /\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color-mix)\(/i;
/** `utility-[value]` (arbitrary value) or `[property:value]` (arbitrary property). */
const ARBITRARY_VALUE = /^[a-z][\w-]*-\[[^\]]+\]$|^\[[a-z-]+:[^\]]+\]$/i;

const PALETTE_NAMES =
  'slate|gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose';
const COLOR_UTILITY_PREFIX =
  'bg|text|border(?:-[xytbse])?|ring(?:-offset)?|outline|fill|stroke|from|via|to|decoration|accent|caret|shadow|divide|placeholder|inset-shadow|inset-ring';
const DEFAULT_PALETTE_COLOR = new RegExp(
  `^(?:${COLOR_UTILITY_PREFIX})-(?:(?:${PALETTE_NAMES})-\\d{2,3}|black|white)(?:\\/\\d+)?$`,
);

const TOKEN_VARIABLE = /^var\(--[\w-]+\)$/;

function propertyKeyOf(property) {
  if (property.key.type === 'Identifier') return property.key.name;
  return stringValueOf(property.key);
}

/** @type {import('eslint').Rule.RuleModule} */
export default {
  meta: {
    type: 'problem',
    docs: { description: 'Disallow hard-coded colors, arbitrary values, default palette and inline style literals.' },
    schema: [],
    messages: {
      color: 'Hard-coded color in "{{text}}": add a semantic token in packages/design-tokens and use its utility.',
      arbitrary:
        'Arbitrary value "{{token}}": use a design-token utility, or a CSS variable shorthand like w-(--token).',
      palette:
        '"{{token}}" is a Tailwind default palette color, which does not exist here (palette reset); use a semantic token utility (bg-primary, text-danger-fg, ...).',
      inlineStyle:
        'Inline style must be an object literal of design tokens: use `var(--token)` values or custom properties (`--name`).',
      inlineStyleValue:
        'Inline style "{{key}}" has a hard-coded value; use a token utility class, `var(--token)`, or set a custom property (`--name`) consumed by a utility.',
    },
  },
  create(context) {
    function isHrefOrId(node) {
      const parent = node.parent;
      return (
        parent?.type === 'JSXAttribute' && parent.name.type === 'JSXIdentifier' && ['href', 'id'].includes(parent.name.name)
      );
    }

    function checkString(node) {
      const text = stringValueOf(node);
      if (text === null || isHrefOrId(node)) return;
      if (HEX_COLOR.test(text) || COLOR_FUNCTION.test(text)) {
        context.report({ node, messageId: 'color', data: { text: text.slice(0, 60) } });
      }
      for (const token of tokensOf(text)) {
        const utility = utilityOf(token);
        if (ARBITRARY_VALUE.test(utility)) {
          context.report({ node, messageId: 'arbitrary', data: { token } });
        } else if (DEFAULT_PALETTE_COLOR.test(utility)) {
          context.report({ node, messageId: 'palette', data: { token } });
        }
      }
    }

    function checkInlineStyle(attribute) {
      if (attribute.name.type !== 'JSXIdentifier' || attribute.name.name !== 'style') return;
      const expression = attribute.value?.type === 'JSXExpressionContainer' ? attribute.value.expression : null;
      if (expression?.type !== 'ObjectExpression') {
        context.report({ node: attribute, messageId: 'inlineStyle' });
        return;
      }
      for (const property of expression.properties) {
        if (property.type !== 'Property') {
          context.report({ node: property, messageId: 'inlineStyle' });
          continue;
        }
        const key = propertyKeyOf(property) ?? '?';
        if (key.startsWith('--')) continue;
        const value = property.value;
        const isTokenVariable = value.type === 'Literal' && typeof value.value === 'string' && TOKEN_VARIABLE.test(value.value);
        if (!isTokenVariable) {
          context.report({ node: property.key, messageId: 'inlineStyleValue', data: { key } });
        }
      }
    }

    return { Literal: checkString, TemplateLiteral: checkString, JSXAttribute: checkInlineStyle };
  },
};
