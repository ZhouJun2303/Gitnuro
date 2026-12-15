// Tauri bundles Cargo binary targets even when the lab has not been run locally.
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const metadata = JSON.parse(execFileSync("cargo", ["metadata", "--format-version=1", "--no-deps", "--locked"], {
  cwd: root, encoding: "utf8",
}));
const app = metadata.packages.find((pkg) => pkg.name === "awegit");
const binaries = app.targets.filter((target) => target.kind.includes("bin")).map((target) => target.name);
if (!binaries.includes("awegit") || binaries.includes("awegit-lab")) {
  throw new Error(`Unexpected desktop binaries: ${binaries.join(", ")}. Keep the lab as a Cargo example.`);
}

const assets = join(root, "build", "_app", "immutable");
const scripts = readdirSync(assets, { recursive: true }).filter((file) => file.endsWith(".js"));
if (!scripts.length) throw new Error("No production frontend scripts found.");
for (const file of scripts) {
  const code = readFileSync(join(assets, file), "utf8");
  if (/__lab\/(invoke|font)|lab_layout|lab_restore|lab-token-/.test(code)) {
    throw new Error(`Browser lab code found in ${file}. Check development-only imports.`);
  }
}

const platform = process.env.TAURI_ENV_PLATFORM ?? process.platform;
if (platform === "windows" || platform === "win32") {
  const git = join(root, "src-tauri", "resources", "git");
  for (const file of ["cmd/git.exe", "ucrt64/bin/git.exe", "ucrt64/bin/git-remote-https.exe",
    "ucrt64/bin/git-credential-manager.exe", "usr/bin/ssh.exe", "usr/bin/sh.exe", "etc/gitconfig"]) {
    const info = statSync(join(git, file), { throwIfNoEntry: false });
    if (!info?.isFile() || !info.size) {
      throw new Error(`Missing MinGit resource ${file}. Restore the MinGit distribution before packaging.`);
    }
  }
}
console.log("Desktop distribution checks passed.");
