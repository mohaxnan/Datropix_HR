// Forbids physical (left/right) direction in UI code. Arabic RTL is the default, so every
// horizontal position must be logical: ms/me, ps/pe, start/end, border-s/e, rounded-s/e, text-start/end.
// Horizontal translation (`translate-x-*`, `translateX()`) does not flip in RTL: it is allowed only as an
// explicit `rtl:`/`ltr:` pair in the same class string, so the author states both directions.
import { stringValueOf, tokensOf, utilityOf, variantsOf } from './class-tokens.js';

const PHYSICAL_UTILITY =
  /^(?:m[lr]|p[lr]|scroll-m[lr]|scroll-p[lr]|left|right|border-[lr]|rounded-(?:[lr]|tl|tr|bl|br)|text-(?:left|right)|float-(?:left|right)|clear-(?:left|right)|origin-(?:left|right|(?:top|bottom)-(?:left|right))|bg-(?:left|right|(?:top|bottom)-(?:left|right))|space-x-reverse|divide-x-reverse)(?:-|$)/;

const HORIZONTAL_TRANSLATE = /^translate-x-/;
const TRANSLATE_X_FUNCTION = /\btranslate(?:X|3d)?\(/;

const PHYSICAL_STYLE_KEY =
  /^(?:(?:margin|padding|scrollMargin|scrollPadding|border)(?:Left|Right)\w*|left|right|border(?:Top|Bottom)(?:Left|Right)Radius)$/;

const SUGGESTION =
  'use logical alternatives (ms-/me-, ps-/pe-, start-/end-, border-s/e, rounded-s/e, text-start/end, marginInlineStart, insetInlineStart).';

function isDirectional(token) {
  const variants = variantsOf(token);
  return variants.includes('rtl') || variants.includes('ltr');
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
        'Horizontal translation "{{token}}" does not flip in RTL; pair it with an explicit rtl:/ltr: variant (e.g. "ltr:translate-x-2 rtl:-translate-x-2").',
      translateFunction: 'translateX()/translate() does not flip in RTL; use a logical utility with rtl:/ltr: variants.',
    },
  },
  create(context) {
    function checkString(node) {
      const text = stringValueOf(node);
      if (text === null) return;
      if (TRANSLATE_X_FUNCTION.test(text)) {
        context.report({ node, messageId: 'translateFunction' });
      }
      const tokens = tokensOf(text);
      const hasDirectionalTranslate = tokens.some(
        (token) => HORIZONTAL_TRANSLATE.test(utilityOf(token)) && isDirectional(token),
      );
      for (const token of tokens) {
        const utility = utilityOf(token);
        if (PHYSICAL_UTILITY.test(utility)) {
          context.report({ node, messageId: 'utility', data: { token, suggestion: SUGGESTION } });
        } else if (HORIZONTAL_TRANSLATE.test(utility) && !isDirectional(token) && !hasDirectionalTranslate) {
          context.report({ node, messageId: 'translate', data: { token } });
        }
      }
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
