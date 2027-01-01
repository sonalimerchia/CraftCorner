#!/bin/sh
# Trunk post_build hook: generate sw.js for the files in this build.
set -eu
out="$TRUNK_STAGING_DIR"

if [ "$TRUNK_PROFILE" != "release" ]; then
  # Caching gets in the way of live reload, so dev builds remove the worker.
  cat > "$out/sw.js" <<'JS'
self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (event) => event.waitUntil(self.registration.unregister()));
JS
  exit 0
fi

files=$(cd "$out" && find . -type f ! -name sw.js ! -name '.*' | sed 's|^\./||' | LC_ALL=C sort)
version=$(cd "$out" && { printf '%s\n' "$files"; printf '%s\n' "$files" | while IFS= read -r f; do cat "$f"; done; } | cksum | cut -d' ' -f1)
assets=$(printf '%s\n' "$files" | sed -e 's|^index\.html$||' -e 's|.*|"/&"|' | paste -sd, -)

sed -e "s|__VERSION__|$version|" -e "s|__ASSETS__|[$assets]|" scripts/sw.template.js > "$out/sw.js"
