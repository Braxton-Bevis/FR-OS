#!/usr/bin/env bash
# Archive the standalone iPad app. Upload only with an explicit --upload.
set -euo pipefail
cd "$(dirname "$0")"
case "${1:-}" in
  --upload|--archive) ;;
  *) echo "Usage: $0 --archive | --upload" >&2; exit 2 ;;
esac
: "${TEAM_ID:?Set TEAM_ID to the Apple Developer team identifier}"
AUTH=(-allowProvisioningUpdates)
if [[ -n "${ASC_KEY_ID:-}${ASC_ISSUER_ID:-}${ASC_KEY_PATH:-}" ]]; then
    : "${ASC_KEY_ID:?Set ASC_KEY_ID to the App Store Connect team key ID}"
    : "${ASC_ISSUER_ID:?Set ASC_ISSUER_ID to the team issuer UUID}"
    KEY="${ASC_KEY_PATH:-$HOME/.appstoreconnect/private_keys/AuthKey_$ASC_KEY_ID.p8}"
    [[ -r "$KEY" ]] || { echo "App Store Connect key unavailable" >&2; exit 1; }
    AUTH+=(-authenticationKeyPath "$KEY" -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER_ID")
fi
BUILD="${BUILD_NUMBER:-1}"
[[ "$BUILD" =~ ^[1-9][0-9]*$ ]] || { echo "Invalid build number" >&2; exit 1; }
OUT="${FROS_BUILD_DIR:-$HOME/Library/Caches/FROS-build}"
mkdir -p "$OUT"
RUN=$(mktemp -d "$OUT/TestFlight-$BUILD.XXXXXX")
ARCHIVE="$RUN/FR-OS.xcarchive"
xcodegen generate
xcodebuild -project openDJ.xcodeproj -scheme openDJ -configuration Release \
    -destination 'generic/platform=iOS' -derivedDataPath "$OUT/Device" \
    -archivePath "$ARCHIVE" "${AUTH[@]}" DEVELOPMENT_TEAM="$TEAM_ID" \
    CURRENT_PROJECT_VERSION="$BUILD" FROS_CARGO_DIR="$OUT/cargo" \
    CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}" CARGO_INCREMENTAL=0 \
    CARGO_PROFILE_RELEASE_OPT_LEVEL="${CARGO_PROFILE_RELEASE_OPT_LEVEL:-3}" \
    CARGO_PROFILE_RELEASE_LTO=off \
    CARGO_PROFILE_RELEASE_DEBUG="${CARGO_PROFILE_RELEASE_DEBUG:-1}" archive
APP="$ARCHIVE/Products/Applications/openDJ.app"
codesign --verify --strict "$APP"
[[ $(plutil -extract CFBundleIdentifier raw "$APP/Info.plist") == com.fundravers.fros ]]
[[ $(plutil -extract CFBundleVersion raw "$APP/Info.plist") == "$BUILD" ]]
# Only deliver a complete standalone iPad bundle. A new controller must
# ship its mapping, script and any referenced device definition together.
[[ $(plutil -extract UIDeviceFamily json -o - "$APP/Info.plist") == '[2]' ]]
[[ -s "$APP/Assets.car" && -s "$APP/Practice/tracks.json" ]]
while IFS= read -r file; do
    case "$file" in ""|"#"*) continue ;; esac
    cmp "../../../res/controllers/$file" "$APP/controllers/$file"
done < ../controllers.txt
python3 - "$APP/Practice" <<'VERIFY'
import json
from pathlib import Path
import sys
import wave

folder = Path(sys.argv[1])
metadata = json.loads((folder / "tracks.json").read_text())
if len(metadata) != 4:
    raise SystemExit("Expected four practice tracks")
for name, (tempo, key) in metadata.items():
    with wave.open(str(folder / name)) as audio:
        if not (audio.getnframes() and audio.getnchannels() == 2 and tempo > 0 and key):
            raise SystemExit(f"Invalid practice track {name}")
VERIFY
echo "Signed archive at $ARCHIVE"
[[ "$1" == --upload ]] || exit 0
OPTIONS="$RUN/ExportOptions.plist"
plutil -create xml1 "$OPTIONS"
plutil -insert method -string app-store-connect "$OPTIONS"
plutil -insert destination -string upload "$OPTIONS"
plutil -insert signingStyle -string automatic "$OPTIONS"
plutil -insert teamID -string "$TEAM_ID" "$OPTIONS"
plutil -insert testFlightInternalTestingOnly -bool YES "$OPTIONS"
plutil -insert manageAppVersionAndBuildNumber -bool NO "$OPTIONS"
xcodebuild -exportArchive -archivePath "$ARCHIVE" -exportOptionsPlist "$OPTIONS" \
    -exportPath "$RUN/Export" "${AUTH[@]}"
