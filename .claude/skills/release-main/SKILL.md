---
name: release-main
description: Release the openspec branch into main. Copies every openspec commit onto main without the .claude and openspec folders, keeping one straight line of history, then rebuilds openspec as main plus a single commit holding those folders. Never pushes.
disable-model-invocation: true
allowed-tools: Bash(bash .claude/skills/release-main/scripts/release-main.sh), Bash(git log:*)
---

Release the `openspec` branch into `main`.

How it works (all done by the script, do not reproduce it by hand):
- Every commit in `main..openspec` is rebuilt on top of `main` from the original commit's tree with `.claude/` and `openspec/` removed. Author, committer, dates and message are kept. Commits that only touched those folders are dropped.
- Because each commit is built from the `openspec` snapshot, there are never conflicts: `openspec` is always the source of truth.
- `openspec` is then rebuilt as the new `main` plus one commit, `chore: Add OpenSpec and Claude Code configuration`, that adds the two folders. History stays a single line, without merge commits.
- The old tips are saved under `refs/release-main/backup/<timestamp>/`.

**Steps**

1. Run the script from the repository root:

   ```bash
   bash .claude/skills/release-main/scripts/release-main.sh
   ```

2. If it fails, report the error message to the user and stop. Do NOT try to work around it (no manual rebases, resets, stashes or branch switches) unless the user asks.

3. If it succeeds, show:
   - The script's summary (commits replayed/skipped, old → new SHAs, backup refs, undo commands).
   - The resulting graph: `git log --graph --oneline -n 15 main openspec --`

4. Do NOT push. Tell the user the commands to publish when they are ready:

   ```bash
   git push origin main
   git push --force-with-lease origin openspec
   ```

   (`openspec` needs a force-push because its history was rewritten.)
