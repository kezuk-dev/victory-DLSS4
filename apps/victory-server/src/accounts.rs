//! The accounts a server keeps (`comptes.json` beside the program), made and opened from the launcher
//! (`launcher\EnLigne.cs`): a name, and what stands for its password.
//!
//! The launcher never sends the password: it sends a secret, its SHA-256 of `victory-compte`, the name
//! in lower case and the password. The server keeps a salted, stretched BLAKE3 of that secret, never the
//! secret itself. Opening an account gives a session token (30 days); the game proves it holds one with
//! [`victory_net::proof`] of a server's nonce, so the token does not go over the line either.
//!
//! Wrong secrets are counted by address: past [`MOST_TRIES`] in [`TRIES_WINDOW`], that address is
//! refused until the window ends.

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// How long a session token holds.
const TOKEN_SECONDS: u64 = 30 * 24 * 3600;
/// Session tokens kept per account (the oldest go first): a few PCs.
const MOST_TOKENS: usize = 8;
/// BLAKE3 rounds over the salted secret.
const STRETCH: u32 = 50_000;
/// Wrong secrets an address may give in [`TRIES_WINDOW`].
const MOST_TRIES: u32 = 10;
const TRIES_WINDOW: Duration = Duration::from_secs(600);
/// New accounts an address may make in [`TRIES_WINDOW`].
const MOST_NEW: u32 = 5;
/// The shortest name.
const LEAST_NAME: usize = 3;

#[derive(Default, Serialize, Deserialize)]
struct Store {
    #[serde(default)]
    comptes: BTreeMap<String, Compte>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Compte {
    nom: String,
    sel: String,
    empreinte: String,
    cree: u64,
    #[serde(default)]
    jetons: Vec<Jeton>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Jeton {
    valeur: String,
    expire: u64,
}

pub struct Accounts {
    path: PathBuf,
    store: Mutex<Store>,
    /// By address: when its window began, wrong secrets, new accounts.
    tries: Mutex<HashMap<IpAddr, (Instant, u32, u32)>>,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// `n` random bytes from the system, in hex.
fn random_hex(n: usize) -> String {
    let mut bytes = vec![0u8; n];
    if getrandom::fill(&mut bytes).is_err() {
        // (Not expected on Windows or Linux.) Keys the system seeds for hash maps, mixed.
        use std::hash::{BuildHasher, Hasher};
        let mut h = blake3::Hasher::new();
        for i in 0..8u64 {
            let mut s = std::collections::hash_map::RandomState::new().build_hasher();
            s.write_u64(i ^ now());
            h.update(&s.finish().to_le_bytes());
        }
        h.finalize_xof().fill(&mut bytes);
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The stretched hash kept for a secret.
fn stretch(salt: &str, secret: &str) -> String {
    let mut h = blake3::Hasher::new();
    h.update(b"victory-server compte\0");
    h.update(salt.as_bytes());
    h.update(&[0]);
    h.update(secret.as_bytes());
    let mut out = h.finalize();
    for _ in 0..STRETCH {
        out = blake3::hash(out.as_bytes());
    }
    out.to_hex().to_string()
}

/// Compared over the whole length, whatever differs first.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

impl Accounts {
    /// The accounts of `path`; none if it is not there (it is made with the first one).
    pub fn load(path: PathBuf) -> Result<Accounts, String> {
        let store = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
                .map_err(|e| format!("{} illisible ({e}) : le serveur ne démarre pas pour ne pas l'écraser", path.display()))?,
            Err(_) => Store::default(),
        };
        Ok(Accounts { path, store: Mutex::new(store), tries: Mutex::new(HashMap::new()) })
    }

    fn save(&self, store: &Store) {
        let Ok(text) = serde_json::to_string_pretty(store) else { return };
        let temp = self.path.with_extension("json.tmp");
        if std::fs::write(&temp, text).is_ok() {
            let _ = std::fs::rename(&temp, &self.path);
        }
    }

    pub fn count(&self) -> usize {
        self.store.lock().unwrap_or_else(|e| e.into_inner()).comptes.len()
    }

    pub fn names(&self) -> Vec<String> {
        self.store.lock().unwrap_or_else(|e| e.into_inner()).comptes.values().map(|c| c.nom.clone()).collect()
    }

    /// Takes an account away (the server's console); false if there was none.
    pub fn remove(&self, name: &str) -> bool {
        let mut s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let gone = s.comptes.remove(&name.to_lowercase()).is_some();
        if gone {
            self.save(&s);
        }
        gone
    }

    /// Whether `from` may try again; `new`: to make an account.
    fn allowed(&self, from: IpAddr, new: bool) -> Result<(), String> {
        let mut t = self.tries.lock().unwrap_or_else(|e| e.into_inner());
        let e = t.entry(from).or_insert((Instant::now(), 0, 0));
        if e.0.elapsed() > TRIES_WINDOW {
            *e = (Instant::now(), 0, 0);
        }
        if e.1 >= MOST_TRIES {
            return Err("trop d'essais ratés depuis ton adresse : réessaie dans quelques minutes".to_owned());
        }
        if new && e.2 >= MOST_NEW {
            return Err("trop de comptes créés depuis ton adresse : réessaie plus tard".to_owned());
        }
        Ok(())
    }

    fn note(&self, from: IpAddr, wrong: bool, new: bool) {
        let mut t = self.tries.lock().unwrap_or_else(|e| e.into_inner());
        let e = t.entry(from).or_insert((Instant::now(), 0, 0));
        e.1 += u32::from(wrong);
        e.2 += u32::from(new);
    }

    /// A new session token for `c`, the expired and the oldest ones gone.
    fn token(c: &mut Compte) -> String {
        let t = now();
        c.jetons.retain(|j| j.expire > t);
        while c.jetons.len() >= MOST_TOKENS {
            c.jetons.remove(0);
        }
        let valeur = random_hex(32);
        c.jetons.push(Jeton { valeur: valeur.clone(), expire: t + TOKEN_SECONDS });
        valeur
    }

    /// A new account: its name as kept and a session token.
    pub fn register(&self, name: &str, secret: &str, from: IpAddr) -> Result<(String, String), String> {
        self.allowed(from, true)?;
        let Some(nom) = victory_net::clean_name(name).filter(|n| n == name && n.chars().count() >= LEAST_NAME) else {
            return Err("pseudo : 3 à 24 lettres, chiffres, _ - .".to_owned());
        };
        if secret.len() != 64 {
            return Err("mot de passe illisible (lanceur trop ancien ?)".to_owned());
        }
        let mut s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let key = nom.to_lowercase();
        if s.comptes.contains_key(&key) {
            return Err(format!("le pseudo {nom} est déjà pris"));
        }
        let sel = random_hex(16);
        let empreinte = stretch(&sel, secret);
        let mut c = Compte { nom: nom.clone(), sel, empreinte, cree: now(), jetons: Vec::new() };
        let jeton = Self::token(&mut c);
        s.comptes.insert(key, c);
        self.save(&s);
        drop(s);
        self.note(from, false, true);
        Ok((nom, jeton))
    }

    /// A session token for an account, if the secret is its.
    pub fn login(&self, name: &str, secret: &str, from: IpAddr) -> Result<(String, String), String> {
        self.allowed(from, false)?;
        let mut s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let Some(c) = s.comptes.get_mut(&name.to_lowercase()) else {
            drop(s);
            self.note(from, true, false);
            return Err("pseudo ou mot de passe faux".to_owned());
        };
        if !same(&stretch(&c.sel, secret), &c.empreinte) {
            drop(s);
            self.note(from, true, false);
            return Err("pseudo ou mot de passe faux".to_owned());
        }
        let jeton = Self::token(c);
        let nom = c.nom.clone();
        self.save(&s);
        Ok((nom, jeton))
    }

    /// Whether `name` holds a live session token whose proof of `nonce` is `proof`.
    pub fn verify(&self, name: &str, nonce: &str, proof: &str) -> bool {
        let s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let t = now();
        s.comptes.get(&name.to_lowercase()).is_some_and(|c| {
            c.nom.eq_ignore_ascii_case(name)
                && c.jetons.iter().filter(|j| j.expire > t).any(|j| same(&victory_net::proof(nonce, &j.valeur), proof))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(tag: &str) -> Accounts {
        let path = std::env::temp_dir().join(format!("victory-comptes-{tag}-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Accounts::load(path).unwrap()
    }

    #[test]
    fn an_account_is_made_opened_and_proven_and_kept() {
        let a = fresh("cycle");
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        let secret = "ab".repeat(32);
        let (nom, jeton) = a.register("Nova", &secret, ip).unwrap();
        assert_eq!(nom, "Nova");
        assert_eq!(jeton.len(), 64);
        assert!(a.register("nova", &secret, ip).unwrap_err().contains("déjà pris"));
        assert!(a.login("NOVA", &"cd".repeat(32), ip).is_err());
        let (nom2, jeton2) = a.login("NOVA", &secret, ip).unwrap();
        assert_eq!(nom2, "Nova");
        assert_ne!(jeton, jeton2);
        // The game proves a token without sending it.
        assert!(a.verify("Nova", "n0nce", &victory_net::proof("n0nce", &jeton2)));
        assert!(!a.verify("Nova", "n0nce", &victory_net::proof("autre", &jeton2)));
        assert!(!a.verify("Autre", "n0nce", &victory_net::proof("n0nce", &jeton2)));
        // Read back from the file; the secret itself is not in it.
        let again = Accounts::load(a.path.clone()).unwrap();
        assert!(again.verify("nova", "x", &victory_net::proof("x", &jeton)));
        let text = std::fs::read_to_string(&a.path).unwrap();
        assert!(!text.contains(&secret));
        let _ = std::fs::remove_file(&a.path);
    }

    #[test]
    fn bad_names_and_too_many_wrong_tries_are_refused() {
        let a = fresh("refus");
        let ip: IpAddr = "10.0.0.9".parse().unwrap();
        assert!(a.register("ab", &"ab".repeat(32), ip).is_err());
        assert!(a.register("a b c", &"ab".repeat(32), ip).is_err());
        a.register("Bob", &"ab".repeat(32), ip).unwrap();
        for _ in 0..MOST_TRIES {
            assert!(a.login("Bob", &"00".repeat(32), ip).unwrap_err().contains("faux"));
        }
        assert!(a.login("Bob", &"ab".repeat(32), ip).unwrap_err().contains("trop d'essais"));
        // Another address is not held back.
        assert!(a.login("Bob", &"ab".repeat(32), "10.0.0.10".parse().unwrap()).is_ok());
        let _ = std::fs::remove_file(&a.path);
    }
}
