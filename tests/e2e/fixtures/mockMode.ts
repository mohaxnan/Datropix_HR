// The web app in MOCK mode (`vite --mode mock`, T-0141): synthetic data from the MSW handlers inside the page,
// no API, a synthetic signed-in owner. Started by playwright.config.ts as a second web server on its own port.
export const MOCK_PORT = 5198;
export const MOCK_BASE_URL = `http://127.0.0.1:${MOCK_PORT}`;
