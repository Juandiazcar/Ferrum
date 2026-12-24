# Keys and signing

What only the maintainer can make. The update key was made on 2026-12-24. Until the rest exists,
macOS builds are signed ad hoc and Windows builds are not signed (`docs/10` §5, `FR-DIST-004`).

## The update key (needed for the first release)

On a computer you trust, with [minisign](https://jedisct1.github.io/minisign/) 2 or newer:

```bash
minisign -G -E -p minisign.pub -s ferrum-minisign.key   # asks for a password
```

`-E` matters: it makes an ed25519 key. Ferrum ignores the other kind.

1. Copy `minisign.pub` over `packaging/minisign.pub` and commit it. A test fails if it is not a key.
2. Add two **repository secrets** on GitHub: `MINISIGN_SECRET_KEY`, the whole content of
   `ferrum-minisign.key`, and `MINISIGN_PASSWORD`.
3. Keep the key and the password offline in two places. Never commit the key (`.gitignore` has `*.key`).

Who has this key can install programs on every computer that updates itself. If you lose it, installed
versions can never update again; users have to install by hand.

**Changing it**: the file may hold two keys, and the first one signs. Add the new public key *below* the old one
and release, still signed with the old key. Once most users have that version, move the new key to the top and
replace the two secrets. Remove the old key one release later.

## GitHub

- An environment called `release` with you as the required reviewer: a tag then waits for your approval
  before anything is published.
- A tag rule for `v*`, so that only you create them.

## macOS: Developer ID (off)

Needs a paid Apple Developer account. Then set the repository **variables** `SIGN_MACOS=true`,
`MACOS_SIGN_IDENTITY` (`Developer ID Application: NAME (TEAM)`), `MACOS_NOTARY_KEY_ID` and
`MACOS_NOTARY_ISSUER`, and the **secrets** `MACOS_CERTIFICATE_P12` (base64), `MACOS_CERTIFICATE_PASSWORD`
and `MACOS_NOTARY_KEY_P8` (App Store Connect API key). These steps have never run.

`release.yml` notarizes the `.dmg`. Also remove the quarantine note from
`packaging/homebrew/ferrum.rb` and `docs/user/install.md`.

## Windows: Authenticode (off)

With a certificate in a `.pfx`, set the variable `SIGN_WINDOWS=true` and the secrets
`WINDOWS_CERTIFICATE_PFX` (base64) and `WINDOWS_CERTIFICATE_PASSWORD`. These steps have never run.

Most certificates sold today live in a hardware token or a cloud service and cannot be exported; those
need the service's own action in `release.yml`. SignPath Foundation signs open source projects without
charge, after an application only the maintainer can make.

## Package managers

`cargo xtask dist manifest` fills in the manifests; each release carries them in
`ferrum-VERSION-package-managers.tar.gz`. Nothing is submitted automatically. Each needs an account
and a first submission by hand:

| Where | What to do |
|---|---|
| Homebrew | a repository `homebrew-ferrum` with `Casks/ferrum.rb` |
| Scoop | a repository (bucket) with `bucket/ferrum.json` |
| winget | a pull request to `microsoft/winget-pkgs`; confirm the identifier `Ferrum.Ferrum` first |
| AUR | the package `ferrum`; add `.SRCINFO` with `makepkg --printsrcinfo` |
