import { Icon } from "./Icon";
import type { IconName } from "./Icon";
import { VisuallyHidden } from "./VisuallyHidden";

export interface SegmentedOption<T extends string> {
  value: T;
  label: string;
  icon?: IconName;
  /** Keep the label for assistive technology but show only the icon. */
  hideLabel?: boolean;
  /** Full name for assistive technology when the visible label is an abbreviation. */
  accessibleName?: string;
}

export interface SegmentedControlProps<T extends string> {
  label: string;
  options: readonly SegmentedOption<T>[];
  value: T;
  onChange: (value: T) => void;
  name?: string;
}

let counter = 0;

export function SegmentedControl<T extends string>({
  label,
  options,
  value,
  onChange,
  name,
}: SegmentedControlProps<T>) {
  const group = name ?? `ui-segmented-${String((counter += 1))}`;
  return (
    <fieldset className="ui-segmented">
      <legend className="ui-visually-hidden">{label}</legend>
      {options.map((option) => (
        <label
          key={option.value}
          className="ui-segmented__option"
          data-selected={option.value === value ? "true" : undefined}
        >
          <input
            type="radio"
            name={group}
            value={option.value}
            aria-label={option.accessibleName}
            checked={option.value === value}
            onChange={() => {
              onChange(option.value);
            }}
          />
          {option.icon === undefined ? null : <Icon name={option.icon} />}
          {option.hideLabel === true ? (
            <VisuallyHidden>{option.label}</VisuallyHidden>
          ) : (
            <span>{option.label}</span>
          )}
        </label>
      ))}
    </fieldset>
  );
}
