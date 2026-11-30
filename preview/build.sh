#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/preview/dist"

if command -v gsed >/dev/null 2>&1; then
    sed_cmd=gsed
else
    sed_cmd=sed
fi

rm -rf "$out"
mkdir -p "$out/preview"
cp -R "$root/portal/static" "$out/static"
cp -R "$root/portal/bundle/index.js" "$root/portal/bundle/js" "$out/static/"
cp "$root/preview/mock.js" "$out/preview/mock.js"
cp -R "$root/preview/fixtures" "$out/preview/fixtures"
cp -R "$root/src/audio/default_presets" "$out/preview/fixtures/signal-presets"

"$sed_cmd" -e 's#{{BOT_NAME}}#Preview Radio#g' -e 's#^\( *\)<script type="module" src="/static/index.js"></script>#\1<script src="/preview/mock.js"></script>\n&#' \
    "$root/portal/bundle/index.html" >"$out/index.html"

grep -q '/preview/mock.js' "$out/index.html"
