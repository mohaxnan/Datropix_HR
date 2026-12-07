import { motion as motionTokens } from '@datropix/design-tokens';
import { motion } from 'motion/react';
import { useTranslation } from 'react-i18next';

/** Placeholder home. Real screens arrive with their own cards (Phase 2+). */
export function HomePage() {
  const { t } = useTranslation();
  return (
    <motion.section
      initial={{ opacity: 0, y: 8 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: motionTokens.durationMs.base / 1000, ease: motionTokens.easeOut }}
      className="rounded-card border border-border bg-card p-6 text-card-foreground"
      aria-labelledby="home-title"
    >
      <h1 id="home-title" className="text-2xl font-semibold">
        {t('home.title')}
      </h1>
      <p className="mt-2 text-muted-foreground">{t('home.subtitle')}</p>
    </motion.section>
  );
}
