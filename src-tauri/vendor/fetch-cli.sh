#!/bin/sh
# The o2cloud CLI as a library, for the iOS app: iOS can't start it as a
# program. Downloads the pinned version and applies o2cloud-cli-embed.patch
# (see README.md), into vendor/o2cloud-cli (not tracked).
#
# Cargo wants the folder on every platform, so CI, app.sh and app.ps1 run this
# before building: it does nothing when the folder is already the one it would
# make. It has to run on macOS, Linux and Windows (Git's own sh).
set -eu
cd "$(dirname "$0")"

REPO=https://github.com/danielperez9430/o2cloud-cli
TAG=v2.8.0
COMMIT=b72555b90e35a9ceb58bc17969279007dd23c200

PATCH=o2cloud-cli-embed.patch
# What the folder was made from. The last line is a checksum of its files, to
# tell later whether someone has edited them.
MARK=.fetch-cli

# A git alias or hook (app.ps1 runs this from an alias) says which repository it
# is in: not the one cloned here.
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)

# One checksum for all the files of a folder, names included, without the mark
# and what Cargo and the Finder leave.
files_sum() {
  (
    cd "$1"
    find . -path ./target -prune -o \
      -type f ! -name "$MARK" ! -name .DS_Store -exec cksum {} + | LC_ALL=C sort | cksum
  )
}

# Git on Windows may check the patch out with CRLF: without them, the hash is
# the same everywhere and the patch applies.
want="tag $TAG
commit $COMMIT
patch $(tr -d '\r' < "$PATCH" | git hash-object --stdin)"

if [ -f "o2cloud-cli/$MARK" ] && [ "$(sed '$d' "o2cloud-cli/$MARK")" = "$want" ]; then
  exit 0
fi

echo "Fetching o2cloud-cli $TAG..."
rm -rf o2cloud-cli.new
trap 'rm -rf o2cloud-cli.new' EXIT
git -c advice.detachedHead=false clone -q -c core.autocrlf=false \
  --depth 1 --branch "$TAG" "$REPO" o2cloud-cli.new
got=$(git -C o2cloud-cli.new rev-parse HEAD)
if [ "$got" != "$COMMIT" ]; then
  echo "o2cloud-cli $TAG is $got, not $COMMIT: not used" >&2
  exit 1
fi
tr -d '\r' < "$PATCH" | git -C o2cloud-cli.new apply
rm -rf o2cloud-cli.new/.git

new=$(files_sum o2cloud-cli.new)
if [ -d o2cloud-cli ]; then
  old=$(files_sum o2cloud-cli)
  if [ "$old" = "$new" ]; then
    # The same files: only the mark is missing or old. Left in place, Cargo
    # doesn't build them again.
    printf '%s\nfiles %s\n' "$want" "$new" > "o2cloud-cli/$MARK"
    echo "o2cloud-cli $TAG, with the patch, was already in $(pwd)/o2cloud-cli"
    exit 0
  fi
  # Edited by hand (that is how the patch is changed) and not in the patch:
  # not ours to delete.
  if [ ! -f "o2cloud-cli/$MARK" ] || [ "$(sed -n '$s/^files //p' "o2cloud-cli/$MARK")" != "$old" ]; then
    echo "$(pwd)/o2cloud-cli has changes that aren't in $PATCH: put them in it, or delete the folder, and run this again" >&2
    exit 1
  fi
fi
printf '%s\nfiles %s\n' "$want" "$new" > "o2cloud-cli.new/$MARK"
rm -rf o2cloud-cli
mv o2cloud-cli.new o2cloud-cli
echo "o2cloud-cli $TAG, with the patch, in $(pwd)/o2cloud-cli"
