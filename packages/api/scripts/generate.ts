import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";
import { generatedFilePath, generatedRepoPath, specFilePath } from "../src/files.ts";
import { generateTypes } from "../src/generate.ts";
import { API_SERVICES } from "../src/services.ts";

for (const service of API_SERVICES) {
  const types = await generateTypes(readFileSync(specFilePath(service), "utf8"));
  const target = generatedFilePath(service);
  mkdirSync(dirname(target), { recursive: true });
  writeFileSync(target, types);
  console.log(`wrote ${generatedRepoPath(service)}`);
}
