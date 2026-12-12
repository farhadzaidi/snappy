#!/bin/bash
# Build the macOS release from a universal Snappy.app, built by tools/macos/bundle.sh:
#   dist/release/Snappy-<version>-macos-universal.dmg   the app beside a link to /Applications
#   dist/release/Snappy-<version>-macos-universal.pkg   an installer that puts it in /Applications
#
# Needs dmgbuild 1.6.7 or newer (pip install dmgbuild), which lays out the disk image's window.
#
# Signing the app and the disk image, from the first that applies:
#   - MACOS_CERTIFICATE_P12 (base64) and MACOS_CERTIFICATE_PASSWORD: a Developer ID
#     Application certificate, imported into a keychain of its own for this run. With
#     APPLE_TEAM_ID set, the identity must belong to that team.
#   - SNAPPY_SIGN_IDENTITY: an identity already in your keychains.
#   - Otherwise ad hoc. Such a build only runs after the user approves it in System
#     Settings, and macOS asks for Accessibility again after every update.
# Signing the installer, from the first that applies:
#   - MACOS_INSTALLER_CERTIFICATE_P12 (base64), with MACOS_CERTIFICATE_PASSWORD: a Developer
#     ID Installer certificate, imported into the same keychain.
#   - SNAPPY_INSTALLER_IDENTITY: an installer identity already in your keychains.
#   - Otherwise it's unsigned, and macOS blocks it until the user allows it in System Settings.
# With APP_STORE_CONNECT_KEY_ID, APP_STORE_CONNECT_ISSUER_ID, and APP_STORE_CONNECT_KEY_P8
# (base64) also set, a signed build is notarized, and the app, the disk image, and a signed
# installer are stapled.
#
# Prints `signing=<developer-id|identity|ad-hoc>`, `notarized=<yes|no>`,
# `pkg_signing=<developer-id|identity|unsigned>`, and `pkg_notarized=<yes|no>` last, for CI.
set -euo pipefail

# shellcheck source=tools/release/common.sh
source "$(dirname "$0")/common.sh"
cd "$release_root"

version="$(snappy_version)"
app="$release_root/dist/Snappy.app"
dmg="$release_out/Snappy-$version-macos-universal.dmg"
pkg="$release_out/Snappy-$version-macos-universal.pkg"
# The installer's receipt names it; snappy uninstall forgets the receipt by it.
package_id=io.github.farhadzaidi.Snappy.pkg
installer="$release_root/packaging/macos/installer"
dmg_layout="$release_root/packaging/macos/dmg"
work="$(mktemp -d)"
keychain=""
keychain_password=""
original_keychains=()

cleanup() {
    if [[ -n "$keychain" ]]; then
        # macOS's own bash 3.2 calls an empty array unset.
        security list-keychains -d user -s ${original_keychains[@]+"${original_keychains[@]}"} || true
        security delete-keychain "$keychain" || true
    fi
    rm -rf "$work"
}
trap cleanup EXIT

# Creates a keychain for this run, searched before the user's own, the first time it's called.
make_keychain() {
    [[ -z "$keychain" ]] || return 0
    keychain="$work/release.keychain-db"
    keychain_password="$(uuidgen)"
    security create-keychain -p "$keychain_password" "$keychain"
    # No automatic locking during a long build.
    security set-keychain-settings "$keychain"
    security unlock-keychain -p "$keychain_password" "$keychain"
    while IFS= read -r listed; do
        original_keychains+=("$(tr -d '" ' <<<"$listed")")
    done < <(security list-keychains -d user)
    security list-keychains -d user -s "$keychain" "${original_keychains[@]}"
}

# Imports a base64 .p12 ($1) into the run's keychain, for the tool at $2 to use.
import_p12() {
    make_keychain
    base64 --decode <<<"$1" >"$work/certificate.p12"
    security import "$work/certificate.p12" -k "$keychain" -P "$MACOS_CERTIFICATE_PASSWORD" -T "$2" >/dev/null
    rm "$work/certificate.p12"
    # Let Apple's tools use the keys without asking.
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$keychain_password" "$keychain" \
        >/dev/null
}

# The run's keychain's first identity of the kind $1, such as "Developer ID Application",
# under the find-identity policy $2, of APPLE_TEAM_ID's team when that's set: its SHA-1 hash,
# a tab, and its name.
keychain_identity() {
    security find-identity -p "$2" "$keychain" |
        awk -v kind="\"$1: " -v team="(${APPLE_TEAM_ID:-})" '
            !found && index($0, kind) && (team == "()" || index($0, team)) {
                hash = $2; sub(/^[^"]*"/, ""); sub(/"[^"]*$/, ""); print hash "\t" $0; found = 1
            }'
}

# A string field of notarytool's one-line JSON output.
json_field() {
    sed -n "s/.*\"$1\" *: *\"\([^\"]*\)\".*/\1/p" "$2"
}

# Submits a file for notarization and waits for the verdict, printing Apple's log on failure.
notarize() {
    local file="$1" result status id
    result="$work/notarization.json"
    xcrun notarytool submit "$file" --key "$work/api-key.p8" --key-id "$APP_STORE_CONNECT_KEY_ID" \
        --issuer "$APP_STORE_CONNECT_ISSUER_ID" --wait --timeout 1h --output-format json >"$result" || true
    status="$(json_field status "$result")"
    if [[ "$status" != Accepted ]]; then
        cat "$result" >&2
        id="$(json_field id "$result")"
        if [[ -n "$id" ]]; then
            xcrun notarytool log "$id" --key "$work/api-key.p8" --key-id "$APP_STORE_CONNECT_KEY_ID" \
                --issuer "$APP_STORE_CONNECT_ISSUER_ID" >&2 || true
        fi
        die "notarization of $(basename "$file") ended as ${status:-unknown}"
    fi
}

command -v dmgbuild >/dev/null || die "dmgbuild isn't installed. Install it with: pip install dmgbuild"
# Finder on current macOS ignores the background that dmgbuild before 1.6.7 writes. Those
# versions have no --version either.
dmgbuild_version="$(dmgbuild --version 2>/dev/null | awk '{ print $2 }')" || true
awk -v version="$dmgbuild_version" 'BEGIN {
    split(version, part, ".")
    exit !(part[1] > 1 || (part[1] == 1 && (part[2] > 6 || (part[2] == 6 && part[3] >= 7))))
}' || die "dmgbuild ${dmgbuild_version:-before 1.6.7} is too old." \
    "Install 1.6.7 or newer, which needs Python 3.11."

if [[ -n "${MACOS_CERTIFICATE_P12:-}${MACOS_INSTALLER_CERTIFICATE_P12:-}" && -z "${MACOS_CERTIFICATE_PASSWORD:-}" ]]; then
    die "a certificate is set without MACOS_CERTIFICATE_PASSWORD"
fi

signing=ad-hoc
if [[ -n "${MACOS_CERTIFICATE_P12:-}" ]]; then
    import_p12 "$MACOS_CERTIFICATE_P12" /usr/bin/codesign
    SNAPPY_SIGN_IDENTITY="$(keychain_identity "Developer ID Application" codesigning | cut -f1)"
    [[ -n "$SNAPPY_SIGN_IDENTITY" ]] ||
        die "MACOS_CERTIFICATE_P12 holds no Developer ID Application identity${APPLE_TEAM_ID:+ for team $APPLE_TEAM_ID}"
    signing=developer-id
elif [[ -n "${SNAPPY_SIGN_IDENTITY:-}" && "$SNAPPY_SIGN_IDENTITY" != - ]]; then
    signing=identity
else
    # Never the local development identity bundle.sh would otherwise pick up.
    SNAPPY_SIGN_IDENTITY=-
fi
export SNAPPY_SIGN_IDENTITY

pkg_signing=unsigned
installer_identity="${SNAPPY_INSTALLER_IDENTITY:-}"
if [[ -n "${MACOS_INSTALLER_CERTIFICATE_P12:-}" ]]; then
    import_p12 "$MACOS_INSTALLER_CERTIFICATE_P12" /usr/bin/productbuild
    # By name: productbuild finds identities by name, in the keychain it's given.
    installer_identity="$(keychain_identity "Developer ID Installer" basic | cut -f2)"
    [[ -n "$installer_identity" ]] ||
        die "MACOS_INSTALLER_CERTIFICATE_P12 holds no Developer ID Installer identity${APPLE_TEAM_ID:+ for team $APPLE_TEAM_ID}"
    pkg_signing=developer-id
elif [[ -n "$installer_identity" ]]; then
    pkg_signing=identity
fi

notarizing=0
if [[ "$signing" != ad-hoc && -n "${APP_STORE_CONNECT_KEY_ID:-}" && -n "${APP_STORE_CONNECT_ISSUER_ID:-}" &&
    -n "${APP_STORE_CONNECT_KEY_P8:-}" ]]; then
    notarizing=1
    base64 --decode <<<"$APP_STORE_CONNECT_KEY_P8" >"$work/api-key.p8"
fi
if [[ "$signing" != ad-hoc ]]; then
    export SNAPPY_SIGN_TIMESTAMP=1
fi

tools/macos/bundle.sh --universal
# One architecture per check: newer lipo refuses -verify_arch with more than one.
for binary in "$app/Contents/MacOS/snappy" "$app/Contents/Helpers/Snappy App.app/Contents/MacOS/snappy-app"; do
    for arch in arm64 x86_64; do
        lipo "$binary" -verify_arch "$arch"
    done
done

if ((notarizing)); then
    # Notarize the app on its own first, so it's stapled before it goes in the disk image and
    # opens offline once copied out of it.
    ditto -c -k --keepParent "$app" "$work/Snappy.zip"
    notarize "$work/Snappy.zip"
    xcrun stapler staple "$app"
    xcrun stapler validate "$app"
fi

# The disk image: the app and a link to /Applications to drag it onto, in a window laid out by
# packaging/macos/dmg/settings.py.
mkdir -p "$release_out"
rm -f "$dmg"
# hdiutil now and then fails with "Resource busy" on build machines; a retry gets past it.
for attempt in 1 2 3; do
    if dmgbuild -s "$dmg_layout/settings.py" -D app="$app" -D background="$dmg_layout/background.tiff" \
        -D icon="$release_root/assets/icon/snappy.icns" Snappy "$dmg"; then
        break
    fi
    ((attempt < 3)) || die "dmgbuild couldn't create the disk image"
    sleep 5
done

if [[ "$signing" != ad-hoc ]]; then
    codesign --force --timestamp --sign "$SNAPPY_SIGN_IDENTITY" "$dmg"
fi
if ((notarizing)); then
    notarize "$dmg"
    xcrun stapler staple "$dmg"
    xcrun stapler validate "$dmg"
    spctl --assess --type open --context context:primary-signature --verbose "$dmg"
    spctl --assess --type execute --verbose "$app"
fi

# The installer: the app as a component that always lands in /Applications, replacing any
# copy there, inside a product archive that sets where and on which systems it installs.
root="$work/pkg-root"
components="$work/components"
mkdir -p "$root" "$components"
ditto "$app" "$root/Snappy.app"
pkgbuild --root "$root" --component-plist "$installer/component.plist" --install-location /Applications \
    --scripts "$installer/scripts" --identifier "$package_id" --version "$version" "$components/Snappy.pkg"
minimum_system_version="$(/usr/libexec/PlistBuddy -c 'Print :LSMinimumSystemVersion' "$app/Contents/Info.plist")"
sed -e "s/@PACKAGE_ID@/$package_id/g" -e "s/@VERSION@/$version/g" \
    -e "s/@MINIMUM_SYSTEM_VERSION@/$minimum_system_version/g" "$installer/Distribution.xml" >"$work/Distribution.xml"
product_signing=()
if [[ "$pkg_signing" != unsigned ]]; then
    product_signing=(--sign "$installer_identity" --timestamp)
    if [[ "$pkg_signing" == developer-id ]]; then
        product_signing+=(--keychain "$keychain")
    fi
fi
rm -f "$pkg"
productbuild --distribution "$work/Distribution.xml" --resources "$installer/resources" \
    --package-path "$components" ${product_signing[@]+"${product_signing[@]}"} "$pkg"

pkg_notarizing=0
if ((notarizing)) && [[ "$pkg_signing" != unsigned ]]; then
    pkg_notarizing=1
    notarize "$pkg"
    xcrun stapler staple "$pkg"
    xcrun stapler validate "$pkg"
    spctl --assess --type install --verbose "$pkg"
fi

echo "Built $dmg"
echo "Built $pkg"
echo "signing=$signing"
echo "notarized=$( ((notarizing)) && echo yes || echo no)"
echo "pkg_signing=$pkg_signing"
echo "pkg_notarized=$( ((pkg_notarizing)) && echo yes || echo no)"
