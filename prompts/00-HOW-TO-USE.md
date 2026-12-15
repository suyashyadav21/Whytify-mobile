# How to use these prompts

1. Open C:\Projects\Whytify as the workspace in Antigravity.
2. AGENTS.md in the root is loaded automatically as the project rules.
3. For each step, start a NEW conversation, paste the whole prompt file
   (everything below the "PROMPT" line), and review the plan artifact before
   approving.
4. Do the steps in order. Step 01 is read-only and later steps depend on it.
5. After each step: test it yourself, then merge the branch.
6. If the agent repeats the same mistake, add a line to AGENTS.md instead of
   correcting it in chat again.

Order:
01 reconnaissance -> 02 rebrand -> 03 providers -> 04 playback -> 05 library
-> 06 discovery & stats -> 07 platform -> 08 AI -> 09 personal build & polish

Prerequisites on this PC: Rust via rustup (the repo's rust-toolchain.toml picks
the version), Visual Studio Build Tools with "Desktop development with C++",
Git, and Node.js 20+ only if you change styles.
