# BibleDesk TV shell

Minimal Leanback wrapper: one full-screen `WebView` over the `/tv` route.
Plain Java, zero dependencies, built with the same Gradle + JDK + SDK the
CleanMyTV toolchain already downloads.

## Build

```powershell
$env:JAVA_HOME = 'C:\Users\white\Desktop\CleanMyTV\.cytv-build\tools\jdk\jdk-17.0.20.1+1'
$env:ANDROID_HOME = 'C:\Users\white\Desktop\CleanMyTV\.cytv-build\tools\android-sdk'
$env:GRADLE_USER_HOME = 'C:\Users\white\Desktop\CleanMyTV\.cytv-build\tools\gradle'
.\gradlew.bat assembleDebug --no-daemon --console=plain
```

The APK lands at `app\build\outputs\apk\debug\app-debug.apk`, debug-signed.
Install it from CleanMyTV's App Manager (Install APK).

Local development against `next dev` on your LAN:

```powershell
.\gradlew.bat assembleDebug -PtvUrl=http://<your-pc-ip>:3000/tv
```

(`http://` LAN URLs also need `android:usesCleartextTraffic="true"` in the
manifest while developing; the default `false` stands for releases.)

## The server must be running

The installed app is only a shell: it loads /tv from TV_URL at every
launch. With a LAN build that means the BibleDesk production server on your
PC (node .next/standalone/server.js with PORT=3000, reachable at
http://<your-pc-ip>:3000/tv). When nothing answers within 30 seconds -- a
dropped LAN connection can hang the load without ever reporting an error --
the shell shows its own offline page: OK retries the load, Back leaves the
app. Rebuild without -PtvUrl once the hosted deployment serves /tv, and
the PC is out of the loop.

## Manifest checklist (from the Android TV docs)

- `LEANBACK_LAUNCHER` intent filter on the TV activity
- `android.software.leanback` required, `android.hardware.touchscreen` not required
- `android:banner` tile art, `configChanges` for controller reconnects
- D-pad minimum: the `/tv` route is operable with arrows + select + Back alone
