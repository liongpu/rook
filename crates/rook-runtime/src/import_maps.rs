//! Native import-map normalization, scoped resolution and monotonic merge state.
use std::collections::{BTreeMap, BTreeSet};
use url::Url;
pub(super) type Key = Vec<u16>;
type SpecMap = BTreeMap<Key, Option<String>>;
const MAX_MAPS: usize = 16;
const MAX_RAW: usize = 64 * 1024;
const MAX_STATE: usize = 256 * 1024;
const MAX_RULES: usize = 1024;
const MAX_RECORDS: usize = 1024;
#[derive(Clone, Default)]
struct Map {
    imports: SpecMap,
    scopes: BTreeMap<String, SpecMap>,
    integrity: BTreeMap<String, String>,
}
#[derive(Default)]
pub(super) struct ImportMaps {
    map: Map,
    resolved: BTreeSet<(String, Key, bool)>,
    record_bytes: usize,
    maps: usize,
    raw_bytes: usize,
}
pub(super) enum Input {
    Object(Vec<(Key, Input)>),
    String(Key),
    Other,
}
pub(super) fn units(scope: &v8::PinScope, value: v8::Local<v8::String>) -> Result<Key, String> {
    if value.length() > 4096 {
        return Err("module specifier/key size limit exceeded".into());
    }
    let mut units = vec![0; value.length()];
    value.write_v2(scope, 0, &mut units, v8::WriteFlags::empty());
    Ok(units)
}
/// Only traverse own data fields of freshly JSON-parsed objects. No page getters.
pub(super) fn snapshot(
    scope: &mut v8::PinScope,
    value: v8::Local<v8::Value>,
    depth: usize,
    count: &mut usize,
) -> Result<Input, String> {
    if value.is_string() {
        return Ok(Input::String(units(
            scope,
            v8::Local::try_from(value).map_err(|_| "invalid JSON string")?,
        )?));
    }
    if !value.is_object() || value.is_array() || value.is_null() {
        return Ok(Input::Other);
    }
    if depth > 3 {
        return Ok(Input::Other);
    }
    let object = v8::Local::<v8::Object>::try_from(value).map_err(|_| "invalid JSON object")?;
    let names = object
        .get_own_property_names(scope, Default::default())
        .ok_or("cannot enumerate import map")?;
    *count = count
        .checked_add(names.length() as usize)
        .ok_or("import map field count overflow")?;
    if *count > MAX_RULES * 3 {
        return Err("import map JSON field budget exceeded".into());
    }
    let mut fields = Vec::new();
    for i in 0..names.length() {
        let key = names
            .get_index(scope, i)
            .and_then(|v| v.to_string(scope))
            .ok_or("cannot read import map key")?;
        let name = units(scope, key)?;
        let value = object
            .get(scope, key.into())
            .ok_or("cannot read own JSON field")?;
        fields.push((name, snapshot(scope, value, depth + 1, count)?));
    }
    Ok(Input::Object(fields))
}
fn text(key: &[u16]) -> String {
    String::from_utf16_lossy(key)
}
fn url_like(value: &[u16], base: &str) -> Option<Url> {
    let value = text(value);
    if value.starts_with('/') || value.starts_with("./") || value.starts_with("../") {
        Url::parse(base).and_then(|u| u.join(&value)).ok()
    } else {
        Url::parse(&value).ok()
    }
}
fn normalize(key: &[u16], base: &str) -> Key {
    url_like(key, base).map_or_else(|| key.to_vec(), |url| url.as_str().encode_utf16().collect())
}
fn matches(key: &[u16], specifier: &[u16], special: bool) -> bool {
    key == specifier || special && key.last() == Some(&47) && specifier.starts_with(key)
}
fn scope_matches(scope: &str, base: &str) -> bool {
    scope == base || scope.ends_with('/') && base.starts_with(scope)
}
fn spec_map(input: Input, base: &str) -> Result<SpecMap, String> {
    let Input::Object(fields) = input else {
        return Err("import map specifier map must be an object".into());
    };
    let mut result = BTreeMap::new();
    for (key, value) in fields {
        if key.is_empty() {
            continue;
        }
        let normalized = normalize(&key, base);
        let target = if let Input::String(value) = value {
            url_like(&value, base)
                .filter(|u| !key.ends_with(&[47]) || u.as_str().ends_with('/'))
                .map(String::from)
        } else {
            None
        };
        result.insert(normalized, target);
    }
    Ok(result)
}
fn parse(input: Input, base: &str) -> Result<Map, String> {
    let Input::Object(fields) = input else {
        return Err("import map root must be an object".into());
    };
    let mut result = Map::default();
    for (key, value) in fields {
        match text(&key).as_str() {
            "imports" => result.imports = spec_map(value, base)?,
            "scopes" => {
                let Input::Object(scopes) = value else {
                    return Err("import map scopes must be an object".into());
                };
                for (scope, value) in scopes {
                    if !matches!(value, Input::Object(_)) {
                        return Err("import map scope must be an object".into());
                    }
                    if let Ok(url) = Url::parse(base).and_then(|base| base.join(&text(&scope))) {
                        result.scopes.insert(url.into(), spec_map(value, base)?);
                    }
                }
            }
            "integrity" => {
                let Input::Object(integrity) = value else {
                    return Err("import map integrity must be an object".into());
                };
                for (key, value) in integrity {
                    if let (Some(url), Input::String(value)) = (url_like(&key, base), value) {
                        result.integrity.insert(url.into(), text(&value));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(result)
}
fn map_size(map: &Map) -> (usize, usize) {
    let mut count = map.imports.len() + map.scopes.len() + map.integrity.len();
    let mut bytes = 0;
    let size = |m: &SpecMap| {
        m.iter()
            .map(|(k, v)| k.len() * 2 + v.as_ref().map_or(0, String::len))
            .sum::<usize>()
    };
    bytes += size(&map.imports);
    for (key, values) in &map.scopes {
        count += values.len();
        bytes += key.len() + size(values);
    }
    for (key, value) in &map.integrity {
        bytes += key.len() + value.len();
    }
    (count, bytes)
}
fn lookup(map: &SpecMap, key: &[u16], special: bool) -> Result<Option<String>, String> {
    for (prefix, target) in map.iter().rev() {
        if !matches(prefix, key, special) {
            continue;
        }
        let target = target
            .as_ref()
            .ok_or("import map entry blocks this specifier")?;
        if prefix == key {
            return Ok(Some(target.clone()));
        }
        let remainder = text(&key[prefix.len()..]);
        let result = Url::parse(target)
            .and_then(|url| url.join(&remainder))
            .map_err(|_| "invalid import map prefix resolution")?;
        if !result.as_str().starts_with(target) {
            return Err("import map prefix backtracking blocked".into());
        }
        return Ok(Some(result.into()));
    }
    Ok(None)
}
impl ImportMaps {
    pub fn charge(&mut self, bytes: usize) -> Result<(), String> {
        self.maps = self.maps.saturating_add(1);
        self.raw_bytes = self.raw_bytes.saturating_add(bytes);
        if self.maps > MAX_MAPS || self.raw_bytes > MAX_RAW {
            return Err("import map source/count budget exceeded".into());
        }
        Ok(())
    }
    pub fn register(&mut self, input: Input, base: &str) -> Result<(), String> {
        let mut new = parse(input, base)?;
        let mut merged = self.map.clone();
        // Existing definitions win. Remove new rules impacting a prior successful resolution.
        new.imports.retain(|key, _| {
            !self
                .resolved
                .iter()
                .any(|(_, specifier, special)| matches(key, specifier, *special))
        });
        for (scope, mut values) in new.scopes {
            values.retain(|key, _| {
                !self.resolved.iter().any(|(base, specifier, special)| {
                    scope_matches(&scope, base) && matches(key, specifier, *special)
                })
            });
            let target = merged.scopes.entry(scope).or_default();
            for (key, value) in values {
                target.entry(key).or_insert(value);
            }
        }
        for (key, value) in new.imports {
            merged.imports.entry(key).or_insert(value);
        }
        for (key, value) in new.integrity {
            merged.integrity.entry(key).or_insert(value);
        }
        let (count, bytes) = map_size(&merged);
        if count > MAX_RULES || bytes > MAX_STATE {
            return Err("import map normalized state budget exceeded".into());
        }
        self.map = merged;
        Ok(())
    }
    pub fn resolve(&mut self, key: &[u16], base: &str) -> Result<String, String> {
        if key.len() > 4096 || base.len() > 4096 {
            return Err("module specifier/base size limit exceeded".into());
        }
        let as_url = url_like(key, base);
        let normalized = normalize(key, base);
        let special = as_url.as_ref().is_none_or(|url| {
            matches!(
                url.scheme(),
                "ftp" | "file" | "http" | "https" | "ws" | "wss"
            )
        });
        let mut target = None;
        for (scope, values) in self.map.scopes.iter().rev() {
            if scope_matches(scope, base) {
                target = lookup(values, &normalized, special)?;
                if target.is_some() {
                    break;
                }
            }
        }
        if target.is_none() {
            target = lookup(&self.map.imports, &normalized, special)?;
        }
        let target = target
            .or_else(|| as_url.map(String::from))
            .ok_or("unmapped bare module specifier")?;
        let record = (base.to_owned(), normalized, special);
        if !self.resolved.contains(&record) {
            let bytes = record.0.len() + record.1.len() * 2;
            if self.resolved.len() >= MAX_RECORDS
                || self.record_bytes.saturating_add(bytes) > MAX_STATE
            {
                return Err("module resolution record budget exceeded".into());
            }
            self.record_bytes += bytes;
            self.resolved.insert(record);
        }
        Ok(target)
    }
    pub fn integrity(&self, url: &str) -> Option<String> {
        self.map.integrity.get(url).cloned()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn key(s: &str) -> Key {
        s.encode_utf16().collect()
    }
    fn object(pairs: Vec<(&str, Input)>) -> Input {
        Input::Object(pairs.into_iter().map(|(k, v)| (key(k), v)).collect())
    }
    fn string(s: &str) -> Input {
        Input::String(key(s))
    }
    #[test]
    fn scope_fallback_null_and_prefix_backtracking() {
        let mut maps = ImportMaps::default();
        maps.register(
            object(vec![
                (
                    "imports",
                    object(vec![
                        ("pkg/", string("./vendor/")),
                        ("blocked", Input::Other),
                    ]),
                ),
                (
                    "scopes",
                    object(vec![(
                        "./nested/",
                        object(vec![("pkg/", string("./scoped/"))]),
                    )]),
                ),
            ]),
            "https://example.com/app/index.html",
        )
        .unwrap();
        assert_eq!(
            maps.resolve(&key("pkg/x.js"), "https://example.com/app/nested/a.js")
                .unwrap(),
            "https://example.com/app/scoped/x.js"
        );
        assert_eq!(
            maps.resolve(&key("pkg/x.js"), "https://example.com/app/main.js")
                .unwrap(),
            "https://example.com/app/vendor/x.js"
        );
        assert!(
            maps.resolve(&key("blocked"), "https://example.com/app/main.js")
                .is_err()
        );
        assert!(
            maps.resolve(&key("pkg/../secret"), "https://example.com/app/main.js")
                .is_err()
        );
    }
    #[test]
    fn merging_keeps_resolved_bindings_and_first_definitions() {
        let mut maps = ImportMaps::default();
        let base = "https://example.com/a.js";
        assert_eq!(
            maps.resolve(&key("./x.js"), base).unwrap(),
            "https://example.com/x.js"
        );
        maps.register(
            object(vec![(
                "imports",
                object(vec![
                    ("./x.js", string("./wrong.js")),
                    ("new", string("./one.js")),
                ]),
            )]),
            base,
        )
        .unwrap();
        maps.register(
            object(vec![("imports", object(vec![("new", string("./two.js"))]))]),
            base,
        )
        .unwrap();
        assert_eq!(
            maps.resolve(&key("./x.js"), base).unwrap(),
            "https://example.com/x.js"
        );
        assert_eq!(
            maps.resolve(&key("new"), base).unwrap(),
            "https://example.com/one.js"
        );
    }
    #[test]
    fn malformed_registration_is_atomic_and_utf16_bare_keys_stay_distinct() {
        let mut maps = ImportMaps::default();
        let base = "https://example.com/";
        let bad = object(vec![
            ("imports", object(vec![("ok", string("./ok.js"))])),
            ("scopes", Input::Other),
        ]);
        assert!(maps.register(bad, base).is_err());
        assert!(maps.resolve(&key("ok"), base).is_err());
        maps.register(
            Input::Object(vec![(
                key("imports"),
                Input::Object(vec![
                    (vec![0xd800], string("./one.js")),
                    (vec![0xd801], string("./two.js")),
                ]),
            )]),
            base,
        )
        .unwrap();
        assert_eq!(
            maps.resolve(&[0xd800], base).unwrap(),
            "https://example.com/one.js"
        );
        assert_eq!(
            maps.resolve(&[0xd801], base).unwrap(),
            "https://example.com/two.js"
        );
    }
}
