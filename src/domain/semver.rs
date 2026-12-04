//! Versiones tolerantes: `1`, `1.2`, `1.2.3-rc.1+build`, `v0.4.0` (Go).
use serde::Serialize;
use std::cmp::Ordering;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Bump {
    Major,
    Minor,
    Patch,
    Pre,
    Other,
}

impl Version {
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().trim_start_matches('v');
        let s = s.split('+').next()?;
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, p.to_string()),
            None => (s, String::new()),
        };
        let mut it = core.split('.');
        let major = it.next()?.parse().ok()?;
        let minor = it.next().map(str::parse).transpose().ok()?.unwrap_or(0);
        let patch = it.next().map(str::parse).transpose().ok()?.unwrap_or(0);
        if it.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }

    fn cmp_pre(a: &str, b: &str) -> Ordering {
        match (a.is_empty(), b.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                for (x, y) in a.split('.').zip(b.split('.')) {
                    let o = match (x.parse::<u64>(), y.parse::<u64>()) {
                        (Ok(i), Ok(j)) => i.cmp(&j),
                        (Ok(_), Err(_)) => Ordering::Less,
                        (Err(_), Ok(_)) => Ordering::Greater,
                        _ => x.cmp(y),
                    };
                    if o != Ordering::Equal {
                        return o;
                    }
                }
                a.split('.').count().cmp(&b.split('.').count())
            }
        }
    }
}

impl Ord for Version {
    fn cmp(&self, o: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(o.major, o.minor, o.patch))
            .then_with(|| Self::cmp_pre(&self.pre, &o.pre))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// Compara dos cadenas de versión; si alguna no es semver cae a orden lexicográfico.
pub fn compare(a: &str, b: &str) -> Ordering {
    match (Version::parse(a), Version::parse(b)) {
        (Some(x), Some(y)) => x.cmp(&y).then_with(|| a.cmp(b)),
        _ => a.cmp(b),
    }
}

/// Tipo de salto entre dos versiones (simétrico) y si rompe compatibilidad con semántica caret.
pub fn bump(a: &str, b: &str) -> (Bump, bool) {
    let (Some(x), Some(y)) = (Version::parse(a), Version::parse(b)) else {
        return (Bump::Other, true);
    };
    if x.major != y.major {
        (Bump::Major, true)
    } else if x.minor != y.minor {
        (Bump::Minor, x.major == 0)
    } else if x.patch != y.patch {
        // En 0.0.x cada patch es incompatible (caret ^0.0.3 = =0.0.3).
        (Bump::Patch, x.major == 0 && x.minor == 0)
    } else if x.pre != y.pre {
        (Bump::Pre, true)
    } else {
        (Bump::Other, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_variants() {
        assert_eq!(Version::parse("v1.2.3").unwrap().patch, 3);
        assert_eq!(
            Version::parse("2").unwrap(),
            Version {
                major: 2,
                minor: 0,
                patch: 0,
                pre: String::new()
            }
        );
        assert_eq!(Version::parse("1.0.0-rc.1+abc").unwrap().pre, "rc.1");
        assert!(Version::parse("1.2.3.4").is_none());
        assert!(Version::parse("latest").is_none());
    }

    #[test]
    fn ordering_with_prerelease() {
        let mut v = ["1.0.0", "1.0.0-rc.2", "1.0.0-rc.10", "0.9.9", "1.0.0-alpha"];
        v.sort_by(|a, b| compare(a, b));
        assert_eq!(
            v,
            ["0.9.9", "1.0.0-alpha", "1.0.0-rc.2", "1.0.0-rc.10", "1.0.0"]
        );
    }

    #[test]
    fn caret_breaking_rules() {
        assert_eq!(bump("1.4.0", "2.0.0"), (Bump::Major, true));
        assert_eq!(bump("1.4.0", "1.5.0"), (Bump::Minor, false));
        assert_eq!(bump("0.4.0", "0.5.0"), (Bump::Minor, true));
        assert_eq!(bump("0.4.0", "0.4.1"), (Bump::Patch, false));
        assert_eq!(bump("0.0.3", "0.0.4"), (Bump::Patch, true));
        assert_eq!(bump("git-abc", "git-def"), (Bump::Other, true));
    }
}
