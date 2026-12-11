// CSS lint for web/src: no literal colors/fonts/radius (tokens only) and logical properties only.
// Generated token CSS lives in packages/design-tokens and is not linted here.
// Fixture tests: lint-rules/stylelint-config.test.js (one bad case per rule).
const FOUR_VALUES = '/^\\S+\\s+\\S+\\s+\\S+\\s+\\S+$/';
const LEFT_OR_RIGHT = '/\\b(left|right)\\b/';
// A linear gradient at an angle other than 0/180 (vertical) has a horizontal part that does not flip in RTL.
const HORIZONTAL_GRADIENT_ANGLE = '/linear-gradient\\(\\s*(?!(0|180)deg\\b)-?[\\d.]+(deg|grad|rad|turn)\\b/';
// Exactly one token variable, nothing mixed in (`var(--font-sans), Tahoma` or `var(--radius-card) 3px` fail).
const ONE_FONT_TOKEN = '/^var\\(--font-[\\w-]+\\)$/';
const ONE_RADIUS_TOKEN = '/^var\\(--radius-[\\w-]+\\)$/';
const ONE_TOKEN = '/^var\\(--[\\w-]+\\)$/';

/** @type {import('stylelint').Config} */
export default {
  // Keycloak theme (T-0095): its hand-written CSS is linted like src/; the token/font CSS is generated.
  ignoreFiles: ['keycloak-theme/**/css/tokens.css', 'keycloak-theme/**/css/fonts.css'],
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
      // `left`/`right` also catches gradients `to right` / `to top left`.
      '/^(background|background-image|background-position|background-position-x|(-webkit-)?mask|(-webkit-)?mask-image|mask-position|border-image|border-image-source|list-style-image|object-position|transform-origin|perspective-origin)$/':
        [LEFT_OR_RIGHT, HORIZONTAL_GRADIENT_ANGLE],
      // Horizontal translation does not flip in RTL.
      transform: ['/translateX\\(/', '/translate3d\\(/', '/translate\\(/'],
    },
    'declaration-property-value-allowed-list': {
      'font-family': [ONE_FONT_TOKEN],
      // Every radius property, physical or logical (border-start-start-radius, ...), only via tokens.
      '/radius$/': [ONE_RADIUS_TOKEN, '0'],
      translate: [ONE_TOKEN, 'none', '0'],
    },
  },
};
