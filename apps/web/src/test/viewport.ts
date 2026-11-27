type Listener = (event: { matches: boolean }) => void;

/** Make `matchMedia` answer width queries for a window of this width. */
export function setViewport(width: number): void {
  window.matchMedia = (query: string): MediaQueryList => {
    const min = /\(min-width:\s*(\d+)px\)/.exec(query);
    const max = /\(max-width:\s*(\d+)px\)/.exec(query);
    const matches =
      (min === null || width >= Number(min[1])) &&
      (max === null || width <= Number(max[1])) &&
      !/prefers-/.test(query);
    const listeners = new Set<Listener>();
    return {
      matches,
      media: query,
      onchange: null,
      addEventListener: (_type: string, listener: Listener) => listeners.add(listener),
      removeEventListener: (_type: string, listener: Listener) => listeners.delete(listener),
      addListener: () => undefined,
      removeListener: () => undefined,
      dispatchEvent: () => false,
    } as unknown as MediaQueryList;
  };
}
