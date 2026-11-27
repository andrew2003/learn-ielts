export interface ProgressBarProps {
  label: string;
  value?: number;
  max?: number;
}

/** A bar with a text name; without `value` it is the indeterminate form. */
export function ProgressBar({ label, value, max = 100 }: ProgressBarProps) {
  const known = value !== undefined;
  const clamped = known ? Math.min(Math.max(value, 0), max) : 0;
  const percent = known && max > 0 ? (clamped / max) * 100 : 0;
  return (
    <div
      className="ui-progress"
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={max}
      aria-valuenow={known ? clamped : undefined}
      data-indeterminate={known ? undefined : "true"}
    >
      <div className="ui-progress__fill" style={known ? { width: `${String(percent)}%` } : {}} />
    </div>
  );
}
