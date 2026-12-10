#!/usr/bin/env bash
# Builds, signs and uploads the macOS (Apple silicon) release to your update server
# (docs/auto-update.md, 「更新服务器」). Runs on the packaging Mac only; no GitHub involved.
#
#   1. version from the manifests (scripts/version.mjs check), update notes from --notes,
#      --notes-file or release-notes/<version>.txt (plain text, 1-4000 characters)
#   2. build Quicktext.app with the stable update channel and QT_UPDATE_SERVERS (skipped with --skip-build: the .app
#      already in target/aarch64-apple-darwin/release/bundle/macos is reused)
#   3. codesign with the fixed self-signed identity (scripts/setup-macos-signing.sh); no ad-hoc
#      fallback: an app with another designated requirement loses the granted permissions
#   4. signed update bundle Quicktext_<v>_aarch64.app.tar.gz, signed with `tauri signer sign
#      --app-version` and verified against src-tauri/update-keys/current.pub
#   5. multipart upload to POST <server>/client-updates/v1/publish (draft, or published with
#      --publish)
#
# Like the former CI build, the bundle skips build.beforeBundleCommand (the Windows-only gate for
# the third-party notices and dependency sources, which do not exist for macOS yet).
#
# Usage: scripts/publish-update.sh [--publish] [--skip-build] [--dry-run]
#                                  [--notes TEXT | --notes-file FILE]
#   --dry-run  build, sign and verify only; nothing is uploaded and no publish URL or key is needed
#
# Environment (never committed, never printed). Loaded first from ${QT_RELEASE_ENV:-~/.quicktext-release.env}
# when that file exists:
#   QT_UPDATE_SERVERS   update servers compiled into the app: comma-separated https:// base URLs,
#     production first, then an optional test server (src-tauri/src/update.rs)
#   QT_PUBLISH_URL      base URL of the server the release is uploaded to
#   QT_PUBLISH_KEY      its publish key, sent as X-Client-Publish-Key
#   TAURI_SIGNING_PRIVATE_KEY (content) or TAURI_SIGNING_PRIVATE_KEY_PATH (file; default
#     ~/.config/quicktext-signing/updater.key when it exists), TAURI_SIGNING_PRIVATE_KEY_PASSWORD
#   QUICKTEXT_SIGNING_IDENTITY  codesign identity (default "Quicktext Local Signing"); use the
#     same certificate for every release, so installed apps keep their permissions
#   QUICKTEXT_SIGNING_KEYCHAIN  keychain holding it (default: the search list)
set -euo pipefail
cd "$(dirname "$0")/.."

PRODUCT="quicktext"
TARGET="aarch64-apple-darwin"

die() { echo "error: $*" >&2; exit 1; }

publish=0 skip_build=0 dry_run=0 notes="" notes_file=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --publish) publish=1; shift ;;
    --skip-build) skip_build=1; shift ;;
    --dry-run) dry_run=1; shift ;;
    --notes) notes="${2:-}"; shift 2 ;;
    --notes-file) notes_file="${2:-}"; shift 2 ;;
    -h|--help) sed -n '2,37p' "$0"; exit 0 ;;
    *) die "unknown argument: $1" ;;
  esac
done

release_env="${QT_RELEASE_ENV:-$HOME/.quicktext-release.env}"
if [[ -f "$release_env" ]]; then
  set -a; . "$release_env"; set +a
fi
[[ "$(uname -s)" == Darwin ]] || die "macOS only (Windows: scripts/publish-update.ps1)"

# 1. Version and notes: everything checked before the long build.
version="$(node scripts/version.mjs check | sed -n 's/^version \([^ ]*\) .*/\1/p')"
[[ -n "$version" ]] || die "version manifests disagree (node scripts/version.mjs check)"
if [[ -z "$notes" ]]; then
  [[ -n "$notes_file" ]] || notes_file="release-notes/$version.txt"
  [[ -f "$notes_file" ]] || die "no update notes: pass --notes, --notes-file or create $notes_file"
  notes="$(cat "$notes_file")"
fi
notes_len="$(printf '%s' "$notes" | node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>console.log([...s.trim()].length))')"
(( notes_len >= 1 && notes_len <= 4000 )) || die "update notes must be 1-4000 characters (got $notes_len)"

[[ -n "${QT_UPDATE_SERVERS:-}" ]] || die "QT_UPDATE_SERVERS is not set: a release without update servers can never update"
IFS=',' read -ra update_servers <<<"$QT_UPDATE_SERVERS"
(( ${#update_servers[@]} >= 1 && ${#update_servers[@]} <= 2 )) || die "QT_UPDATE_SERVERS: one or two servers"
for s in "${update_servers[@]}"; do
  s="${s// /}"
  [[ "$s" =~ ^https://[^?#@]+$ ]] || die "QT_UPDATE_SERVERS: not an https:// base URL: $s"
done
if [[ $dry_run -eq 0 ]]; then
  [[ "${QT_PUBLISH_URL:-}" =~ ^https://[^?#@]+$ ]] || die "QT_PUBLISH_URL is not set (or not an https:// base URL)"
  [[ -n "${QT_PUBLISH_KEY:-}" ]] || die "QT_PUBLISH_KEY is not set"
  publish_url="${QT_PUBLISH_URL%/}"
fi
if [[ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" && -z "${TAURI_SIGNING_PRIVATE_KEY_PATH:-}" ]]; then
  default_key="$HOME/.config/quicktext-signing/updater.key"
  [[ -f "$default_key" ]] || die "set TAURI_SIGNING_PRIVATE_KEY or TAURI_SIGNING_PRIVATE_KEY_PATH (or put the key at $default_key)"
  export TAURI_SIGNING_PRIVATE_KEY_PATH="$default_key"
fi

identity="${QUICKTEXT_SIGNING_IDENTITY:-Quicktext Local Signing}"
keychain="${QUICKTEXT_SIGNING_KEYCHAIN:-}"
security find-identity -p codesigning ${keychain:+"$keychain"} | grep -qF "\"$identity\"" \
  || die "signing identity \"$identity\" not found (scripts/setup-macos-signing.sh, or import the release certificate)"

# 2. Build.
app="target/$TARGET/release/bundle/macos/Quicktext.app"
if [[ $skip_build -eq 0 ]]; then
  export QT_UPDATE_CHANNEL=stable
  npx tauri build --target "$TARGET" --bundles app \
    --config "{\"build\":{\"beforeBundleCommand\":\"\"},\"bundle\":{\"macOS\":{\"bundleVersion\":\"$version\"}}}"
fi
[[ -d "$app" ]] || die "app not found: $app"

# 3. Codesign with the fixed identity; the designated requirement must stay the same.
bundle_id="$(node -p "require('./src-tauri/tauri.conf.json').identifier")"
codesign --force --options runtime --sign "$identity" ${keychain:+--keychain "$keychain"} \
  --identifier "$bundle_id" "$app"
codesign --verify --deep --strict "$app"
requirement="$(codesign -d -r- "$app" 2>&1 | grep designated)"
case "$requirement" in
  *"identifier \"$bundle_id\" and certificate leaf = H\""*) ;;
  *) die "unstable designated requirement: $requirement" ;;
esac
short="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")"
[[ "$short" == "$version" ]] || die "CFBundleShortVersionString is $short, expected $version"

# 4. The signed bundle is used for both updates and first-time downloads.
out="target/update-publish/$version/macos"
rm -rf "$out"
mkdir -p "$out"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
bundle="$out/Quicktext_${version}_aarch64.app.tar.gz"
COPYFILE_DISABLE=1 tar -czf "$bundle" -C "$(dirname "$app")" Quicktext.app
tar -tzf "$bundle" | head -n1 | grep -qx "Quicktext.app/" || die "update bundle must start with Quicktext.app/"
npx tauri signer sign --app-version "$version" "$bundle" >/dev/null
node scripts/update-manifest.mjs --version "$version" --pubkey src-tauri/update-keys/current.pub \
  --base-url https://example.invalid/check --out "$stage/check.json" "darwin-aarch64=$bundle" >/dev/null
echo "packaged and verified: $bundle"
if [[ $dry_run -eq 1 ]]; then echo "dry run: nothing uploaded"; exit 0; fi

# 5. Upload. The key goes to curl on stdin, not on its command line.
args=(-sS -o "$stage/response.json" -w '%{http_code}' -X POST "$publish_url/client-updates/v1/publish"
  --form-string "product=$PRODUCT" --form-string "platform=macos" --form-string "version=$version"
  --form-string "notes=$notes" --form-string "signature=$(cat "$bundle.sig")"
  -F "updater_file=@$bundle")
[[ $publish -eq 1 ]] && args+=(--form-string "publish=true")
echo "uploading $version to $publish_url…"
code="$(printf 'header = "X-Client-Publish-Key: %s"\n' "$QT_PUBLISH_KEY" | curl -K - "${args[@]}")" || code="000"
if [[ "$code" != 2* ]]; then
  die "upload FAILED (HTTP $code) $(cat "$stage/response.json" 2>/dev/null); retry with --skip-build"
fi
echo "HTTP $code $(cat "$stage/response.json")"
echo "done: $version $( [[ $publish -eq 1 ]] && echo published || echo 'uploaded as draft (publish it in the admin page)' )"
