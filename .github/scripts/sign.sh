#!/bin/bash
# Signs a package with the key in KEYSTORE (base64) and KEYSTORE_PASSWORD. Without them, a key is
# made that nobody keeps: the package can be installed, but never be updated.
#   sign.sh <unsigned package> <output directory>
set -euo pipefail
umask 077
in=$1 out=$2
name=$(basename "$in" .apk)
key=$(mktemp -d)
trap 'rm -r "$key"' EXIT
if [ -n "${KEYSTORE:-}" ]; then
  base64 -d <<<"$KEYSTORE" >"$key/keystore"
else
  echo "::notice::There is no key, so the package is signed with a temporary one. See docs/RELEASING.md."
  name=$name-temporary-key
  KEYSTORE_PASSWORD=$(head -c 24 /dev/urandom | base64)
  export KEYSTORE_PASSWORD
  keytool -genkeypair -keystore "$key/keystore" -storepass:env KEYSTORE_PASSWORD -alias temporary \
    -keyalg EC -groupname secp256r1 -validity 20000 -dname CN=temporary
fi
mkdir -p "$out"
signer=$(ls "$ANDROID_HOME"/build-tools/*/apksigner | sort -V | tail -1)
"$signer" sign --ks "$key/keystore" --ks-pass env:KEYSTORE_PASSWORD --v4-signing-enabled false --out "$out/$name.apk" "$in"
"$signer" verify --print-certs "$out/$name.apk"
sha256sum "$out/$name.apk"
