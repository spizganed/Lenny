# Release packages

The Windows installer (`windows/lenny.iss`), the AppImage (`linux/appimage.sh`) and the phone app (`../android`).
`ffmpeg/build.sh` builds the small FFmpeg of the first two.

## Update key (once)

Lenny only updates itself with an Ed25519 signature that fits the key inside the app. Run this in the repo:

```sh
umask 077
openssl genpkey -algorithm ed25519 -out ~/lenny-update-key.pem
openssl pkey -in ~/lenny-update-key.pem -pubout -outform DER | tail -c 32 > crates/lenny-support/src/update_key.bin
```

- `update_key.bin` is the public key, 32 bytes. Commit it.
- `~/lenny-update-key.pem` is the private key. Put its whole text in the repository secret `LENNY_SIGNING_KEY`:
  `gh secret set LENNY_SIGNING_KEY < ~/lenny-update-key.pem`
- **Back up the private key** in a safe place outside the repo. Without it no installed Lenny can ever update
  itself again. Never commit it.

## Android key (once)

Android takes an update only with the key of the version before it. `android-key.sha256` is the fingerprint of the
certificate. The key is a PKCS12 file with the alias `lenny`. Two secrets:

```sh
base64 -w0 lenny-android.p12 | gh secret set LENNY_ANDROID_KEYSTORE
gh secret set LENNY_ANDROID_PASSWORD < android-password.txt
```

**Back it up** like the update key. A build here:
`LENNY_KEYSTORE=<file> LENNY_KEYSTORE_PASSWORD=<password> ./gradlew :app:assembleRelease -PlennyVersion=2.0.0`

## Release

1. Push the commit you want to release.
2. Run `gh workflow run release.yml -f version=2.0.0`, or use Actions, release, Run workflow.
3. Test the files of the draft release. Write the notes: the app shows them.
4. Publish the draft. That makes the tag.

A version with `-` (`2.0.0-rc.1`) is a pre-release. The app does not offer it.

The draft has the installer, the AppImage, the phone app, the FFmpeg source, `SHA256SUMS` and `SHA256SUMS.sig`.
Keep the FFmpeg source on every release: the GPL asks for it.
