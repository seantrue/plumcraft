#!/usr/bin/env bash
# Wrap an iOS build of a PlumCraft application as a .app, with its icon, sign it and install it.
#
#   packaging/ios.sh --binary PATH --name NAME --id BUNDLE_ID --icon PNG_1024 \
#       [--version X.Y.Z] [--sim UDID | --device UDID --profile FILE --entitlements FILE --identity NAME] \
#       [--photos-usage TEXT] [--out DIR]
#
# --sim: an aarch64-apple-ios-sim build, signed ad hoc, installed on that simulator.
# --device: an aarch64-apple-ios build, signed with IDENTITY and PROFILE (a development profile
#   that covers BUNDLE_ID and the device), installed with devicectl.
# The icon is compiled into Assets.car by actool, as Xcode does: iOS ignores a loose PNG.
# The Info.plist has a scene manifest (iOS 27 runs apps built on its SDK under the scene
# lifecycle), shows Documents in the Files app, and asks for adding to Photos when
# --photos-usage is given.
set -euo pipefail

binary="" name="" id="" icon="" version="0.0.0" sim="" device="" profile="" entitlements="" identity="" photos="" out=""
while [ $# -gt 0 ]; do
    case "$1" in
        --binary) binary=$2; shift 2 ;;
        --name) name=$2; shift 2 ;;
        --id) id=$2; shift 2 ;;
        --icon) icon=$2; shift 2 ;;
        --version) version=$2; shift 2 ;;
        --sim) sim=$2; shift 2 ;;
        --device) device=$2; shift 2 ;;
        --profile) profile=$2; shift 2 ;;
        --entitlements) entitlements=$2; shift 2 ;;
        --identity) identity=$2; shift 2 ;;
        --photos-usage) photos=$2; shift 2 ;;
        --out) out=$2; shift 2 ;;
        *) echo "ios.sh: unknown argument $1" >&2; exit 2 ;;
    esac
done
for v in binary name id icon; do
    [ -n "${!v}" ] || { echo "ios.sh: --$v is needed" >&2; exit 2; }
done
if [ -n "$sim" ] && [ -n "$device" ]; then echo "ios.sh: --sim or --device, not both" >&2; exit 2; fi
if [ -z "$sim" ] && [ -z "$device" ]; then echo "ios.sh: --sim UDID or --device UDID" >&2; exit 2; fi
if [ -n "$device" ]; then
    for v in profile entitlements identity; do
        [ -n "${!v}" ] || { echo "ios.sh: --device needs --$v" >&2; exit 2; }
    done
    platform=iphoneos supported=iPhoneOS
else
    platform=iphonesimulator supported=iPhoneSimulator
fi

exe=$(basename "$binary")
out=${out:-$(dirname "$binary")}
app="$out/$name.app"
work=$(mktemp -d "${TMPDIR:-/tmp}/ios-app.XXXXXX")
trap 'rm -rf "$work"' EXIT
rm -rf "$app"
mkdir -p "$app"
cp "$binary" "$app/$exe"

# The icon: one 1024-point image, from which actool makes every size and Assets.car.
set_dir="$work/Assets.xcassets/AppIcon.appiconset"
mkdir -p "$set_dir"
cp "$icon" "$set_dir/icon-1024.png"
cat >"$work/Assets.xcassets/Contents.json" <<'JSON'
{ "info": { "author": "xcode", "version": 1 } }
JSON
cat >"$set_dir/Contents.json" <<'JSON'
{ "images": [ { "filename": "icon-1024.png", "idiom": "universal", "platform": "ios", "size": "1024x1024" } ],
  "info": { "author": "xcode", "version": 1 } }
JSON
xcrun actool "$work/Assets.xcassets" --compile "$app" --platform "$platform" \
    --minimum-deployment-target 18.0 --app-icon AppIcon --target-device iphone --target-device ipad \
    --output-partial-info-plist "$work/icons.plist" --output-format human-readable-text >"$work/actool.log" ||
    { cat "$work/actool.log" >&2; exit 1; }

photos_key=""
if [ -n "$photos" ]; then
    photos_key="  <key>NSPhotoLibraryAddUsageDescription</key><string>$photos</string>"
fi
cat >"$app/Info.plist" <<PL
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>$id</string>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleExecutable</key><string>$exe</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleSupportedPlatforms</key><array><string>$supported</string></array>
  <key>MinimumOSVersion</key><string>18.0</string>
  <key>LSRequiresIPhoneOS</key><true/>
  <key>UIRequiredDeviceCapabilities</key><array><string>arm64</string></array>
  <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
  <key>UILaunchScreen</key><dict/>
  <key>UIRequiresFullScreen</key><true/>
  <key>UIFileSharingEnabled</key><true/>
  <key>LSSupportsOpeningDocumentsInPlace</key><true/>
$photos_key
  <key>UISupportedInterfaceOrientations</key><array>
    <string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string><string>UIInterfaceOrientationPortrait</string></array>
  <key>UISupportedInterfaceOrientations~ipad</key><array>
    <string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string>
    <string>UIInterfaceOrientationPortrait</string><string>UIInterfaceOrientationPortraitUpsideDown</string></array>
  <key>UIApplicationSceneManifest</key><dict>
    <key>UIApplicationSupportsMultipleScenes</key><false/>
    <key>UISceneConfigurations</key><dict>
      <key>UIWindowSceneSessionRoleApplication</key><array><dict>
        <key>UISceneConfigurationName</key><string>Default Configuration</string>
      </dict></array>
    </dict>
  </dict>
</dict></plist>
PL
# CFBundleIcons and CFBundleIcons~ipad, as actool names them
/usr/libexec/PlistBuddy -c "Merge $work/icons.plist" "$app/Info.plist" >/dev/null

if [ -n "$device" ]; then
    cp "$profile" "$app/embedded.mobileprovision"
    codesign --force --sign "$identity" --entitlements "$entitlements" "$app"
    xcrun devicectl device install app --device "$device" "$app" | grep -E "App installed|bundleID" || true
else
    codesign --force --sign - "$app" >/dev/null
    xcrun simctl install "$sim" "$app"
    echo "installed $app on $sim"
fi
