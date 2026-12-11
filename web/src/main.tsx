import '@fontsource/ibm-plex-sans-arabic/400.css';
import '@fontsource/ibm-plex-sans-arabic/500.css';
// Weights per design tokens: 400 body, 500 labels/nav, 600 headings (no 700).
import '@fontsource/ibm-plex-sans-arabic/600.css';
import '@fontsource/ibm-plex-mono/400.css';
import './styles/globals.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './app/App';
import { createI18n } from './app/i18n';
import { AppProviders } from './app/providers';
import { createWebApiClient } from './lib/api';

const rootElement = document.getElementById('root');
if (!rootElement) {
  throw new Error('Root element #root not found in index.html');
}

// `vite --mode mock`: synthetic data from the MSW handlers instead of the API (the branch and the
// msw import are removed from production builds, where MODE is "production").
const apiClient =
  import.meta.env.MODE === 'mock'
    ? (await import('./mocks/mockApiClient')).createDemoApiClient(window.location.origin)
    : createWebApiClient();

createRoot(rootElement).render(
  <StrictMode>
    <AppProviders i18n={createI18n()} apiClient={apiClient}>
      <App />
    </AppProviders>
  </StrictMode>,
);
