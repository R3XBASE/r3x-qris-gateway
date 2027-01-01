#!/bin/sh
# Ubuntu: apt install android-sdk-platform-23 aapt apksigner dalvik-exchange zipalign default-jdk-headless
set -eu
cd "$(dirname "$0")"
GATEWAY_URL="${GATEWAY_URL:-}"
JAR=/usr/lib/android-sdk/platforms/android-23/android.jar
rm -rf out && mkdir -p out/classes out/gen
aapt package -f -m -J out/gen -M AndroidManifest.xml -S res -I "$JAR"
printf 'package com.r3x.qris;\nfinal class Config { static final String URL = "%s"; }\n' "${GATEWAY_URL%/}" > out/gen/com/r3x/qris/Config.java
javac -source 8 -target 8 -bootclasspath "$JAR" -d out/classes src/com/r3x/qris/*.java out/gen/com/r3x/qris/*.java
dalvik-exchange --dex --min-sdk-version=26 --output="$PWD/out/classes.dex" out/classes
aapt package -f -M AndroidManifest.xml -S res -I "$JAR" -F out/unsigned.apk
(cd out && aapt add unsigned.apk classes.dex >/dev/null)
zipalign -f 4 out/unsigned.apk out/aligned.apk
# keep release.keystore private; updates must be signed with the same key
[ -f release.keystore ] || keytool -genkeypair -keystore release.keystore -storepass "${KS_PASS:-android}" -keypass "${KS_PASS:-android}" -alias r3x -keyalg RSA -keysize 2048 -validity 9000 -dname CN=R3X
apksigner sign --ks release.keystore --ks-pass "pass:${KS_PASS:-android}" --out out/r3x-listener.apk out/aligned.apk
apksigner verify out/r3x-listener.apk
echo "OK out/r3x-listener.apk"
