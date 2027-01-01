// Runs the built Worker with empty local databases, for the tests in tests/it.
// Usage: node test-server.mjs <port> <variables as JSON>
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { convertV4MiniflareOptions, Miniflare } from "miniflare";

const [port, variables] = [Number(process.argv[2]), JSON.parse(process.argv[3])];
const here = import.meta.dirname;
const { compatibility_date } = JSON.parse(readFileSync(join(here, "wrangler.jsonc"), "utf8").replace(/^\s*\/\/.*$/gm, ""));

const build = join(here, "build");
const files = readdirSync(build, { recursive: true }).filter((path) => /\.(m?js|wasm)$/.test(path) && !path.startsWith("."));
const options = convertV4MiniflareOptions({
  host: "127.0.0.1",
  port,
  modules: ["index.js", ...files.filter((path) => path !== "index.js")].map((path) => ({
    type: path.endsWith(".wasm") ? "CompiledWasm" : "ESModule",
    path: join(build, path),
  })),
  modulesRoot: build,
  compatibilityDate: compatibility_date,
  bindings: variables,
  d1Databases: ["DB"],
  r2Buckets: ["FILES"],
  kvNamespaces: ["CACHE"],
  // It writes the mails into files and sends nothing.
  email: { send_email: [{ name: "EMAIL" }] },
  unsafeTriggerHandlers: true,
});
const server = new Miniflare(options);
const database = await server.getD1Database("DB");
const migrations = join(here, "../migrations");
for (const name of readdirSync(migrations).sort()) {
  const statements = split(readFileSync(join(migrations, name), "utf8"));
  await database.batch(statements.map((statement) => database.prepare(statement)));
}
if (variables.READ_ONLY === "1") {
  const statements = split(readFileSync(join(here, "../tests/it/frozen.sql"), "utf8"));
  await database.batch(statements.map((statement) => database.prepare(statement)));
}
console.log("ready");

// The tests ask for the number of files with a line.
const bucket = await server.getR2Bucket("FILES");
createInterface({ input: process.stdin })
  .on("line", async () => console.log((await bucket.list()).objects.length))
  .on("close", () => server.dispose().then(() => process.exit()));

/** Each statement ends with a line that ends with ";". A trigger ends with "END;". */
function split(text) {
  const statements = [""];
  for (const line of text.split("\n").filter((line) => !line.trimStart().startsWith("--"))) {
    statements.push(`${statements.pop()}${line}\n`);
    const isTrigger = statements.at(-1).trimStart().startsWith("CREATE TRIGGER");
    if (isTrigger ? line === "END;" : line.endsWith(";")) statements.push("");
  }
  return statements.filter((statement) => statement.trim());
}
