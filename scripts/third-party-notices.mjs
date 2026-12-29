// Writes THIRD-PARTY-NOTICES.md from the real dependency metadata:
// Rust crates (cargo metadata) and npm production packages (npm ls).
// Run again after changing dependencies:  node scripts/third-party-notices.mjs
import { execSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";

const run = (cmd) => execSync(cmd, { encoding: "utf8", maxBuffer: 256 * 1024 * 1024 });

// Rust: every crate in the resolved graph except our own.
const meta = JSON.parse(run("cargo metadata --format-version 1 --manifest-path src-tauri/Cargo.toml"));
const used = new Set(meta.resolve.nodes.map((n) => n.id));
const crates = meta.packages
  .filter((p) => p.source && used.has(p.id))
  .map((p) => ({ name: p.name, version: p.version, license: p.license || p.license_file || "see crate" }));

// npm: production dependencies, transitively.
const tree = JSON.parse(run("npm ls --omit=dev --all --json"));
const npm = new Map();
(function walk(deps = {}) {
  for (const [name, d] of Object.entries(deps)) {
    if (!d.version || npm.has(`${name}@${d.version}`)) continue;
    let license = "see package";
    try {
      const pkg = JSON.parse(readFileSync(`node_modules/${name}/package.json`, "utf8"));
      license = typeof pkg.license === "string" ? pkg.license : pkg.license?.type ?? license;
    } catch {}
    npm.set(`${name}@${d.version}`, { name, version: d.version, license });
    walk(d.dependencies);
  }
})(tree.dependencies);

const byName = (a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version);
const summary = (list) => {
  const counts = {};
  for (const p of list) counts[p.license] = (counts[p.license] ?? 0) + 1;
  return Object.entries(counts)
    .sort((a, b) => b[1] - a[1])
    .map(([l, n]) => `${l} (${n})`)
    .join(", ");
};
const table = (list) => ["| Package | Version | License |", "|---|---|---|", ...list.sort(byName).map((p) => `| ${p.name} | ${p.version} | ${p.license} |`)].join("\n");

const models = JSON.parse(readFileSync("src-tauri/voice-models.lock.json", "utf8"));
const modelList = (Array.isArray(models) ? models : models.models ?? []).map((m) => `- ${m.name ?? m.id}${m.url ? ` (${m.url})` : ""}`);

const out = `# Third-party notices

Black Cat is built on open-source software. This list is generated from the dependency metadata by \`scripts/third-party-notices.mjs\`; each package's own license file is the authoritative text.

## Speech models (downloaded on first use)

From the sherpa-onnx project releases (https://github.com/k2-fsa/sherpa-onnx). Each model has its own license on its upstream model card; check it before redistributing the model files.

${modelList.join("\n") || "- see src-tauri/voice-models.lock.json"}

## npm packages (${npm.size})

Licenses: ${summary([...npm.values()])}

${table([...npm.values()])}

## Rust crates (${crates.length})

Licenses: ${summary(crates)}

${table(crates)}
`;
writeFileSync("THIRD-PARTY-NOTICES.md", out);
console.log(`THIRD-PARTY-NOTICES.md: ${npm.size} npm packages, ${crates.length} crates, ${modelList.length} models`);
