/** Only the built app has a service worker; the dev server serves every file itself. */
export function registerServiceWorker(): void {
  if (import.meta.env.PROD && "serviceWorker" in navigator) {
    window.addEventListener("load", () => {
      // Without it the app still works online.
      void navigator.serviceWorker.register("/sw.js").catch(() => undefined);
    });
  }
}
