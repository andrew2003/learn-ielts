import { expect, test } from "vitest";

import { precacheList } from "./plugin";
import { strategyFor } from "./strategy";

const ORIGIN = "https://app.example.test";
const FILES = ["/index.html", "/prefs-init.js", "/assets/index-abc.js"];

const decide = (path: string, init: { method?: string; mode?: string } = {}) =>
  strategyFor(
    {
      url: new URL(path, ORIGIN).href,
      method: init.method ?? "GET",
      mode: init.mode ?? "no-cors",
    },
    ORIGIN,
    FILES,
  );

test("sw_never_handles_api_or_other_origins", () => {
  expect(decide("/api/v1/me")).toBe("passthrough");
  expect(decide("/api/v1/sync/pack")).toBe("passthrough");
  expect(decide("/api/v1/me", { mode: "navigate" })).toBe("passthrough");
  expect(decide("https://media.example.test/a.mp3?sig=1")).toBe("passthrough");
  expect(decide("https://media.example.test/assets/index-abc.js")).toBe("passthrough");
  expect(decide("/assets/index-abc.js", { method: "POST" })).toBe("passthrough");
  expect(decide("/vocabulary/review", { method: "POST", mode: "navigate" })).toBe("passthrough");
  expect(decide("/vocabulary/review", { mode: "navigate" })).toBe("navigate");
  expect(decide("/assets/index-abc.js")).toBe("asset");
  expect(decide("/prefs-init.js")).toBe("asset");
  expect(decide("/somewhere-else.json")).toBe("passthrough");
});

test("f13_r02_the_precache_list_holds_the_lazy_chunks", () => {
  const emitted = [
    "index.html",
    "assets/index-a1.js",
    "assets/RoomPage-b2.js",
    "assets/ResultPage-c3.js",
    "assets/index-d4.css",
    "assets/index-a1.js.map",
    "sw.js",
  ];
  expect(precacheList(emitted, ["prefs-init.js"])).toEqual([
    "/assets/ResultPage-c3.js",
    "/assets/RoomPage-b2.js",
    "/assets/index-a1.js",
    "/assets/index-d4.css",
    "/index.html",
    "/prefs-init.js",
  ]);
});
