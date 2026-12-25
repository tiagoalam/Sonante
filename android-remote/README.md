# Sonante Remote for Android

The source here is version 0.2.0, not published yet. Sonante Remote 0.1.0 is available on [Google Play](https://play.google.com/store/apps/details?id=org.sonante.remote).
Its [privacy policy](https://tiagoalam.github.io/Sonante/privacy.html) is available online.

This standalone Kotlin app wraps the desktop's existing Sonante Remote web UI in
a native Android WebView. Playback controls, pairing, and the remote API remain
in the desktop-served web application; this project does not duplicate player
controls or include an audio engine.

## Build requirements

- JDK 17 or newer (the build uses Java 17 bytecode).
- Android SDK Platform 37 and Android SDK Build-Tools 36.0.0.
- Android Gradle Plugin 9.5.0 and the checked Gradle wrapper distribution 9.6.0.
- Android SDK Command-line Tools, or Android Studio's SDK Manager.
- A physical Android device is sufficient; an emulator is not required.

The Kotlin source uses AGP 9's built-in Kotlin support. No third-party runtime
libraries, Capacitor, or Tauri Mobile are used.

Build a debug APK from this directory:

```sh
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
./gradlew assembleDebug
```

APK output:

```text
app/build/outputs/apk/debug/app-debug.apk
```

Install over USB with Android platform tools:

```sh
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

## Compatibility with Sonante Linux

Sonante Remote 0.2.0 works with Sonante Linux 0.9.0, 0.9.1 and 0.9.2, and Sonante
Remote 0.1.0 keeps working with Sonante 0.9.1 and 0.9.2. Enable **Preferences → Network & Services →
Sonante Remote**. Connect the phone to the
local network that can reach Sonante.
Use **Find devices** or choose **Add a device manually** and enter the private
IPv4 address and port shown in Sonante. Open the selected device and enter the
temporary pairing code generated in Sonante. The app opens the last device used,
or the only one saved, when local network access is available. If it does not
answer within ten seconds, the device list opens with an explanation, and the
device is tried again when the network or the app returns.

## Back and the device list

**Back** goes through the screens of the Remote and ends at its Home. Another
**Back** at Home sends the app to the background without disconnecting.

The change-device button opens the device list over the Remote, which stays
connected. The current device comes first. It says "Connected" only while the
page is receiving the state of Sonante; otherwise it says that it is
reconnecting, waiting for the pairing code, or that the connection was lost.
Selecting it, or **Back**, returns to the same screen. Only selecting another
device ends the current connection.

**Help and privacy** on the connection screen opens the official website,
source repository, issue tracker, and privacy policy in an external app. The
privacy policy is also linked at the top of this document.

## Pairing and local data

Pairing credentials are stored by HTTP origin in the WebView. A different
address or port has a separate pairing. Removing a device from the Android
list removes its saved address. **Clear pairing on this device** removes the
local token for that address and port while keeping local preferences and other
devices' sessions. It can be used while the server is offline. To invalidate
the authorization itself, revoke the device in Sonante. Expired or revoked
credentials are rejected by Sonante and cleared by the Remote web UI when it
receives the authentication failure.

## Network and WebView security

The app uses unencrypted HTTP on the local network to reach the user's Sonante
instance. It accepts private or link-local IPv4 literals and ports 1024–65535,
with 8787 as the default. HTTP exposes the pairing exchange and bearer-token
traffic to parties able to observe the network and provides no cryptographic
server authentication.

The WebView checks the exact selected HTTP origin for navigation and resource
requests exposed by Android. It blocks observed subframe navigations, checks
the top-level document again before displaying the initial page, and unloads
the old document when another device is selected. Sonante also serves a
restrictive content security policy and its API client rejects redirects.
The WebView request hook sees only the initial URL of redirected resources,
and the navigation override is not called for POST. These checks cannot
guarantee that every external request is blocked when server content is
untrusted.

Local file and content access, additional windows, mixed content, and cookies
are disabled. JavaScript and DOM storage remain enabled for the web UI.
The app exposes no native JavaScript bridge, cancels TLS errors, and does not log
pairing codes or tokens. Android backup is disabled.

On Android 17 (API 37) and later, explicit discovery and connection actions can
request `ACCESS_LOCAL_NETWORK`. Automatic discovery or reconnection only uses
existing permission. After denial, retry from the connection screen or grant
access in Android settings when prompted to do so. A manual address can be
saved before permission is granted. Earlier Android versions use the normal
`INTERNET` permission for local HTTP. See the
[Android local network permission guidance](https://developer.android.com/privacy-and-security/local-network-permission).

After installing Android SDK Command-line Tools through Android Studio's SDK
Manager, prepare the API 37 platform with:

```sh
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
"$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" --licenses
"$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" "platforms;android-37" "build-tools;36.0.0" "platform-tools"
```

The Gradle Wrapper verifies the Gradle 9.6.0 distribution checksum. The first
build also resolves AGP and Kotlin build dependencies from Google's and
Maven Central's repositories. AGP 9.5 supports API 37 and requires Gradle
9.6.0; see the [official compatibility table](https://developer.android.com/build/releases/about-agp).

## Build and sign a release bundle

Build an Android App Bundle with:

```sh
./gradlew bundleRelease
```

The bundle is written to `app/build/outputs/bundle/release/app-release.aab`.
The project has no release signing configuration, so this bundle is unsigned.
To sign with your own upload key, keep the keystore outside the source tree and
set `ANDROID_SIGNING_KEYSTORE` to its path and `ANDROID_SIGNING_ALIAS` to the key
alias. Then sign the bundle with `jarsigner`; it prompts for passwords instead
of placing them in shell history:

```sh
jarsigner -keystore "$ANDROID_SIGNING_KEYSTORE" \
  app/build/outputs/bundle/release/app-release.aab \
  "$ANDROID_SIGNING_ALIAS"
```

Do not commit the keystore or store its passwords in this repository. With
Google Play App Signing enabled, the upload key is separate from the app-signing
key managed by Google Play.
