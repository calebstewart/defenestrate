//! gcr's secret exchange, `sx-aes-1`, as `gcr-secret-exchange.c` does it: each side has a
//! Diffie-Hellman number in RFC 3526's group of 1536 bits, HKDF-SHA256 makes an AES-128 key
//! of what they share, and a secret goes across in CBC with PKCS#7. What is said is a
//! section of a GLib key file, with the values in base64.
//!
//! libgcrypt writes numbers with as few bytes as they take, also the one they share, which
//! goes into HKDF like that. Padding that would fail one exchange in 256.

use crate::guard::Secret;
use aes::cipher::{BlockModeEncrypt, KeyIvInit, block_padding::Pkcs7};
use base64::{Engine, engine::general_purpose::STANDARD};
use crypto_bigint::{
    Odd, U1536, Uint,
    modular::{FixedMontyForm, FixedMontyParams},
};
use sha2::Sha256;
use std::{fmt::Write, io};
use zeroize::Zeroize;

const PROTOCOL: &str = "sx-aes-1";
/// RFC 3526, group 5. Its generator is 2.
const PRIME: &str = "\
    FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74020BBEA63B139B22514A0879\
    8E3404DDEF9519B3CD3A431B302B0A6DF25F14374FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B\
    0BFF5CB6F406B7EDEE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3DC2007CB8A163BF0598DA4836\
    1C55D39A69163FA8FD24CF5F83655D23DCA3AD961C62F356208552BB9ED529077096966D670C354E4ABC9804\
    F1746C08CA237327FFFFFFFFFFFFFFFF";
const BYTES: usize = 1536 / 8;
const KEY: usize = 16;
const IV: usize = 16;
/// How long a secret may be that goes across.
const LONGEST: usize = 4000;

type Number = U1536;

fn prime() -> Odd<Number> {
    Odd::<Number>::from_be_hex(PRIME)
}

fn params() -> FixedMontyParams<{ Number::LIMBS }> {
    // The prime is no secret.
    FixedMontyParams::new_vartime(prime())
}

/// `base` to the power of the secret `exponent`, in the group.
fn power(base: &Number, exponent: &Number) -> Number {
    FixedMontyForm::new(base, &params())
        .pow(exponent)
        .retrieve()
}

/// The bytes of a number, without the zeros in front, as libgcrypt writes it.
fn shortest(bytes: &[u8]) -> &[u8] {
    let zeros = bytes.iter().take_while(|byte| **byte == 0).count();
    &bytes[zeros..]
}

/// One side of it. Ours has no secret to receive, and forgets any that comes.
pub struct Exchange {
    /// Our number, `BYTES` of it.
    private: Secret,
    /// What we tell the other side, as libgcrypt would.
    public: Vec<u8>,
    /// What we share with the other side once we know its number.
    key: Option<Secret>,
}

impl Exchange {
    pub fn new() -> io::Result<Exchange> {
        let private = Secret::filled(BYTES, |room| {
            loop {
                getrandom::fill(room).ok()?;
                // Below half of the prime, as gcr has it, and not 0 or 1.
                room[0] &= 0x7f;
                if shortest(room).len() > 1 || room[BYTES - 1] > 1 {
                    return Some(BYTES);
                }
            }
        })?
        .ok_or_else(|| io::Error::other("no random numbers"))?;
        let mut exponent = Number::from_be_slice(private.bytes().unwrap_or_default());
        let mut public = power(&Number::from_u8(2), &exponent).to_be_bytes();
        exponent.zeroize();
        let shown = shortest(public.as_slice()).to_vec();
        public.zeroize();
        Ok(Exchange {
            private,
            public: shown,
            key: None,
        })
    }

    /// What we say first: our number.
    pub fn begin(&self) -> String {
        self.say(&[("public", &self.public)])
    }

    /// Take what the other side says. Its first number makes the key, and later ones
    /// change nothing, as with gcr. False if that is not an exchange, or its number is no
    /// good.
    pub fn receive(&mut self, text: &str) -> bool {
        if self.key.is_some() {
            return parse(text).is_some();
        }
        let Some(said) = parse(text) else {
            return false;
        };
        let Some(theirs) = said.get("public").and_then(|public| peer(public)) else {
            return false;
        };
        match self.derive(&theirs) {
            Ok(Some(key)) => {
                self.key = Some(key);
                true
            }
            Ok(None) => false,
            Err(error) => {
                tracing::error!("no memory for a key: {error}");
                false
            }
        }
    }

    fn derive(&self, theirs: &Number) -> io::Result<Option<Secret>> {
        let mut exponent = Number::from_be_slice(self.private.bytes().unwrap_or_default());
        let mut shared = power(theirs, &exponent).to_be_bytes();
        exponent.zeroize();
        let key = Secret::filled(KEY, |key| {
            let input = shortest(shared.as_slice());
            let hkdf = hkdf::Hkdf::<Sha256>::new(None, input);
            hkdf.expand(&[], key).ok()?;
            Some(KEY)
        });
        shared.zeroize();
        key
    }

    /// Our number, and this secret if there is one. Nothing before the other side has
    /// said its number, or if the secret will not go.
    pub fn send(&self, secret: Option<&Secret>) -> Option<String> {
        let key = self.key.as_ref()?.bytes()?;
        let Some(secret) = secret else {
            return Some(self.begin());
        };
        let plain = secret.bytes()?;
        if plain.len() > LONGEST {
            return None;
        }
        let mut iv = [0u8; IV];
        getrandom::fill(&mut iv).ok()?;
        let padded = (plain.len() / 16 + 1) * 16;
        let mut sealed = None;
        let room = Secret::filled(padded, |room| {
            room[..plain.len()].copy_from_slice(plain);
            let encryptor = cbc::Encryptor::<aes::Aes128>::new_from_slices(key, &iv).ok()?;
            let done = encryptor.encrypt_padded::<Pkcs7>(room, plain.len()).ok()?;
            sealed = Some(done.to_vec());
            Some(0)
        });
        drop(room);
        let sealed = sealed?;
        Some(self.say(&[("public", &self.public), ("secret", &sealed), ("iv", &iv)]))
    }

    fn say(&self, values: &[(&str, &[u8])]) -> String {
        let mut said = format!("[{PROTOCOL}]\n");
        for (name, value) in values {
            let _ = writeln!(said, "{name}={}", STANDARD.encode(value));
        }
        said
    }

    /// The secret in what the other side says, as the other side of ours would read it. Only
    /// the tests' clients want one.
    #[cfg(test)]
    pub fn open(&mut self, text: &str) -> Option<Secret> {
        if !self.receive(text) {
            return None;
        }
        let said = parse(text)?;
        let key = self.key.as_ref()?.bytes()?;
        let sealed = STANDARD.decode(said.get("secret")?.trim()).ok()?;
        let iv = STANDARD.decode(said.get("iv")?.trim()).ok()?;
        use aes::cipher::BlockModeDecrypt;
        let decryptor = cbc::Decryptor::<aes::Aes128>::new_from_slices(key, &iv).ok()?;
        Secret::filled(sealed.len(), |room| {
            room.copy_from_slice(&sealed);
            Some(decryptor.decrypt_padded::<Pkcs7>(room).ok()?.len())
        })
        .ok()?
    }
}

/// The values of our section, if that is there.
fn parse(text: &str) -> Option<std::collections::HashMap<String, String>> {
    let mut values = std::collections::HashMap::new();
    let mut ours = None;
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(group) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            ours = Some(group == PROTOCOL);
            continue;
        }
        let (name, value) = line.split_once('=')?;
        match ours {
            Some(true) => {
                values.insert(name.trim().to_owned(), value.trim().to_owned());
            }
            Some(false) => {}
            // A key file has nothing before its first group.
            None => return None,
        }
    }
    (ours.is_some() && text.contains(&format!("[{PROTOCOL}]"))).then_some(values)
}

/// The other side's number, if it is one that does not give ours away: from 2 to p − 2.
fn peer(public: &str) -> Option<Number> {
    let bytes = STANDARD.decode(public.trim()).ok()?;
    let bytes = shortest(&bytes);
    if bytes.len() > BYTES {
        return None;
    }
    let mut padded = [0u8; BYTES];
    padded[BYTES - bytes.len()..].copy_from_slice(bytes);
    let number = Number::from_be_slice(&padded);
    let top = prime().get().wrapping_sub(&Uint::ONE);
    let fine = number.cmp_vartime(&Number::ONE).is_gt() && number.cmp_vartime(&top).is_lt();
    fine.then_some(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret(text: &str) -> Secret {
        Secret::filled(text.len(), |room| {
            room.copy_from_slice(text.as_bytes());
            Some(text.len())
        })
        .unwrap()
        .unwrap()
    }

    fn with_public(bytes: &[u8]) -> String {
        format!("[sx-aes-1]\npublic={}\n", STANDARD.encode(bytes))
    }

    /// Both sides, as a prompter and gcr's client go about it.
    #[test]
    fn a_secret_goes_across() {
        let mut prompter = Exchange::new().unwrap();
        let mut client = Exchange::new().unwrap();
        assert!(client.receive(&prompter.begin()));
        assert!(prompter.receive(&client.send(None).unwrap()));
        for word in [
            "hunter2",
            "",
            "exactly sixteen!",
            "ünïcödé and more than one block",
        ] {
            let sent = prompter.send(Some(&secret(word))).unwrap();
            let got = client.open(&sent).unwrap();
            assert_eq!(got.bytes().unwrap(), word.as_bytes());
        }
        // Without a secret it only says its number.
        let sent = prompter.send(None).unwrap();
        assert!(sent.starts_with("[sx-aes-1]\npublic=") && !sent.contains("secret="));
    }

    #[test]
    fn nothing_goes_before_the_other_side_has_a_number() {
        let prompter = Exchange::new().unwrap();
        assert!(prompter.send(Some(&secret("hunter2"))).is_none());
    }

    #[test]
    fn numbers_that_give_ours_away_are_refused() {
        let prime = prime().get().to_be_bytes();
        let p = prime.as_slice();
        let mut less = p.to_vec();
        *less.last_mut().unwrap() -= 1;
        for bad in [vec![0], vec![1], less, p.to_vec(), vec![0xff; BYTES + 1]] {
            let mut prompter = Exchange::new().unwrap();
            assert!(!prompter.receive(&with_public(&bad)));
        }
        let mut prompter = Exchange::new().unwrap();
        assert!(prompter.receive(&with_public(&[2])));
    }

    #[test]
    fn what_is_no_exchange_is_refused() {
        let mut prompter = Exchange::new().unwrap();
        for bad in [
            "",
            "public=AAAA\n",
            "[other]\npublic=Ag==\n",
            "[sx-aes-1]\npublic=not base64!\n",
            "[sx-aes-1]\n",
        ] {
            assert!(!prompter.receive(bad), "{bad:?}");
        }
        assert!(prompter.receive("# gcr's\n[sx-aes-1]\npublic=Ag==\n[other]\nx=y\n"));
    }

    #[test]
    fn numbers_are_written_as_libgcrypt_does() {
        assert_eq!(shortest(&[0, 0, 1, 0]), &[1, 0]);
        assert_eq!(shortest(&[0, 0]), &[] as &[u8]);
        let prompter = Exchange::new().unwrap();
        assert_ne!(prompter.public.first(), Some(&0));
    }
}
