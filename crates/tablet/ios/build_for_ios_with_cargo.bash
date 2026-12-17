#!/usr/bin/env bash
# Xcode runs this after its (empty) compile step: it builds the Rust binary
# named in $1 for each architecture Xcode asks for, and puts it where Xcode
# expects the app's executable. Adapted from Slint's iOS guide.
set -euo pipefail

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

# Xcode's Debug builds use the workspace's `fast` profile: unoptimised
# Rust draws the waveforms too slowly to scroll smoothly.
if [[ "${CONFIGURATION:-Release}" == "Debug" ]]; then
    PROFILE=fast
else
    PROFILE=release
fi
# Symbols, for a dSYM and readable crash reports.
export CARGO_PROFILE_RELEASE_DEBUG="${CARGO_PROFILE_RELEASE_DEBUG:-1}"
export CARGO_PROFILE_FAST_DEBUG="${CARGO_PROFILE_FAST_DEBUG:-1}"
# Keep Xcode's builds apart from the desktop ones in target/.
export CARGO_TARGET_DIR="${FROS_CARGO_DIR:-$DERIVED_FILE_DIR/cargo}"

EXECUTABLES=()
for ARCH in $ARCHS; do
    case "$ARCH" in
        arm64)
            if [[ "${PLATFORM_NAME:-}" == "iphonesimulator" ]]; then
                TARGET=aarch64-apple-ios-sim
                # Clang rejects Rust's -sim suffix when bindgen parses the
                # time-stretcher headers. Use the versioned Clang triple.
                export BINDGEN_EXTRA_CLANG_ARGS_aarch64_apple_ios_sim="--target=arm64-apple-ios${IPHONEOS_DEPLOYMENT_TARGET}-simulator -isysroot \"$SDKROOT\""
            else
                TARGET=aarch64-apple-ios
            fi
            ;;
        x86_64) TARGET=x86_64-apple-ios ;;
        *) echo "unsupported architecture $ARCH" >&2; exit 1 ;;
    esac
    # HTDemucs instantiates its generic convolution code in opendj-engine.
    # Keep inference optimized even in lower-optimization internal archives.
    cargo build --locked -p opendj-tablet --profile "$PROFILE" --target "$TARGET" \
        --config 'profile.release.package.opendj-engine.opt-level=3' \
        --config 'profile.release.package.opendj-separation.opt-level=3' \
        --config 'profile.release.package.burn-ndarray.opt-level=3' \
        --config 'profile.release.package.demucs-core.opt-level=3' \
        --bin "$1" "${@:2}"
    EXECUTABLES+=("$CARGO_TARGET_DIR/$TARGET/$PROFILE/$1")
done

DEST_EXE="$TARGET_BUILD_DIR/$EXECUTABLE_PATH"
if [[ ${#EXECUTABLES[@]} == 1 ]]; then
    # A single Mach-O needs no merge. On APFS use a copy-on-write clone
    # so Xcode can sign its copy without modifying Cargo's executable.
    lipo -info "${EXECUTABLES[0]}" >/dev/null
    cp -c "${EXECUTABLES[0]}" "$DEST_EXE" || cp "${EXECUTABLES[0]}" "$DEST_EXE"
else
    lipo -create -output "$DEST_EXE" "${EXECUTABLES[@]}"
fi

# The supported controllers' mappings (../controllers.txt), in a
# "controllers" folder beside the executable, where openDJ looks for them.
MAPPINGS="$TARGET_BUILD_DIR/$UNLOCALIZED_RESOURCES_FOLDER_PATH/controllers"
rm -rf "$MAPPINGS"
mkdir -p "$MAPPINGS"
grep -v '^#' "$SRCROOT/../controllers.txt" | while IFS= read -r FILE; do
    if [[ -n "$FILE" ]]; then
        # Keeping its folder, if it has one.
        mkdir -p "$(dirname "$MAPPINGS/$FILE")"
        cp "$SRCROOT/../../../res/controllers/$FILE" "$MAPPINGS/$FILE"
    fi
done
# Every device file: a version 2 mapping finds the one it names here.
mkdir -p "$MAPPINGS/devices"
cp -R "$SRCROOT/../../../res/controllers/devices/." "$MAPPINGS/devices/"

# Synthetic fixtures are only for explicit Simulator tests. Never ship
# music or stale fixture resources in an iPad build.
DEST="$TARGET_BUILD_DIR/$UNLOCALIZED_RESOURCES_FOLDER_PATH/Practice"
if [[ "$PLATFORM_NAME" == iphonesimulator && "${FROS_PRACTICE_FIXTURES:-0}" == 1 ]]; then
    FIXTURES="$SRCROOT/../../../fros"
    HASH=$(cat "$SRCROOT/practice.py" "$FIXTURES/fixtures.py" "$FIXTURES/practice.tsv" | shasum -a 256 | cut -d' ' -f1)
    python3 -B "$SRCROOT/practice.py" "$CARGO_TARGET_DIR/practice-$HASH" "$DEST"
    chmod 644 "$DEST/"*
elif [[ -d "$DEST" && "$DEST" == *.app/Practice ]]; then
    rm -rf "$DEST"
fi

if [[ -n "${DWARF_DSYM_FOLDER_PATH:-}" && -n "${DWARF_DSYM_FILE_NAME:-}" ]]; then
    dsymutil "$TARGET_BUILD_DIR/$EXECUTABLE_PATH" -o "$DWARF_DSYM_FOLDER_PATH/$DWARF_DSYM_FILE_NAME"
fi
