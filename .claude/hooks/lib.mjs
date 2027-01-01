import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";

export const root = process.env.CLAUDE_PROJECT_DIR ?? process.cwd();

export async function readInput() {
  let raw = "";
  for await (const chunk of process.stdin) raw += chunk;
  return raw ? JSON.parse(raw) : {};
}

export function git(args, opts = {}) {
  return execFileSync("git", args, { cwd: root, encoding: "utf8", ...opts }).trim();
}

// On Windows a bare "bash" can resolve to WSL, so use the one that ships with Git.
export function bashPath() {
  if (process.platform !== "win32") return "bash";
  if (process.env.CLAUDE_CODE_GIT_BASH_PATH) return process.env.CLAUDE_CODE_GIT_BASH_PATH;
  const candidate = join(git(["--exec-path"]), "..", "..", "..", "bin", "bash.exe");
  return existsSync(candidate) ? candidate : "bash";
}

const COMMENTED = /\.(rs|ts|tsx|js|mjs|css)$/;
const COMMENT_LINE = /^\s*(\/\/|\/\*|\*[\s/]|\*$)/;
const TRAILING = /[^:"'/]\s\/\/\s/;

export function addedComments(filePath, before, after) {
  if (!COMMENTED.test(filePath) || /[\\/]migrations[\\/]/.test(filePath)) return [];
  const existing = new Set(before.split("\n").map((l) => l.trim()));
  return after
    .split("\n")
    .filter((l) => (COMMENT_LINE.test(l) || TRAILING.test(l)) && !existing.has(l.trim()))
    .map((l) => l.trim());
}
