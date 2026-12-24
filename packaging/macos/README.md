# packaging/macos

Info.plist, entitlements and dmg layout (one dmg per architecture, decision Q-03).

**Filled by:** WP-16 (the signing steps below) and WP-18 (the bundle, the dmg and the pipeline).

## Signing and notarization: off

There is no Apple Developer account yet (`FR-DIST-004`, `docs/11` §3), so releases are signed ad hoc and not
notarized, and nothing here runs. These are the steps for the day there is one; WP-18 puts them in the
release pipeline behind a flag that is off by default. They were not run.

What they need, as secrets of the pipeline, never in the repository or on a command line that is logged:

- a *Developer ID Application* certificate with its key, imported into a keychain of its own that is deleted
  after the build;
- an App Store Connect API key (`.p8` file, key id, issuer id), stored once in that keychain:
  `xcrun notarytool store-credentials ferrum --key "$KEY_FILE" --key-id "$KEY_ID" --issuer "$ISSUER_ID"`.

Steps, for each architecture, with `$IDENTITY` the certificate's name:

1. Sign from the inside out, with the hardened runtime and a timestamp:

   ```sh
   codesign --force --options runtime --timestamp --sign "$IDENTITY" Ferrum.app/Contents/MacOS/ferrumd
   codesign --force --options runtime --timestamp --sign "$IDENTITY" Ferrum.app
   codesign --verify --deep --strict --verbose=2 Ferrum.app
   ```

2. Make the dmg, sign it (`codesign --timestamp --sign "$IDENTITY" Ferrum.dmg`), and send it:
   `xcrun notarytool submit Ferrum.dmg --keychain-profile ferrum --wait`. When it is refused,
   `xcrun notarytool log <submission id> --keychain-profile ferrum` says why.
3. Staple the ticket, so that the first start needs no network: `xcrun stapler staple Ferrum.dmg`.
4. Check it as Gatekeeper does, on a computer that did not build it:
   `spctl --assess --type open --context context:primary-signature --verbose Ferrum.dmg`.
5. Publish the SHA-256 sums after this: signing and stapling change the files.

**Entitlements:** none. Ferrum makes no code at run time, loads no foreign library and is not sandboxed (a
terminal runs the user's programs), so the hardened runtime needs no exception and no file is passed. Programs in a session ask for the camera, contacts and the like in
Ferrum's name: WP-18 writes the `NS*UsageDescription` texts in `Info.plist`.
