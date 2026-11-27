import { useId } from "react";
import type { ReactNode, SelectHTMLAttributes } from "react";

import { Icon } from "./Icon";

export interface SelectFieldProps extends Omit<SelectHTMLAttributes<HTMLSelectElement>, "id"> {
  label: ReactNode;
  hint?: ReactNode;
  error?: ReactNode;
  id?: string;
}

export function SelectField({
  label,
  hint,
  error,
  id,
  required,
  children,
  ...rest
}: SelectFieldProps) {
  const generated = useId();
  const selectId = id ?? generated;
  const hintId = `${selectId}-hint`;
  const errorId = `${selectId}-error`;
  const hasError = error !== undefined && error !== null && error !== false;
  const hasHint = hint !== undefined && hint !== null;
  const describedBy = [hasHint ? hintId : null, hasError ? errorId : null]
    .filter(Boolean)
    .join(" ");
  return (
    <div className="ui-field">
      <label className="ui-field__label" htmlFor={selectId}>
        {label}
      </label>
      {hasHint ? (
        <div id={hintId} className="ui-field__hint">
          {hint}
        </div>
      ) : null}
      <select
        {...rest}
        id={selectId}
        className="ui-field__input"
        required={required}
        aria-required={required ? true : undefined}
        aria-invalid={hasError ? true : undefined}
        aria-describedby={describedBy === "" ? undefined : describedBy}
      >
        {children}
      </select>
      {hasError ? (
        <div id={errorId} className="ui-field__error">
          <Icon name="error" size={18} />
          <span>{error}</span>
        </div>
      ) : null}
    </div>
  );
}
