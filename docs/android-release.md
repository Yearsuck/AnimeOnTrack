# Android releases

Create a release keystore and alias, and keep the keystore backed up securely:

```sh
keytool -genkeypair -v -keystore animeontrack-release.jks -alias animeontrack -keyalg RSA -keysize 2048 -validity 10000
```

Base64-encode the keystore and add these repository Actions secrets: `ANDROID_KEYSTORE_BASE64` (the encoded keystore), `ANDROID_KEYSTORE_PASSWORD` (the keystore password), and `ANDROID_KEY_ALIAS` (the alias). The workflow skips Android publication when the keystore secret is missing. Losing the keystore means existing users cannot install updates signed as the same app; they must reinstall.

For a local ARM64 release APK, place `animeontrack-release.jks` and `keystore.properties` in `src-tauri/gen/android/`. The properties file should contain `storeFile=animeontrack-release.jks`, `password=<keystore password>`, and `keyAlias=animeontrack`. Then run `npx tauri android build --apk --target aarch64`.

The Android `versionCode` is derived from the numeric `versionName` components as `major * 1,000,000 + minor * 1,000 + patch`, so it increases with each normal semantic-version release.
