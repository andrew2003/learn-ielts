import { APP_VERSION } from "../../app/app-name";
import type { DeviceInfo } from "../../api/client";

const BROWSERS: [RegExp, string][] = [
  [/Edg\//, "Edge"],
  [/OPR\//, "Opera"],
  [/Firefox\//, "Firefox"],
  [/Chrome\//, "Chrome"],
  [/Safari\//, "Safari"],
];

const SYSTEMS: [RegExp, string][] = [
  [/Android/, "Android"],
  [/iPhone|iPad|iPod/, "iOS"],
  [/Windows/, "Windows"],
  [/Mac OS X|Macintosh/, "macOS"],
  [/CrOS/, "ChromeOS"],
  [/Linux/, "Linux"],
];

function firstMatch(table: [RegExp, string][], agent: string, fallback: string): string {
  return table.find(([pattern]) => pattern.test(agent))?.[1] ?? fallback;
}

/** The name is data shown on the devices list, so it stays English in every language. */
export function describeDevice(userAgent: string): DeviceInfo {
  const browser = firstMatch(BROWSERS, userAgent, "Browser");
  const system = firstMatch(SYSTEMS, userAgent, "unknown system");
  return {
    name: `${browser} on ${system}`.slice(0, 100),
    platform: "web",
    app_version: APP_VERSION,
  };
}
