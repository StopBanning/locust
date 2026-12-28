#!/bin/sh
# Builds the Mac app from this crate's release binary, with Locust's own icon, ad-hoc signed. Nothing is uploaded.
#
#   scripts/bundle-mac.sh                "Locust Native.app", bundle id lol.locust.native.preview: beside Electron's.
#   scripts/bundle-mac.sh --release      "Locust.app", Electron's bundle id com.automatedworkflow.locust (so macOS's
#                                        microphone, screen and folder permissions stay with the same app), packed into
#                                        Locust-<version>-mac-<arm64|x64>.dmg with Locust.app at its root: the shape
#                                        Electron's Mac updater installs (apps/desktop/src/main/mac-self-update.ts).
#   scripts/bundle-mac.sh --buddy        "Locust Buddy.app", bundle id lol.locust.buddy.preview: the same build, copied to
#                                        Contents/MacOS/locust-buddy (the name that makes it the buddy, src/buddy.rs
#                                        `wanted`), an accessory with no Dock icon and no microphone string.
#   --out <folder>                       where the app (and the disk image) go; this crate's target folder by default.
#
# In every mode CFBundleShortVersionString is this crate's version (Cargo.toml), and LOCUST_BUILD_COMMIT, when set, is
# handed to the build. Tested by core/src/bundle_mac_tests.rs.
# Local use only: the app isn't notarized, so macOS asks once (Control-click, Open).
set -e
HERE="$(cd "$(dirname "$0")/.." && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
TARGET="${CARGO_TARGET_DIR:-$HERE/target}"
MODE=preview
BUDDY=
OUT="$TARGET"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --release) MODE=release ;;
    --buddy) BUDDY=1 ;;
    --out)
      [ -n "${2:-}" ] || { echo "bundle-mac.sh: --out needs a folder" >&2; exit 2; }
      OUT="$2"; shift ;;
    *) echo "bundle-mac.sh: unknown argument $1 (it takes --release, --buddy and --out <folder>)" >&2; exit 2 ;;
  esac
  shift
done
[ -z "$BUDDY" ] || [ "$MODE" != release ] || { echo "bundle-mac.sh: --buddy and --release do not go together: the buddy is a preview app of its own" >&2; exit 2; }
VERSION="$(sed -n '/^\[package\]/,/^\[/s/^version *= *"\([^"]*\)".*/\1/p' "$HERE/Cargo.toml" | head -n 1)"
[ -n "$VERSION" ] || { echo "bundle-mac.sh: no [package] version in $HERE/Cargo.toml" >&2; exit 1; }
# The notices of what the app is made with, its recall model included, go into every app. Without them none is made,
# and that is said before the build, not after it.
NOTICES="$REPO/THIRD_PARTY_NOTICES.md"
[ -s "$NOTICES" ] || { echo "bundle-mac.sh: no third-party notices at $NOTICES; an app is not made without them" >&2; exit 1; }
# Rust's standard library is compiled into the app and is not one of cargo's packages: its notices are the file the
# toolchain that builds the app carries for it (1.5 MB).
STD_NOTICES="$(cd "$HERE" && rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html"
[ -s "$STD_NOTICES" ] || { echo "bundle-mac.sh: no notices for Rust's standard library at $STD_NOTICES; an app is not made without them" >&2; exit 1; }

if [ -n "${LOCUST_BUILD_COMMIT:-}" ]; then
  export LOCUST_BUILD_COMMIT
  echo "building $VERSION at commit $LOCUST_BUILD_COMMIT"
fi
# The Locust that replaces Electron's is built with the product profile (Cargo.toml); previews keep the quick release.
PROFILE=release
if [ "$MODE" = release ] && [ -z "$BUDDY" ]; then PROFILE=product; fi
if [ "$PROFILE" = product ]; then (cd "$HERE" && cargo build --profile product); else (cd "$HERE" && cargo build --release); fi
# The Rust libraries in that build, each with its licence text, from the source folders cargo has just built from. An app
# is not made without these either.
RUST_NOTICES="$(mktemp)"
python3 "$HERE/scripts/rust-notices.py" --app "$RUST_NOTICES" || { rm -f "$RUST_NOTICES"; echo "bundle-mac.sh: the Rust libraries' licences could not be gathered; an app is not made without them" >&2; exit 1; }

# A release must agree with the checked-in list. The build above has put the
# sources on disk; rust-notices.py checks them with Cargo offline and locked.
if [ "$MODE" = release ]; then
  python3 "$HERE/scripts/rust-notices.py" --check || { rm -f "$RUST_NOTICES"; exit 1; }
fi

EXE=locust-native
MIC="<key>NSMicrophoneUsageDescription</key><string>Locust uses the microphone only while you use voice typing or a voice call.</string>"
ACCESSORY=""
if [ -n "$BUDDY" ]; then
  # The buddy listens for Claude Code's hooks and speaks alerts aloud; it never records, and it has no Dock icon.
  NAME="Locust Buddy"; ID="lol.locust.buddy.preview"; EXE=locust-buddy
  MIC=""; ACCESSORY="<key>LSUIElement</key><true/>"
  LINKS=""
elif [ "$MODE" = release ]; then
  NAME="Locust"; ID="com.automatedworkflow.locust"
  # Electron's Locust claims locust:// links (electron-builder.yml protocols); the copy that takes its place does too.
  LINKS=1
else
  NAME="Locust Native"; ID="lol.locust.native.preview"
  # locust:// links (a message ready in the box, core/src/locust_link.rs). Only when asked: while the Electron app is
  # installed beside it, both claiming the scheme would leave which one opens a link to the system.
  LINKS="${LOCUST_NATIVE_LINKS:-}"
fi
mkdir -p "$OUT" && OUT="$(cd "$OUT" && pwd)"
APP="$OUT/$NAME.app"
rm -rf "$APP" && mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$TARGET/$PROFILE/locust-native" "$APP/Contents/MacOS/$EXE"
# Cargo's strip = "symbols" does nothing on this Mac's toolchain (rust-objcopy needs libLLVM.dylib), so strip here.
if [ "$PROFILE" = product ]; then strip "$APP/Contents/MacOS/$EXE"; fi
# The icon comes from the desktop app's own art, turned into an .icns with the system's sips and iconutil.
ICONS="$(mktemp -d)"
SET="$ICONS/icon.iconset" && mkdir -p "$SET"
SRC="$REPO/design/locust-desktop/brand/app-icon/icon-1024.png"
for s in 16 32 128 256 512; do
  sips -z $s $s "$SRC" --out "$SET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) "$SRC" --out "$SET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$SET" -o "$APP/Contents/Resources/icon.icns"
rm -rf "$ICONS"
# Beside the icon: the folder Electron's app keeps its own loose files in (electron-builder.yml extraResources).
cp "$NOTICES" "$APP/Contents/Resources/THIRD_PARTY_NOTICES.md"
mv "$RUST_NOTICES" "$APP/Contents/Resources/THIRD_PARTY_NOTICES_RUST.md" && chmod 644 "$APP/Contents/Resources/THIRD_PARTY_NOTICES_RUST.md"
cp "$STD_NOTICES" "$APP/Contents/Resources/COPYRIGHT-library.html"
# Memory recall's model and its vocabulary (core/src/memory_recall.rs), staged by `node _tools/vendor-recall.mjs`: 23 MB
# that is not in the repository. A preview can fall back to keywords; the release preflight requires both files.
if [ -z "$BUDDY" ]; then
  cp "$REPO/CHANGELOG.md" "$APP/Contents/Resources/CHANGELOG.md"
  RECALL="$REPO/apps/desktop/resources/recall"
  if [ -f "$RECALL/model.onnx" ] && [ -f "$RECALL/vocab.txt" ]; then
    mkdir -p "$APP/Contents/Resources/recall"
    cp "$RECALL/model.onnx" "$RECALL/vocab.txt" "$APP/Contents/Resources/recall/"
  elif [ "$MODE" != release ]; then
    echo "bundle-mac.sh: WARNING: $NAME.app has no memory-recall model; run node _tools/vendor-recall.mjs first" >&2
  fi
fi
URLS=""
if [ "$LINKS" = "1" ]; then
  URLS="<key>CFBundleURLTypes</key><array><dict><key>CFBundleURLName</key><string>Locust link</string><key>CFBundleURLSchemes</key><array><string>locust</string></array></dict></array>"
fi
# The Rust app's own mark, on the Locust that is released: a Rust copy updates only to an image that carries it
# (core/src/mac_self_update.rs APP_KEY), since Electron's images have the same name, bundle id and signing key.
RUST_APP=""
if [ "$MODE" = release ]; then RUST_APP="<key>LocustApp</key><string>rust</string>"; fi
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>$NAME</string>
<key>CFBundleDisplayName</key><string>$NAME</string>
<key>CFBundleIdentifier</key><string>$ID</string>
<key>CFBundleExecutable</key><string>$EXE</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$VERSION</string>
<key>CFBundleVersion</key><string>$VERSION</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>NSHighResolutionCapable</key><true/>
$MIC
$URLS$ACCESSORY$RUST_APP
</dict></plist>
PLIST
if [ "$MODE" = release ]; then
  python3 "$HERE/scripts/check-mac-bundle.py" "$APP"
fi
codesign --force --sign - "$APP" >/dev/null 2>&1
echo "$APP ($VERSION, $ID, $(du -sh "$APP" | cut -f1))"

if [ "$MODE" = release ]; then
  case "$(uname -m)" in
    arm64) ARCH=arm64 ;;
    x86_64) ARCH=x64 ;;
    *) echo "bundle-mac.sh: no Locust disk image for $(uname -m)" >&2; exit 1 ;;
  esac
  DMG="$OUT/Locust-$VERSION-mac-$ARCH.dmg"
  # The image's root: Locust.app (the one thing Electron's updater looks for) and, for a person's drag-install, a link
  # to /Applications. ditto keeps the app's signature as it is.
  STAGE="$(mktemp -d)"
  IMAGE="$STAGE.dmg"
  # `hdiutil create` attaches the image while it fills it. With others being made at the same moment macOS can leave it
  # attached and still say it worked (28 Dec: 12 of 30, ten at once). Nothing shows it, and each one holds 30 MB of
  # memory until the Mac restarts, even once its file is gone. Only this image's own disk is let go, never another's.
  let_go_of_image() {
    for TRY_DETACH in 1 2 3; do
      DISK="$(hdiutil info 2>/dev/null | awk -v name="/${IMAGE##*/}" '
        /^image-path/ { at = length($0) - length(name); ours = at > 0 && substr($0, at + 1) == name }
        ours && /^\/dev\/disk[0-9]+[ \t]/ { print $1; exit }')"
      [ -n "$DISK" ] || return 0
      hdiutil detach "$DISK" -force >/dev/null 2>&1 || sleep 1
    done
    echo "bundle-mac.sh: macOS may still hold the disk image it made ($IMAGE); see hdiutil info" >&2
  }
  # Stopped part-way counts too.
  trap 'let_go_of_image; rm -rf "$STAGE" "$IMAGE"' EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
  ditto "$APP" "$STAGE/Locust.app"
  ln -s /Applications "$STAGE/Applications"
  # Made in the system's temp folder and moved, not made where it ends up: on 26 Nov a destination on the big drive made
  # hdiutil answer "No space left on device" (with 89 GB free), and -quiet hid it, so the script just stopped.
  # "Directory not empty" is macOS tidying up after another image made at the same moment (27 Dec: 7 of 340, ten at once):
  # the same command goes through when asked again. Any other refusal stops here, and so does a fifth of these.
  TRY=1
  until SAID="$(hdiutil create -volname Locust -srcfolder "$STAGE" -format UDZO -ov "$IMAGE" 2>&1)"; do
    let_go_of_image
    if [ "$TRY" -lt 5 ] && [ "${SAID%Directory not empty*}" != "$SAID" ]; then
      TRY=$((TRY + 1))
      continue
    fi
    echo "bundle-mac.sh: the disk image could not be made: $SAID" >&2
    rm -rf "$STAGE" "$IMAGE"
    exit 1
  done
  let_go_of_image
  # This script built the Rust app above. Bind its release receipt to the
  # finished image bytes, not to a publish flag or an image's shared name.
  if ! CHECKSUM="$(shasum -a 256 < "$IMAGE")"; then
    echo "bundle-mac.sh: the disk image's app receipt could not be made" >&2
    rm -rf "$STAGE" "$IMAGE"
    exit 1
  fi
  SHA256="${CHECKSUM%% *}"
  printf '{"locust_app":"rust","name":"%s","sha256":"%s"}\n' "${DMG##*/}" "$SHA256" > "$STAGE/locust-app.json"
  # Publish the receipt first: an interrupted replacement cannot validate
  # against the previous image unless its bytes are identical.
  mv "$STAGE/locust-app.json" "$DMG.locust-app.json"
  rm -rf "$STAGE"
  rm -f "$DMG"
  mv "$IMAGE" "$DMG"
  echo "$DMG ($(du -sh "$DMG" | cut -f1))"
  echo "$DMG.locust-app.json (keep beside the image when publishing)"
fi
