#!/usr/bin/env bash
# Replays every commit from `openspec` onto `main` without the excluded folders,
# then rebuilds `openspec` as `main` + one squashed commit holding those folders.
#
# - No `git rebase`: each new commit is built from the original commit's tree, so
#   there are never conflicts and `openspec` is always the source of truth.
# - History stays linear: openspec is always a descendant of main.
# - Nothing is pushed.
set -euo pipefail

MAIN=main
SPEC=openspec
EXCLUDED=(.claude openspec)
SQUASH_MSG="chore: Add OpenSpec and Claude Code configuration"

die() { echo "release-main: ERROR: $*" >&2; exit 1; }
log() { echo "release-main: $*"; }

# --- Pre-checks ---------------------------------------------------------------
top=$(git rev-parse --show-toplevel 2>/dev/null) || die "not inside a git repository"
cd "$top"

git show-ref --verify --quiet "refs/heads/$MAIN" || die "branch '$MAIN' does not exist"
git show-ref --verify --quiet "refs/heads/$SPEC" || die "branch '$SPEC' does not exist"

git diff --quiet && git diff --cached --quiet || die "there are uncommitted changes to tracked files"

gitdir=$(git rev-parse --git-dir)
for f in rebase-merge rebase-apply MERGE_HEAD CHERRY_PICK_HEAD REVERT_HEAD; do
    [[ -e "$gitdir/$f" ]] && die "a rebase/merge/cherry-pick/revert is in progress"
done

if git worktree list --porcelain | grep -qx "branch refs/heads/$MAIN"; then
    die "'$MAIN' is checked out in a worktree; switch to '$SPEC' first"
fi

old_main=$(git rev-parse "refs/heads/$MAIN")
old_spec=$(git rev-parse "refs/heads/$SPEC")

git merge-base --is-ancestor "$old_main" "$old_spec" \
    || die "'$MAIN' has commits that are not in '$SPEC'; refusing to discard them"

commits=$(git rev-list --reverse --first-parent "$old_main..$old_spec")
if [[ -z "$commits" ]]; then
    log "nothing to release ('$SPEC' has no commits after '$MAIN')"
    exit 0
fi

# --- Replay -------------------------------------------------------------------
tmp_index=$(mktemp)
tmp_msg=$(mktemp)
trap 'rm -f "$tmp_index" "$tmp_msg"' EXIT

prev=$old_main
prev_tree=$(git rev-parse "$old_main^{tree}")
replayed=0
skipped=0

for c in $commits; do
    rm -f "$tmp_index"
    GIT_INDEX_FILE=$tmp_index git read-tree "$c"
    GIT_INDEX_FILE=$tmp_index git rm -r --cached -f -q --ignore-unmatch -- "${EXCLUDED[@]}" >/dev/null
    tree=$(GIT_INDEX_FILE=$tmp_index git write-tree)

    subject=$(git log -1 --format=%s "$c")
    if [[ "$tree" == "$prev_tree" ]]; then
        skipped=$((skipped + 1))
        log "skip   ${c:0:7} $subject"
        continue
    fi

    # Raw message, byte-for-byte (everything after the first blank line of the header).
    git cat-file commit "$c" | sed '1,/^$/d' > "$tmp_msg"

    IFS=$'\x1f' read -r an ae ad cn ce cd < <(git log -1 --format=$'%an\x1f%ae\x1f%ad\x1f%cn\x1f%ce\x1f%cd' --date=raw "$c")
    new=$(GIT_AUTHOR_NAME=$an GIT_AUTHOR_EMAIL=$ae GIT_AUTHOR_DATE=$ad \
          GIT_COMMITTER_NAME=$cn GIT_COMMITTER_EMAIL=$ce GIT_COMMITTER_DATE=$cd \
          git commit-tree "$tree" -p "$prev" -F "$tmp_msg")

    prev=$new
    prev_tree=$tree
    replayed=$((replayed + 1))
    log "replay ${c:0:7} -> ${new:0:7} $subject"
done

new_main=$prev
spec_tree=$(git rev-parse "$old_spec^{tree}")

# Already released and openspec is already main + exactly one commit: nothing to do.
if [[ $replayed -eq 0 && $(git rev-list --count "$old_main..$old_spec") -eq 1 ]]; then
    log "nothing to release ('$MAIN' is up to date; '$SPEC' already has a single commit on top)"
    exit 0
fi

new_spec=$(git commit-tree "$spec_tree" -p "$new_main" -m "$SQUASH_MSG")

# --- Verification -------------------------------------------------------------
[[ -z $(git ls-tree --name-only "$new_main" -- "${EXCLUDED[@]}") ]] \
    || die "verification failed: new '$MAIN' still contains excluded folders"

pathspec=(. )
for e in "${EXCLUDED[@]}"; do pathspec+=(":(exclude)$e"); done
git diff --quiet "$new_main" "$old_spec" -- "${pathspec[@]}" \
    || die "verification failed: new '$MAIN' differs from '$SPEC' outside the excluded folders"

[[ $(git rev-parse "$new_spec^{tree}") == "$spec_tree" ]] \
    || die "verification failed: new '$SPEC' content differs from the old one"

git merge-base --is-ancestor "$old_main" "$new_main" \
    || die "verification failed: new '$MAIN' is not a fast-forward of the old one"

[[ -z $(git rev-list --merges "$old_main..$new_spec") ]] \
    || die "verification failed: merge commits found in the new history"

# --- Update branches ----------------------------------------------------------
ts=$(date +%Y%m%d-%H%M%S)
backup="refs/release-main/backup/$ts"
git update-ref "$backup/$MAIN" "$old_main"
git update-ref "$backup/$SPEC" "$old_spec"

git update-ref -m "release-main" "refs/heads/$MAIN" "$new_main" "$old_main"
git update-ref -m "release-main" "refs/heads/$SPEC" "$new_spec" "$old_spec"

# --- Summary ------------------------------------------------------------------
cat <<EOF

release-main: done
  commits replayed onto $MAIN: $replayed
  commits skipped (only touched ${EXCLUDED[*]}): $skipped
  $MAIN:     ${old_main:0:7} -> ${new_main:0:7}
  $SPEC: ${old_spec:0:7} -> ${new_spec:0:7}
  backups:  $backup/$MAIN
            $backup/$SPEC

To undo:
  git update-ref refs/heads/$MAIN $backup/$MAIN
  git update-ref refs/heads/$SPEC $backup/$SPEC

Nothing was pushed. To publish:
  git push origin $MAIN
  git push --force-with-lease origin $SPEC
EOF
