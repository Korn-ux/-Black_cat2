// Release a new version: bump, build + sign, write latest.json, publish.
//   node scripts/release.mjs 0.1.2 "What's new"
// Needs the signing key at %USERPROFILE%\.tauri\black-cat.key (back it up!).
// Publishes to the public releases repo with the GitHub CLI (gh) when it is
// installed and logged in; otherwise prints the files to upload by hand.
import { execSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync, mkdirSync, copyFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const RELEASES_REPO = "Korn-ux/-Black_cat2";
const KEY = join(homedir(), ".tauri", "black-cat.key");
const [version, notes = ""] = process.argv.slice(2);

const sh = (cmd, env) => execSync(cmd, { stdio: "inherit", env: { ...process.env, ...env } });
const fail = (msg) => {
  console.error(`✕ ${msg}`);
  process.exit(1);
};

if (!/^\d+\.\d+\.\d+$/.test(version ?? "")) fail('usage: node scripts/release.mjs <x.y.z> "notes"');
if (!existsSync(KEY)) fail(`signing key not found: ${KEY}`);

// 1. Bump the version everywhere it lives.
const pkg = JSON.parse(readFileSync("package.json", "utf8"));
const newer = (a, b) => a.split(".").map(Number).reduce((r, n, i) => r || n - b.split(".").map(Number)[i], 0) > 0;
if (!newer(version, pkg.version)) fail(`${version} is not newer than ${pkg.version}`);
pkg.version = version;
writeFileSync("package.json", JSON.stringify(pkg, null, 2) + "\n");
const conf = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
conf.version = version;
writeFileSync("src-tauri/tauri.conf.json", JSON.stringify(conf, null, 2) + "\n");
const cargo = readFileSync("src-tauri/Cargo.toml", "utf8").replace(/^version = "[^"]+"/m, `version = "${version}"`);
writeFileSync("src-tauri/Cargo.toml", cargo);
console.log(`→ version ${version}`);

// 2. Build and sign. Updater artifacts (and so signing) are switched on only
// here, through an extra config file, so a plain `npm run tauri build` works
// without the private key.
mkdirSync("release", { recursive: true });
const extra = join("release", "updater.conf.json");
writeFileSync(extra, JSON.stringify({ bundle: { createUpdaterArtifacts: true } }));
sh(`npm run tauri build -- --config ${extra}`, { TAURI_SIGNING_PRIVATE_KEY: KEY, TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "" });

// 3. Collect the installer, its signature, and write latest.json.
const nsis = "src-tauri/target/release/bundle/nsis";
const exe = `Black Cat_${version}_x64-setup.exe`;
if (!existsSync(join(nsis, exe)) || !existsSync(join(nsis, `${exe}.sig`))) fail(`missing ${exe} or its .sig in ${nsis}`);
const out = join("release", `v${version}`);
mkdirSync(out, { recursive: true });
copyFileSync(join(nsis, exe), join(out, exe));
// GitHub Releases replaces spaces in uploaded asset names with dots.
const assetName = exe.replace(/ /g, ".");
const latest = {
  version,
  notes,
  pub_date: new Date().toISOString(),
  platforms: {
    "windows-x86_64": {
      signature: readFileSync(join(nsis, `${exe}.sig`), "utf8").trim(),
      url: `https://github.com/${RELEASES_REPO}/releases/download/v${version}/${assetName}`,
    },
  },
};
writeFileSync(join(out, "latest.json"), JSON.stringify(latest, null, 2) + "\n");
console.log(`→ ${out}: ${exe}, latest.json`);

// 4. Publish (or say what to upload).
// gh on PATH, or where its installer puts it (a fresh install isn't on PATH
// until a new terminal is opened).
const ghCandidates = ["gh", `"${join(process.env.ProgramFiles ?? "C:\\Program Files", "GitHub CLI", "gh.exe")}"`];
const gh = ghCandidates.find((g) => {
  try {
    execSync(`${g} auth status`, { stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
});
if (gh) {
  sh(`${gh} release create v${version} --repo ${RELEASES_REPO} --title "Black Cat ${version}" --notes ${JSON.stringify(notes || `Black Cat ${version}`)} "${join(out, exe)}" "${join(out, "latest.json")}"`);
  console.log(`✓ published https://github.com/${RELEASES_REPO}/releases/tag/v${version}`);
} else {
  console.log(`\nGitHub CLI not available. Create release "v${version}" at https://github.com/${RELEASES_REPO}/releases/new and upload:\n  ${join(out, exe)}\n  ${join(out, "latest.json")}`);
}
console.log("\nThen commit the version bump: git commit -am \"release: v" + version + '" && git push');
