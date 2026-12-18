const KEY = "learn-ielts.welcome-shown";

const keyOf = (userId: string): string => `${KEY}.${userId}`;

function store(): Storage | null {
  try {
    return typeof sessionStorage === "undefined" ? null : sessionStorage;
  } catch {
    return null;
  }
}

/** The first run sends the learner from Home once per visit and per account; leaving it never traps. */
export function markWelcomeShown(userId: string): void {
  try {
    store()?.setItem(keyOf(userId), "1");
  } catch {
    // Without storage the redirect may happen again on the next visit to Home.
  }
}

export function welcomeWasShown(userId: string): boolean {
  try {
    return store()?.getItem(keyOf(userId)) === "1";
  } catch {
    return false;
  }
}
