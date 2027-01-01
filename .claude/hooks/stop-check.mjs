import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { bashPath, git, readInput, root } from "./lib.mjs";

const input = await readInput();
if (process.env.FACTORY_SKIP_CHECK === "1") process.exit(0);

// The tree of the working copy, untracked files included: it only changes when content does,
// so committing already-checked work doesn't trigger another run.
function worktreeTree() {
  const gitDir = git(["rev-parse", "--absolute-git-dir"]);
  const index = join(tmpdir(), `factory-index-${process.pid}`);
  copyFileSync(join(gitDir, "index"), index);
  try {
    const env = { ...process.env, GIT_INDEX_FILE: index };
    git(["add", "-A"], { env });
    return git(["write-tree"], { env });
  } finally {
    rmSync(index, { force: true });
  }
}

const stateFile = join(git(["rev-parse", "--absolute-git-dir"]), "factory-last-pass");
const current = worktreeTree();
const lastPass = existsSync(stateFile) ? readFileSync(stateFile, "utf8").trim() : null;
if (current === lastPass) process.exit(0);

const baseline = lastPass ?? git(["rev-parse", "HEAD^{tree}"]);
const changed = git(["diff", "--name-only", baseline, current]).split("\n").filter(Boolean);
const areas = new Set();
for (const f of changed) {
  if (/^(src|tests|migrations)\/|^Cargo\.(toml|lock)$|^rust-toolchain\.toml$/.test(f)) areas.add("rust");
  if (f.startsWith("web/")) areas.add("web");
}
if (!areas.size) {
  writeFileSync(stateFile, current);
  process.exit(0);
}

const run = spawnSync(bashPath(), ["scripts/check.sh", ...areas], { cwd: root, encoding: "utf8" });
const output = `${run.stdout ?? ""}${run.stderr ?? ""}`.replace(/\x1b\[[0-9;]*m/g, "");

if (run.status === 0) {
  writeFileSync(stateFile, current);
  process.exit(0);
}

if (input.stop_hook_active) {
  process.stderr.write("Self-check still failing; tell the user what fails and why.\n");
  process.exit(0);
}

console.log(
  JSON.stringify({
    decision: "block",
    reason: `Self-check failed (scripts/check.sh ${[...areas].join(" ")}). Fix it before finishing:\n\n${output.slice(-6000)}`,
  }),
);
