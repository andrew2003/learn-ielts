export function formatDateTime(
  value: string,
  language: string,
  timeZone: string | undefined,
): string {
  const options: Intl.DateTimeFormatOptions = { dateStyle: "medium", timeStyle: "short" };
  if (timeZone !== undefined) {
    options.timeZone = timeZone;
  }
  try {
    return new Intl.DateTimeFormat(language, options).format(new Date(value));
  } catch {
    return new Intl.DateTimeFormat(language, { dateStyle: "medium", timeStyle: "short" }).format(
      new Date(value),
    );
  }
}

export function formatDuration(milliseconds: number): string {
  const total = Math.round(milliseconds / 1000);
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${String(minutes)}:${String(seconds).padStart(2, "0")}`;
}

export function formatDate(value: string, language: string, timeZone: string | undefined): string {
  const options: Intl.DateTimeFormatOptions = { dateStyle: "medium" };
  if (timeZone !== undefined) {
    options.timeZone = timeZone;
  }
  try {
    return new Intl.DateTimeFormat(language, options).format(new Date(value));
  } catch {
    return new Intl.DateTimeFormat(language, { dateStyle: "medium" }).format(new Date(value));
  }
}
