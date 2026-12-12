#!/usr/bin/env bash
# Print the CHANGELOG.md section for one version (without its heading), for use as
# release notes. Fails if the version has no section or the section is empty.
#   tools/release/changelog_section.sh 0.2.0        (a leading "v" is accepted)
set -euo pipefail
ver="${1:?usage: changelog_section.sh VERSION}"; ver="${ver#v}"
file="$(dirname "$0")/../../CHANGELOG.md"
body=$(awk -v v="$ver" '
  /^## \[/ { on = (index($0, "## [" v "]") == 1); next }
  /^\[[^]]+\]: / { next }
  on { print }' "$file" | sed -e :a -e '/./,$!d' -e '/^\n*$/{$d;N;ba' -e '}')
if [ -z "$(printf '%s' "$body" | tr -d '[:space:]')" ]; then
  echo "CHANGELOG.md has no section for $ver: add '## [$ver] - YYYY-MM-DD' with the changes" >&2
  exit 1
fi
printf '%s\n' "$body"
