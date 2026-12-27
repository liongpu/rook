use std::{collections::BTreeSet, env, fs, path::PathBuf, process::Command};
fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    for n in [
        "scripts/verify_psl.py",
        "build/public-suffix.json",
        "crates/rook-net/data/public_suffix_list.dat",
        "crates/rook-net/data/test_psl.txt",
        "licenses/publicsuffix-MPL-2.0.txt",
    ] {
        println!("cargo:rerun-if-changed={}", root.join(n).display());
    }
    assert!(
        Command::new("python3")
            .arg(root.join("scripts/verify_psl.py"))
            .arg("--check")
            .status()
            .expect("PSL verifier unavailable")
            .success(),
        "PSL provenance gate failed"
    );
    let data =
        fs::read_to_string(root.join("crates/rook-net/data/public_suffix_list.dat")).unwrap();
    let mut groups: [BTreeSet<String>; 3] = Default::default();
    for rule in data
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with("//"))
    {
        let (index, rule) = if let Some(s) = rule.strip_prefix('!') {
            (2, s)
        } else if let Some(s) = rule.strip_prefix("*.") {
            (1, s)
        } else {
            (0, rule)
        };
        let host = url::Host::parse(rule).expect("PSL domain canonicalization failed");
        let url::Host::Domain(host) = host else {
            panic!("PSL rule is not a domain")
        };
        assert!(groups[index].insert(host), "Duplicate canonical PSL rule");
    }
    let mut out = String::new();
    for (index, name) in ["NORMAL", "WILDCARD", "EXCEPTION"].iter().enumerate() {
        out.push_str(&format!("const {name}: &[&str] = &[\n"));
        for rule in &groups[index] {
            out.push_str(&format!("{rule:?},\n"));
        }
        out.push_str("];\n");
    }
    fs::write(
        PathBuf::from(env::var("OUT_DIR").unwrap()).join("psl.rs"),
        out,
    )
    .unwrap();
}
