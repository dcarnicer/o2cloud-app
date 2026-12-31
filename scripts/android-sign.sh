#!/bin/bash
# Sign the APK android.yml builds with the Android app's key, and say its hash.
#
#   scripts/android-sign.sh Cumulo_0.1.0_android-unsigned.apk
#
# Android only updates an app with another signed with the same key. It is only on
# the release Mac, with its password in the Keychain: RELEASING.md, «The Android
# signing key».
set -euo pipefail

KEY="$HOME/.tauri/cumulo-android-signing.p12"
SERVICE="cumulo android signing key password"
# What the key is known by, in every published version. Never another.
CERTIFICATE="953ab80801052c756b684df241a1ea1396a60c3bc8183fe28c2b36ae1d3b855f"

sdk="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
tools="$sdk/build-tools/36.0.0"
unsigned="${1:?the unsigned APK}"
signed="${unsigned%-unsigned.apk}.apk"
if [ "$signed" = "$unsigned" ]; then
  echo "$unsigned isn't called …-unsigned.apk" >&2
  exit 1
fi

"$tools/zipalign" -c -P 16 4 "$unsigned"
PASSWORD="$(security find-generic-password -s "$SERVICE" -w)"
export PASSWORD
"$tools/apksigner" sign --ks "$KEY" --ks-type PKCS12 --ks-key-alias cumulo \
  --ks-pass env:PASSWORD --v4-signing-enabled false --out "$signed" "$unsigned"
unset PASSWORD

said="$("$tools/apksigner" verify --print-certs "$signed")"
if ! grep -qF "certificate SHA-256 digest: $CERTIFICATE" <<< "$said"; then
  rm -f "$signed"
  echo "Signed with another key:" >&2
  echo "$said" >&2
  exit 1
fi
cd "$(dirname "$signed")"
shasum -a 256 "$(basename "$signed")" | tee SHA256SUMS.txt
