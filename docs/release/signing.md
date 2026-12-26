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
2. Put the key and its password in the environment `release` (next section), never in the secrets of the
   repository: the workflow file of any branch can read those.
3. Keep the key and the password offline in two places. Never commit the key (`.gitignore` has `*.key`).

Who has this key can install programs on every computer that updates itself. If you lose it, installed
versions can never update again; users have to install by hand.

**Changing it**: the file may hold two keys, and the first one signs. Add the new public key *below* the old one
and release, still signed with the old key. Once most users have that version, move the new key to the top and
replace the two secrets of the environment. Remove the old key one release later.

## GitHub: the environment `release`

Only the job `sign` of `release.yml` is in it. It starts after your approval, only then has the key, and
runs nothing but `minisign`. The workflow refuses a tag while a `MINISIGN_*` secret is visible outside the
environment, or while the environment has no reviewer. It cannot see who approved or when a secret was set.

Run once, with [`gh`](https://cli.github.com/) signed in as the owner. **None of this has been run yet**;
the two secrets are still those of the repository, so a tag is refused until then.

```bash
repo=Juandiazcar/ferrum

# The environment: you approve, and only tags `v*` may use it.
gh api -X PUT "repos/$repo/environments/release" --input - <<JSON
{
  "reviewers": [{ "type": "User", "id": $(gh api user --jq .id) }],
  "deployment_branch_policy": { "protected_branches": false, "custom_branch_policies": true }
}
JSON
gh api -X POST "repos/$repo/environments/release/deployment-branch-policies" -f name='v*' -f type=tag

# The secrets, in the environment. The second command asks for the password.
gh secret set MINISIGN_SECRET_KEY --repo "$repo" --env release < ferrum-minisign.key
gh secret set MINISIGN_PASSWORD --repo "$repo" --env release

# And no longer in the repository.
gh secret delete MINISIGN_SECRET_KEY --repo "$repo"
gh secret delete MINISIGN_PASSWORD --repo "$repo"

# Check: two names, then none that starts with MINISIGN.
gh secret list --repo "$repo" --env release
gh secret list --repo "$repo"
```

GitHub offers required reviewers for public repositories; for a private one it depends on the plan.

Also add a tag rule for `v*`, so that only you create them.

## Known risks

- **An old answer**: the signed `update.toml` has no expiry date, which `docs/10` §5 does not ask for. Who
  controls a user's connection can keep serving an old one, so that user hears of no new version. They
  never get one older than theirs.
- **The beta channel** is two files that are replaced one after the other. A check in between says that the
  update is not what the maintainer signed; the next one, a day later, finds it.
- WiX and the packages of Debian that build Ferrum are pinned by version or not at all, not by hash; their
  own repositories sign them.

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
