import { useId } from "react";
import type { InputHTMLAttributes, ReactNode, Ref } from "react";

import { Icon } from "./Icon";

export interface TextFieldProps extends Omit<InputHTMLAttributes<HTMLInputElement>, "id"> {
  label: ReactNode;
  hint?: ReactNode;
  error?: ReactNode;
  id?: string;
  ref?: Ref<HTMLInputElement>;
}

export function TextField({ label, hint, error, id, required, ref, ...rest }: TextFieldProps) {
  const generated = useId();
  const inputId = id ?? generated;
  const hintId = `${inputId}-hint`;
  const errorId = `${inputId}-error`;
  const hasError = error !== undefined && error !== null && error !== false;
  const hasHint = hint !== undefined && hint !== null;
  const describedBy = [hasHint ? hintId : null, hasError ? errorId : null]
    .filter(Boolean)
    .join(" ");
  return (
    <div className="ui-field">
      <label className="ui-field__label" htmlFor={inputId}>
        {label}
      </label>
      {hasHint ? (
        <div id={hintId} className="ui-field__hint">
          {hint}
        </div>
      ) : null}
      <input
        {...rest}
        ref={ref}
        id={inputId}
        className="ui-field__input"
        required={required}
        aria-required={required ? true : undefined}
        aria-invalid={hasError ? true : undefined}
        aria-describedby={describedBy === "" ? undefined : describedBy}
      />
      {hasError ? (
        <div id={errorId} className="ui-field__error">
          <Icon name="error" size={18} />
          <span>{error}</span>
        </div>
      ) : null}
    </div>
  );
}
