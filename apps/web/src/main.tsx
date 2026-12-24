import "@learn-ielts/ui/styles.css";
import "./app/shell.css";

import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./app/App";
import { registerServiceWorker } from "./sw/register";

export function start(doc: Document): void {
  const container = doc.getElementById("root");
  if (container === null) {
    throw new Error("Cannot start the app: the page has no element with id 'root'.");
  }
  createRoot(container).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}

start(document);
registerServiceWorker();
