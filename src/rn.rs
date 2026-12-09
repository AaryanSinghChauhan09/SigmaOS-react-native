//! React Native tooling model: package.json field extraction
//! (react-native config, platforms), Metro bundler config,
//! and native-module autolinking registry.
#![forbid(unsafe_code)]

/// Target platforms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Ios,
    Android,
    Macos,
    Windows,
    Web,
}

impl Platform {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "ios" => Some(Self::Ios),
            "android" => Some(Self::Android),
            "macos" | "mac" => Some(Self::Macos),
            "windows" | "win" => Some(Self::Windows),
            "web" => Some(Self::Web),
            _ => None,
        }
    }

    /// Asset suffix used by Metro resolution (`.ios.js`, `.android.js`…).
    pub fn asset_suffix(self) -> &'static str {
        match self {
            Self::Ios => ".ios",
            Self::Android => ".android",
            Self::Macos => ".macos",
            Self::Windows => ".windows",
            Self::Web => ".web",
        }
    }

    /// Native project dir convention.
    pub fn native_dir(self) -> &'static str {
        match self {
            Self::Ios => "ios",
            Self::Android => "android",
            Self::Macos => "macos",
            Self::Windows => "windows",
            Self::Web => "web",
        }
    }
}

/// The relevant fields of a React Native app's package.json.
#[derive(Debug, Clone, Default)]
pub struct RnPackage {
    pub name: String,
    pub version: String,
    /// `react-native` version requirement.
    pub rn_version: Option<String>,
    /// `react-native-builder-bob` / codegen config presence.
    pub codegen: bool,
    /// `react-native.config.js` detected dependencies.
    pub autolinked: Vec<String>,
    /// Dependencies that are native modules.
    pub native_deps: Vec<String>,
    /// Expo presence.
    pub expo: bool,
    /// Custom metro config path if referenced.
    pub metro_config: Option<String>,
}

/// Extract RN-relevant fields from package.json text (JSON subset —
/// we reuse a flat scan since full JSON parsing isn't needed).
pub fn parse_package_json(text: &str) -> RnPackage {
    let mut pkg = RnPackage {
        name: json_string_field(text, "name").unwrap_or_default(),
        version: json_string_field(text, "version").unwrap_or_default(),
        rn_version: json_string_field(text, "react-native"),
        expo: text.contains("\"expo\"") || text.contains("expo-"),
        ..Default::default()
    };
    // dependencies block → native modules heuristics
    if let Some(deps) = json_block(text, "\"dependencies\"") {
        for key in object_keys(deps) {
            let is_native = key.contains("react-native-")
                || key.starts_with("@react-native")
                || key.contains("-native")
                || matches!(
                    key.as_str(),
                    "react-native" | "react-native-screens" | "react-native-reanimated"
                );
            if is_native && key != "react-native" {
                pkg.native_deps.push(key);
            }
        }
    }
    if text.contains("react-native.config") {
        pkg.codegen = true;
    }
    pkg
}

/// Find `"key": "value"` at top level (first occurrence).
fn json_string_field(text: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\"");
    let pos = text.find(&pat)?;
    let rest = &text[pos + pat.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('"') {
        return None;
    }
    let end = after[1..].find('"')?;
    Some(after[1..1 + end].to_string())
}

/// Extract a `{...}` block following `"key":`.
fn json_block<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("{key}:");
    let pos = text.find(&pat)?;
    let rest = &text[pos + pat.len()..];
    let start = rest.find('{')?;
    let mut depth = 0i32;
    for (i, c) in rest[start..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&rest[start..=start + i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Top-level keys of a JSON object text (naive: splits on `","` at depth 1).
fn object_keys(block: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let inner = block.trim().trim_start_matches('{').trim_end_matches('}');
    let mut depth = 0i32;
    let mut cur = String::new();
    for c in inner.chars() {
        match c {
            '{' | '[' => {
                depth += 1;
                cur.push(c);
            }
            '}' | ']' => {
                depth -= 1;
                cur.push(c);
            }
            ',' if depth == 0 => {
                if let Some(k) = first_key(&cur) {
                    keys.push(k);
                }
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    if let Some(k) = first_key(&cur) {
        keys.push(k);
    }
    keys
}

fn first_key(segment: &str) -> Option<String> {
    let t = segment.trim();
    if !t.starts_with('"') {
        return None;
    }
    let end = t[1..].find('"')?;
    Some(t[1..1 + end].to_string())
}

// ---------- metro config ----------

/// A parsed `metro.config.js` (CommonJS subset).
#[derive(Debug, Clone, Default)]
pub struct MetroConfig {
    /// `watchFolders` entries.
    pub watch_folders: Vec<String>,
    /// `resolver.sourceExts` additions.
    pub source_exts: Vec<String>,
    /// `resolver.assetExts`.
    pub asset_exts: Vec<String>,
    /// `server.port`.
    pub port: Option<u16>,
    /// `maxWorkers`.
    pub max_workers: Option<u32>,
    /// `transformer` options present.
    pub transformer: bool,
}

/// Parse a metro config JS file (regex-free naive scanner for
/// `key: value` and `key: [...]` inside the exported object).
pub fn parse_metro_config(js: &str) -> MetroConfig {
    let mut cfg = MetroConfig::default();
    if js.contains("watchFolders") {
        cfg.watch_folders = extract_string_list(js, "watchFolders");
    }
    if js.contains("sourceExts") {
        cfg.source_exts = extract_string_list(js, "sourceExts");
    }
    if js.contains("assetExts") {
        cfg.asset_exts = extract_string_list(js, "assetExts");
    }
    if let Some(p) = extract_number(js, "port") {
        cfg.port = Some(p as u16);
    }
    if let Some(w) = extract_number(js, "maxWorkers") {
        cfg.max_workers = Some(w as u32);
    }
    cfg.transformer = js.contains("transformer");
    cfg
}

/// Extract `key: ["a", "b"]` string list.
fn extract_string_list(js: &str, key: &str) -> Vec<String> {
    let pat = format!("{key}:");
    let Some(pos) = js.find(&pat) else {
        return Vec::new();
    };
    let rest = &js[pos + pat.len()..];
    let Some(start) = rest.find('[') else {
        return Vec::new();
    };
    let Some(end) = rest[start..].find(']') else {
        return Vec::new();
    };
    rest[start + 1..start + end]
        .split(',')
        .filter_map(|s| {
            let s = s.trim().trim_matches('"').trim_matches('\'');
            if s.is_empty() {
                None
            } else {
                Some(s.to_string())
            }
        })
        .collect()
}

fn extract_number(js: &str, key: &str) -> Option<f64> {
    let pat = format!("{key}:");
    let pos = js.find(&pat)?;
    let rest = js[pos + pat.len()..].trim_start();
    let num_str: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    num_str.parse().ok()
}

// ---------- autolinking ----------

/// A native module discovered by autolinking.
#[derive(Debug, Clone)]
pub struct NativeModule {
    pub name: String,
    /// Package that provides it.
    pub package: String,
    pub platforms: Vec<Platform>,
    /// Whether it needs codegen (RN 0.60+ turbo modules).
    pub codegen: bool,
    /// iOS pod name.
    pub ios_pod: Option<String>,
    /// Android gradle module name.
    pub android_module: Option<String>,
}

/// Registry of known native modules (subset — real list is huge).
pub const KNOWN_MODULES: &[(&str, &[&str], bool)] = &[
    ("react-native-screens", &["ios", "android"], false),
    ("react-native-reanimated", &["ios", "android"], true),
    ("react-native-gesture-handler", &["ios", "android"], false),
    ("react-native-safe-area-context", &["ios", "android"], false),
    ("react-native-svg", &["ios", "android"], true),
    ("react-native-webview", &["ios", "android"], false),
    ("react-native-fs", &["ios", "android"], false),
    ("react-native-camera", &["ios", "android"], false),
    (
        "@react-native-community/netinfo",
        &["ios", "android"],
        false,
    ),
    ("react-native-mmkv", &["ios", "android"], true),
];

/// Look up a package name in the known-modules table.
pub fn lookup_module(pkg: &str) -> Option<NativeModule> {
    KNOWN_MODULES
        .iter()
        .find(|(n, _, _)| *n == pkg)
        .map(|(name, platforms, codegen)| NativeModule {
            name: name.to_string(),
            package: name.to_string(),
            platforms: platforms
                .iter()
                .filter_map(|p| Platform::parse(p))
                .collect(),
            codegen: *codegen,
            ios_pod: Some(
                name.trim_start_matches("@")
                    .replace('/', "-")
                    .replace("react-native-", "RN"),
            ),
            android_module: Some(name.rsplit('/').next().unwrap_or(name).replace('-', "_")),
        })
}

/// Resolve which native modules apply for a set of target platforms.
pub fn modules_for_platforms(pkgs: &[String], platforms: &[Platform]) -> Vec<NativeModule> {
    pkgs.iter()
        .filter_map(|p| lookup_module(p))
        .filter(|m| m.platforms.iter().any(|p| platforms.contains(p)))
        .collect()
}

/// Metro resolution order for a module specifier + platform:
/// platform-specific file first, then generic.
pub fn resolve_candidates(specifier: &str, platform: Platform) -> Vec<String> {
    let suffix = platform.asset_suffix();
    vec![
        format!("{specifier}{suffix}"),
        format!("{specifier}/index{suffix}"),
        specifier.to_string(),
        format!("{specifier}/index"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_package_json() {
        let json = r#"{
  "name": "myapp",
  "version": "1.0.0",
  "dependencies": {
    "react": "18.2.0",
    "react-native": "0.72.0",
    "react-native-screens": "^3.0.0",
    "react-native-mmkv": "^2.0.0",
    "lodash": "^4.0.0"
  }
}"#;
        let pkg = parse_package_json(json);
        assert_eq!(pkg.name, "myapp");
        assert_eq!(pkg.rn_version.as_deref(), Some("0.72.0"));
        assert!(pkg
            .native_deps
            .contains(&"react-native-screens".to_string()));
        assert!(pkg.native_deps.contains(&"react-native-mmkv".to_string()));
        assert!(!pkg.native_deps.contains(&"lodash".to_string()));
        assert!(!pkg.expo);
    }

    #[test]
    fn parses_metro_config() {
        let js = r#"
module.exports = {
  watchFolders: ['../shared'],
  resolver: { sourceExts: ['js', 'jsx', 'ts'], assetExts: ['png', 'ttf'] },
  server: { port: 8081 },
  maxWorkers: 4,
  transformer: { babelTransformerPath: require.resolve('...') }
};
"#;
        let cfg = parse_metro_config(js);
        assert_eq!(cfg.watch_folders, vec!["../shared"]);
        assert_eq!(cfg.source_exts, vec!["js", "jsx", "ts"]);
        assert_eq!(cfg.port, Some(8081));
        assert_eq!(cfg.max_workers, Some(4));
        assert!(cfg.transformer);
    }

    #[test]
    fn platform_resolution() {
        let cands = resolve_candidates("./Button", Platform::Ios);
        assert_eq!(cands[0], "./Button.ios");
        assert_eq!(cands[2], "./Button");
        let m = lookup_module("react-native-mmkv").unwrap();
        assert!(m.codegen);
        assert!(m.platforms.contains(&Platform::Android));
    }

    #[test]
    fn filters_modules_by_platform() {
        let pkgs = vec![
            "react-native-screens".to_string(),
            "react-native-webview".to_string(),
        ];
        let mods = modules_for_platforms(&pkgs, &[Platform::Ios]);
        assert_eq!(mods.len(), 2);
        let mods_web = modules_for_platforms(&pkgs, &[Platform::Web]);
        assert!(mods_web.is_empty());
    }
}
