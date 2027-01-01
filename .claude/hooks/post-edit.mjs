import { execFileSync } from "node:child_process";
import { homedir } from "node:os";
import { join } from "node:path";
import { addedComments, readInput } from "./lib.mjs";

const { tool_name, tool_input: input = {} } = await readInput();
const file = input.file_path ?? "";

let before = "";
let after = "";
if (tool_name === "Write") {
  after = input.content ?? "";
} else if (Array.isArray(input.edits)) {
  before = input.edits.map((e) => e.old_string ?? "").join("\n");
  after = input.edits.map((e) => e.new_string ?? "").join("\n");
} else {
  before = input.old_string ?? "";
  after = input.new_string ?? "";
}

if (file.endsWith(".rs")) {
  const rustfmt = process.platform === "win32" ? "rustfmt.exe" : "rustfmt";
  for (const bin of [rustfmt, join(homedir(), ".cargo", "bin", rustfmt)]) {
    try {
      execFileSync(bin, ["--edition", "2024", file], { stdio: "ignore" });
      break;
    } catch {}
  }
}

const comments = addedComments(file, before, after);
if (comments.length) {
  process.stderr.write(
    `You added ${comments.length} comment line(s) to ${file}:\n` +
      comments.map((c) => `  ${c}`).join("\n") +
      "\nProject rule (CLAUDE.md): comment only a non-obvious why. Remove any that restate the code, " +
      "narrate the change or leave commented-out code.\n",
  );
  process.exit(2);
}
