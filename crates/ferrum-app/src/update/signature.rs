//! The `minisign` signature of the manifest (`docs/10` §5).

use minisign_verify::{PublicKey, Signature};

use super::error::UpdateError;

/// The maintainer's public keys (`docs/release/signing.md`). Updates are refused when it is empty.
const KEY_FILE: &str = include_str!("../../../../packaging/minisign.pub");

/// How the base64 text of an ed25519 `minisign` public key starts (`docs/10` §5: ed25519; the
/// other algorithm of `minisign` 2 starts otherwise, and its signatures are 8 KB).
const KEY_PREFIX: &str = "RW";

/// The keys of this build: one, or two while the key is being changed; none in a build that
/// refuses updates.
pub fn keys() -> Vec<&'static str> {
    keys_of(KEY_FILE)
}

/// The keys in the text of a `minisign.pub` file; its other lines are comments.
pub(super) fn keys_of(file: &str) -> Vec<&str> {
    file.lines().map(str::trim).filter(|line| line.starts_with(KEY_PREFIX)).collect()
}

/// Checks that one of `keys` signed `message`.
///
/// # Errors
/// [`UpdateError::NoKey`] without keys, [`UpdateError::Signature`] when none of them did.
pub(super) fn verify(keys: &[&str], message: &[u8], signature: &str) -> Result<(), UpdateError> {
    if keys.is_empty() {
        return Err(UpdateError::NoKey);
    }
    let signature = Signature::decode(signature).map_err(|_| UpdateError::Signature)?;
    let is_signed = keys.iter().filter_map(|key| PublicKey::from_base64(key).ok()).any(|key| {
        // Not the legacy form, which signs the message itself instead of its hash.
        key.verify(message, &signature, false).is_ok()
    });
    if is_signed { Ok(()) } else { Err(UpdateError::Signature) }
}

#[cfg(test)]
mod tests {
    use super::super::fakes::Signer;
    use super::*;

    #[test]
    fn only_the_right_key_and_message_pass() {
        let (ours, other) = (Signer::new(), Signer::new());
        let signature = ours.sign(b"manifest");
        assert!(verify(&[&ours.public()], b"manifest", &signature).is_ok());
        assert!(verify(&[&other.public(), &ours.public()], b"manifest", &signature).is_ok());
        for (keys, message, signature) in [
            (vec![other.public()], &b"manifest"[..], signature.as_str()),
            (vec![ours.public()], b"manifesT", &signature),
            (vec![ours.public()], b"manifest", "no signature"),
            (vec!["RWnot a key".to_owned()], b"manifest", &signature),
        ] {
            let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
            assert!(matches!(verify(&keys, message, signature), Err(UpdateError::Signature)));
        }
    }

    /// The files of `minisign` 2.0.1 itself (`-G -E`, then `-S`), which `release.yml` signs with;
    /// the secret key was made for this test and is gone.
    #[test]
    fn what_minisign_writes_is_accepted() {
        let public = "untrusted comment: minisign public key 1FEF797D2A986ACB\n\
                      RWTLapgqfXnvH81F1MRhDRdXbd+nLU/W8tz8QDX/d8cgsoWL2Av/zd4J\n";
        let signature = "untrusted comment: signature from minisign secret key\n\
            RUTLapgqfXnvHyuYSiZ2WbNKGM1iniAu6Y7S3TcWXoeV93RO/xi7k9+BO3GYIi35v0ZZ/e54ZRpQuHCadWFEPP0qO+p4s2Rb6QY=\n\
            trusted comment: update.toml test\n\
            9tS+YGWSmqSKIqRZt0dB1VzunF91SjZzMvOw74w68hLpZoAanRP4F7b6oBEQ/71UxsjPXGjVZhRKKJhnkl9xAA==\n";
        let manifest = b"schema_version = 1\nversion = \"9.9.9\"\n";
        assert!(verify(&keys_of(public), manifest, signature).is_ok());
    }

    /// The older form signs the message and not its hash. This one is right (`minisign -S -l`, with a
    /// key made for this test), so only its form can be why it is refused.
    #[test]
    fn a_signature_of_the_legacy_form_is_refused() {
        let key = "RWQF2aLfvSrFQEp/6V0TYVlgyrH8OcxcbxN3f6LOQubGoFSMG/M/76f+";
        let signature = "untrusted comment: signature from minisign secret key\n\
            RWQF2aLfvSrFQM7tTT/l5IpcR8DtZsHuy4E/+pUw9UGSJ6c1EUv/Sxlc+jb10mokJ42bOKnGQwg2pbL+lIWABo5rgsqzJ6YWaAo=\n\
            trusted comment: test\n\
            6D607drwEVWSQREAafaqq60qsuKPF/59c/2Vhw0jTp/tsLezP6A8diPf76fSSGE1NeSxjSvS/mOBXkbhXKAoDA==\n";
        let parsed = Signature::decode(signature).unwrap();
        let public = PublicKey::from_base64(key).unwrap();
        assert!(public.verify(b"manifest", &parsed, true).is_ok());
        assert!(matches!(verify(&[key], b"manifest", signature), Err(UpdateError::Signature)));
    }

    /// The trusted comment is signed too: a changed one is a changed signature.
    #[test]
    fn a_changed_comment_is_refused() {
        let signer = Signer::new();
        let signature =
            signer.sign(b"manifest").replace("trusted comment: test", "trusted comment: tesT");
        assert!(signature.contains("tesT"));
        let verified = verify(&[&signer.public()], b"manifest", &signature);
        assert!(matches!(verified, Err(UpdateError::Signature)));
    }

    #[test]
    fn without_a_key_nothing_is_trusted() {
        let signature = Signer::new().sign(b"manifest");
        assert!(matches!(verify(&[], b"manifest", &signature), Err(UpdateError::NoKey)));
        assert!(keys_of("").is_empty() && keys_of("untrusted comment: soon\n").is_empty());
    }

    /// Whoever fills the file learns here, not from the users, that it is not a key.
    #[test]
    fn the_key_file_is_empty_or_holds_usable_keys() {
        assert!(keys().iter().all(|key| PublicKey::from_base64(key).is_ok()));
        assert_eq!(keys().is_empty(), KEY_FILE.trim().is_empty(), "text without a key");
    }
}
