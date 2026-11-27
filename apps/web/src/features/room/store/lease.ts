const keyOf = (userId: string, attemptId: string) => `learn-ielts:lease:${userId}:${attemptId}`;

/** The lease token belongs to one tab: it lives in `sessionStorage` and nowhere else. */
export function readLease(userId: string, attemptId: string): string | null {
  try {
    return sessionStorage.getItem(keyOf(userId, attemptId));
  } catch {
    return null;
  }
}

export function writeLease(userId: string, attemptId: string, token: string): void {
  try {
    sessionStorage.setItem(keyOf(userId, attemptId), token);
  } catch {
    /* A tab that cannot keep the token asks to continue again after a reload. */
  }
}

export function clearLease(userId: string, attemptId: string): void {
  try {
    sessionStorage.removeItem(keyOf(userId, attemptId));
  } catch {
    /* Nothing to clear. */
  }
}

export function clearUserLeases(userId: string): void {
  try {
    const prefix = `learn-ielts:lease:${userId}:`;
    for (let i = sessionStorage.length - 1; i >= 0; i -= 1) {
      const key = sessionStorage.key(i);
      if (key?.startsWith(prefix) === true) {
        sessionStorage.removeItem(key);
      }
    }
  } catch {
    /* Nothing to clear. */
  }
}
