import { useId, useRef } from "react";
import type { KeyboardEvent, ReactNode } from "react";

export interface TabItem<T extends string> {
  value: T;
  label: string;
  panel: ReactNode;
}

export interface TabsProps<T extends string> {
  label: string;
  tabs: readonly TabItem<T>[];
  value: T;
  onChange: (value: T) => void;
}

/** WAI-ARIA tabs. Every panel stays in the page, so what a panel holds keeps running while it is hidden. */
export function Tabs<T extends string>({ label, tabs, value, onChange }: TabsProps<T>) {
  const base = useId();
  const buttons = useRef(new Map<T, HTMLButtonElement>());
  const idOf = (kind: "tab" | "panel", tab: T) => `${base}-${kind}-${tab}`;

  const move = (target: TabItem<T> | undefined) => {
    if (target === undefined) {
      return;
    }
    onChange(target.value);
    buttons.current.get(target.value)?.focus();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>, index: number) => {
    const last = tabs.length - 1;
    const targets: Record<string, number> = {
      ArrowRight: index === last ? 0 : index + 1,
      ArrowLeft: index === 0 ? last : index - 1,
      Home: 0,
      End: last,
    };
    const next = targets[event.key];
    if (next === undefined) {
      return;
    }
    event.preventDefault();
    move(tabs[next]);
  };

  return (
    <div className="ui-tabs">
      <div role="tablist" aria-label={label} className="ui-tabs__list">
        {tabs.map((tab, index) => {
          const selected = tab.value === value;
          return (
            <button
              key={tab.value}
              ref={(node) => {
                if (node === null) {
                  buttons.current.delete(tab.value);
                } else {
                  buttons.current.set(tab.value, node);
                }
              }}
              type="button"
              role="tab"
              id={idOf("tab", tab.value)}
              aria-selected={selected}
              aria-controls={idOf("panel", tab.value)}
              tabIndex={selected ? 0 : -1}
              className="ui-tabs__tab"
              onClick={() => {
                onChange(tab.value);
              }}
              onKeyDown={(event) => {
                onKeyDown(event, index);
              }}
            >
              {tab.label}
            </button>
          );
        })}
      </div>
      {tabs.map((tab) => (
        <div
          key={tab.value}
          role="tabpanel"
          id={idOf("panel", tab.value)}
          aria-labelledby={idOf("tab", tab.value)}
          hidden={tab.value !== value}
          className="ui-tabs__panel"
        >
          {tab.panel}
        </div>
      ))}
    </div>
  );
}
