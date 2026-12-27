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
    println!("cargo:rerun-if-env-changed=ROOK_SKIP_PYTHON_VERIFY");
    if env::var_os("ROOK_SKIP_PYTHON_VERIFY").is_none() {
        let script = root.join("scripts/verify_psl.py");
        let ok = ["python3", "python"].iter().any(|bin| {
            Command::new(bin)
                .arg(&script)
                .arg("--check")
                .status()
                .is_ok_and(|s| s.success())
        });
        assert!(
            ok,
            "PSL provenance gate failed (install python3 or set ROOK_SKIP_PYTHON_VERIFY=1 for pre-verified trees)"
        );
    }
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
