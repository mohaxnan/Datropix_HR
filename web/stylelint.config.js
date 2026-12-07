// CSS lint for web/src: no literal colors/fonts/radius (tokens only) and logical properties only.
// Generated token CSS lives in packages/design-tokens and is not linted here.
// Fixture tests: lint-rules/stylelint-config.test.js (one bad case per rule).
const FOUR_VALUES = '/^\\S+\\s+\\S+\\s+\\S+\\s+\\S+$/';
const LEFT_OR_RIGHT = '/\\b(left|right)\\b/';

/** @type {import('stylelint').Config} */
export default {
  rules: {
    'color-no-hex': true,
    'color-named': 'never',
    'function-disallowed-list': ['rgb', 'rgba', 'hsl', 'hsla', 'hwb', 'lab', 'lch', 'oklab', 'oklch', 'color-mix'],
    'property-disallowed-list': [
      '/^(margin|padding|scroll-margin|scroll-padding)-(left|right)$/',
      '/^(left|right)$/',
      '/^border-(left|right)(-.+)?$/',
      '/^border-(top|bottom)-(left|right)-radius$/',
      // The `font` shorthand can smuggle a literal family/size past the font-family rule.
      'font',
    ],
    'declaration-property-value-disallowed-list': {
      'text-align': ['left', 'right'],
      float: ['left', 'right'],
      clear: ['left', 'right'],
      // 4-value shorthands set left and right separately = physical; use the logical longhands.
      '/^(margin|padding|inset|scroll-margin|scroll-padding|border-width|border-color|border-style)$/': [FOUR_VALUES],
      '/^(background|background-position|background-position-x|mask|mask-position|object-position|transform-origin|perspective-origin)$/':
        [LEFT_OR_RIGHT],
      // Horizontal translation does not flip in RTL.
      transform: ['/translateX\\(/', '/translate3d\\(/', '/translate\\(/'],
    },
    'declaration-property-value-allowed-list': {
      'font-family': ['/^var\\(--font-/'],
      // Every radius property, physical or logical (border-start-start-radius, ...), only via tokens.
      '/radius$/': ['/^var\\(--radius-/', '0'],
      translate: ['/^var\\(/', 'none', '0'],
    },
  },
};
