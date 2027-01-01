import { readInput } from "./lib.mjs";

const { tool_input: input = {} } = await readInput();
const cmd = input.command ?? "";

const rules = [
  [/--no-verify\b|\bgit\s+commit\b[^|;&]*\s-n(\s|$)/, "Don't skip git hooks. Fix what the hook reports."],
  [/\bgit\s+push\b[^|;&]*(\s--force(?!-with-lease)\b|\s-f(\s|$))/, "Force-pushing needs the user's explicit OK. Ask first."],
  [/\bgit\s+push\b[^|;&]*\s(\S+:)?(master|main)(\s|$)/, "Don't push to master. Push a branch and open a pull request."],
  [/\bgh\s+pr\s+merge\b/, "Agents don't merge pull requests. The user reviews and merges them."],
  [/\bgit\s+commit\b.*\b--amend\b/, "Make a new commit instead of amending, unless the user asked to amend."],
];

for (const [pattern, reason] of rules) {
  if (pattern.test(cmd)) {
    process.stderr.write(`Blocked: ${reason}\n`);
    process.exit(2);
  }
}
