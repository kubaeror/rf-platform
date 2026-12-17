/**
 * Register the PWA service worker only for production builds. Fixture and
 * development builds skip registration so tests never install a worker, and a
 * failed registration is logged without affecting the SPA.
 */
export function registerServiceWorker(): void {
  if (!import.meta.env.PROD || import.meta.env.VITE_FIXTURE_MODE) {
    return
  }

  if (typeof navigator === 'undefined' || !('serviceWorker' in navigator)) {
    return
  }

  try {
    void navigator.serviceWorker.register('/sw.js').catch((error) => {
      console.warn('Nie udało się zarejestrować service workera.', error)
    })
  } catch (error) {
    console.warn('Nie udało się zarejestrować service workera.', error)
  }
}
