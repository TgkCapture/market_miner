import { readInput } from "./lib.mjs";

const { tool_input: input = {} } = await readInput();
const segments = (input.command ?? "")
  .split(/&&|\|\||[;|\n]/)
  .map((s) => s.trim().replace(/^(sudo|env\s+\S+=\S+)\s+/, ""));

const rules = [
  [/^git\s+commit\b.*(--no-verify\b|\s-n(\s|$))|^git\s+push\b.*--no-verify\b/, "Don't skip git hooks. Fix what the hook reports."],
  [/^git\s+push\b.*(\s--force(?!-with-lease)\b|\s-f(\s|$))/, "Force-pushing needs the user's explicit OK. Ask first."],
  [/^git\s+push\b.*\s(\S+:)?(refs\/heads\/)?(master|main)(\s|$)/, "Don't push to master. Push a branch and open a pull request."],
  [/^gh\s+pr\s+merge\b/, "Agents don't merge pull requests. The user reviews and merges them."],
  [/^git\s+commit\b.*\s--amend\b/, "Make a new commit instead of amending, unless the user asked to amend."],
];

for (const segment of segments) {
  for (const [pattern, reason] of rules) {
    if (pattern.test(segment)) {
      process.stderr.write(`Blocked: ${reason}\n`);
      process.exit(2);
    }
  }
}
