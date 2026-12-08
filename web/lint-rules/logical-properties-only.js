// Forbids physical (left/right) direction in UI code. Arabic RTL is the default, so every
// horizontal position must be logical: ms/me, ps/pe, start/end, border-s/e, rounded-s/e, text-start/end.
// Things that do not flip in RTL — horizontal translation (`translate-x-*`) and horizontal gradients
// (`bg-linear-to-r`, `bg-linear-45`) — are allowed only when the class string states BOTH directions:
// an `rtl:` token plus an `ltr:` token or an unprefixed base (`translate-x-2 rtl:-translate-x-2`).
// The CSS-function forms (`translateX()`, `linear-gradient(to right …)`) are always rejected in JS strings.
import { stringValueOf, tokensOf, utilityOf, variantsOf } from './class-tokens.js';

const PHYSICAL_UTILITY =
  /^(?:m[lr]|p[lr]|scroll-m[lr]|scroll-p[lr]|left|right|border-[lr]|rounded-(?:[lr]|tl|tr|bl|br)|text-(?:left|right)|float-(?:left|right)|clear-(?:left|right)|origin-(?:left|right|(?:top|bottom)-(?:left|right))|bg-(?:left|right|(?:top|bottom)-(?:left|right))|space-x-reverse|divide-x-reverse)(?:-|$)/;

/** Utilities whose horizontal direction must be stated for both rtl and ltr. */
const NEEDS_BOTH_DIRECTIONS = [
  { kind: 'translate', pattern: /^translate-x-/ },
  // Gradient towards a side or corner with a horizontal part, or an angle other than 0/180 (vertical).
  {
    kind: 'gradient',
    pattern: /^bg-(?:linear|gradient)-to-(?:l|r|tl|tr|bl|br)$|^bg-linear-(?!(?:0|180)$)\d+$/,
  },
];

const TRANSLATE_X_FUNCTION = /\btranslate(?:X|3d)?\(/;
const HORIZONTAL_GRADIENT_FUNCTION =
  /linear-gradient\(\s*(?:to\s+(?:(?:top|bottom)\s+)?(?:left|right)\b|(?!(?:0|180)deg\b)-?[\d.]+(?:deg|grad|rad|turn)\b)/;

const PHYSICAL_STYLE_KEY =
  /^(?:(?:margin|padding|scrollMargin|scrollPadding|border)(?:Left|Right)\w*|left|right|border(?:Top|Bottom)(?:Left|Right)Radius)$/;

const SUGGESTION =
  'use logical alternatives (ms-/me-, ps-/pe-, start-/end-, border-s/e, rounded-s/e, text-start/end, marginInlineStart, insetInlineStart).';

function directionOfToken(token) {
  const variants = variantsOf(token);
  if (variants.includes('rtl')) return 'rtl';
  if (variants.includes('ltr')) return 'ltr';
  return 'plain';
}

/** @type {import('eslint').Rule.RuleModule} */
export default {
  meta: {
    type: 'problem',
    docs: { description: 'Disallow physical left/right CSS in favor of logical properties (RTL-first).' },
    schema: [],
    messages: {
      utility: 'Physical direction class "{{token}}" breaks RTL; {{suggestion}}',
      styleKey: 'Physical style property "{{key}}" breaks RTL; {{suggestion}}',
      translate:
        'Horizontal translation "{{token}}" does not flip in RTL; state both directions (e.g. "ltr:translate-x-2 rtl:-translate-x-2").',
      gradient:
        'Horizontal gradient "{{token}}" does not flip in RTL; use a vertical gradient (bg-linear-to-b) or state both directions (e.g. "ltr:bg-linear-to-r rtl:bg-linear-to-l").',
      translateFunction: 'translateX()/translate() does not flip in RTL; use a logical utility with rtl:/ltr: variants.',
      gradientFunction:
        'linear-gradient() towards left/right or at a horizontal angle does not flip in RTL; use a gradient utility with rtl:/ltr: variants.',
    },
  },
  create(context) {
    function checkBothDirections(node, tokens) {
      for (const { kind, pattern } of NEEDS_BOTH_DIRECTIONS) {
        const matching = tokens.filter((token) => pattern.test(utilityOf(token)));
        if (matching.length === 0) continue;
        const directions = new Set(matching.map(directionOfToken));
        const complete = directions.has('rtl') && (directions.has('ltr') || directions.has('plain'));
        if (complete) continue;
        for (const token of matching) context.report({ node, messageId: kind, data: { token } });
      }
    }

    function checkString(node) {
      const text = stringValueOf(node);
      if (text === null) return;
      if (TRANSLATE_X_FUNCTION.test(text)) context.report({ node, messageId: 'translateFunction' });
      if (HORIZONTAL_GRADIENT_FUNCTION.test(text)) context.report({ node, messageId: 'gradientFunction' });
      const tokens = tokensOf(text);
      for (const token of tokens) {
        if (PHYSICAL_UTILITY.test(utilityOf(token))) {
          context.report({ node, messageId: 'utility', data: { token, suggestion: SUGGESTION } });
        }
      }
      checkBothDirections(node, tokens);
    }

    return {
      Literal: checkString,
      TemplateLiteral: checkString,
      Property(node) {
        const key = node.key.type === 'Identifier' ? node.key.name : stringValueOf(node.key);
        if (key && PHYSICAL_STYLE_KEY.test(key)) {
          context.report({ node: node.key, messageId: 'styleKey', data: { key, suggestion: SUGGESTION } });
        }
      },
    };
  },
};
