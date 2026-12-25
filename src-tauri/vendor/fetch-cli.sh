#!/bin/sh
# The o2cloud CLI as a library, for the iOS app: iOS can't start it as a
# program. Downloads the pinned version and applies o2cloud-cli-embed.patch
# (see README.md), into vendor/o2cloud-cli (not tracked).
set -eu
cd "$(dirname "$0")"

REPO=https://github.com/danielperez9430/o2cloud-cli
TAG=v2.8.0
COMMIT=b72555b90e35a9ceb58bc17969279007dd23c200

rm -rf o2cloud-cli.new
git -c advice.detachedHead=false clone -q --depth 1 --branch "$TAG" "$REPO" o2cloud-cli.new
got=$(git -C o2cloud-cli.new rev-parse HEAD)
if [ "$got" != "$COMMIT" ]; then
  echo "o2cloud-cli $TAG is $got, not $COMMIT: not used" >&2
  rm -rf o2cloud-cli.new
  exit 1
fi
rm -rf o2cloud-cli.new/.git
# From outside the repository, so git takes the paths as they are.
(cd o2cloud-cli.new && GIT_CEILING_DIRECTORIES="$(cd .. && pwd)" git apply ../o2cloud-cli-embed.patch)
rm -rf o2cloud-cli
mv o2cloud-cli.new o2cloud-cli
echo "o2cloud-cli $TAG, with the patch, in $(pwd)/o2cloud-cli"
