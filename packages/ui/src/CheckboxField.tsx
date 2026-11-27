import { useId } from "react";
import type { InputHTMLAttributes, ReactNode } from "react";

export interface CheckboxFieldProps extends Omit<
  InputHTMLAttributes<HTMLInputElement>,
  "id" | "type"
> {
  label: ReactNode;
  hint?: ReactNode;
  id?: string;
}

export function CheckboxField({ label, hint, id, ...rest }: CheckboxFieldProps) {
  const generated = useId();
  const inputId = id ?? generated;
  const hintId = `${inputId}-hint`;
  const hasHint = hint !== undefined && hint !== null;
  return (
    <div className="ui-checkbox">
      <input
        {...rest}
        id={inputId}
        type="checkbox"
        className="ui-checkbox__input"
        aria-describedby={hasHint ? hintId : undefined}
      />
      <label className="ui-checkbox__label" htmlFor={inputId}>
        {label}
      </label>
      {hasHint ? (
        <div id={hintId} className="ui-field__hint ui-checkbox__hint">
          {hint}
        </div>
      ) : null}
    </div>
  );
}
