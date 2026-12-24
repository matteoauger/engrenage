//! Compatibility is evidence about a desired set, not a deployment verdict.
use std::collections::HashMap;

use downloader::mods::{ModDetail, Release, choose_release};
use serde::{Deserialize, Serialize};

use super::{Manifest, ModEntry};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModEvidence {
    pub status: String,
    pub candidate: Option<Release>,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompatibilitySnapshot {
    pub checked_at: u64,
    #[serde(default)]
    pub stale: bool,
    pub entries: HashMap<String, ModEvidence>,
}

/// VS modinfo declares minimum dependency versions; wildcards impose no bound.
/// Unknown syntax is not interpreted as compatible.
fn minimum_satisfied(actual: &str, required: &str) -> Option<bool> {
    if required.is_empty() || required == "*" {
        return Some(true);
    }
    let actual = semver::Version::parse(actual).ok()?;
    let required = semver::Version::parse(required).ok()?;
    if actual.build != semver::BuildMetadata::EMPTY
        || required.build != semver::BuildMetadata::EMPTY
    {
        return None;
    }
    Some(actual >= required)
}

pub fn issues(entry: &ModEntry, manifest: &Manifest) -> Vec<String> {
    let mut issues = Vec::new();
    if entry.side.eq_ignore_ascii_case("client") {
        issues.push("client_only".to_owned());
    }
    if entry.integrity_issue.is_some() {
        issues.push("invalid_archive".to_owned());
    }
    for (id, minimum) in &entry.dependencies {
        if id.eq_ignore_ascii_case("game") {
            match minimum_satisfied(&manifest.game_version, minimum) {
                Some(true) => {}
                Some(false) => issues.push(format!("game_constraint:{minimum}")),
                None => issues.push(format!("unknown_constraint:game:{minimum}")),
            }
        } else if id.eq_ignore_ascii_case("survival") || id.eq_ignore_ascii_case("creative") {
            // These are bundled by the game. Their independent versions are not
            // exposed by the runner inventory, so never guess a comparison.
            if !minimum.is_empty() && minimum != "*" {
                issues.push(format!("unknown_constraint:{id}:{minimum}"));
            }
        } else {
            match manifest
                .mods
                .iter()
                .find(|mod_| mod_.mod_id.eq_ignore_ascii_case(id))
            {
                None => issues.push(format!("missing_dependency:{id}")),
                Some(dependency) => match minimum_satisfied(&dependency.version, minimum) {
                    Some(true) => {}
                    Some(false) => issues.push(format!("dependency_version:{id}:{minimum}")),
                    None => issues.push(format!("unknown_constraint:{id}:{minimum}")),
                },
            }
        }
    }
    issues.sort();
    issues
}

pub fn evaluate(
    entry: &ModEntry,
    manifest: &Manifest,
    detail: &ModDetail,
    retracted: bool,
) -> ModEvidence {
    let mut issues = issues(entry, manifest);
    if retracted {
        issues.push("retracted".into());
    }
    if detail.side.eq_ignore_ascii_case("client") {
        issues.push("client_only".into());
    }
    let current = detail.releases.iter().find(|release| {
        release.release_id == entry.release_id
            && release.mod_id.eq_ignore_ascii_case(&entry.mod_id)
            && release.version == entry.version
    });
    if current.is_none() {
        issues.push("withdrawn".into());
    }
    let supported = current.is_some_and(|release| {
        release
            .compatible_game_versions
            .iter()
            .any(|tag| tag == &manifest.game_version)
    });
    let candidate = choose_release(
        &detail
            .releases
            .iter()
            .filter(|release| release.mod_id.eq_ignore_ascii_case(&entry.mod_id))
            .cloned()
            .collect::<Vec<_>>(),
        &manifest.game_version,
    )
    .filter(|release| {
        release.release_id != entry.release_id
            && minimum_satisfied(&release.version, &entry.version) == Some(true)
    });
    let blocking = issues
        .iter()
        .any(|issue| !issue.starts_with("unknown_constraint:"));
    let unknown = issues
        .iter()
        .any(|issue| issue.starts_with("unknown_constraint:"));
    let status = if blocking {
        "needs_attention"
    } else if unknown {
        "unknown"
    } else if !supported {
        if candidate.is_some() {
            "update_required"
        } else {
            "no_compatible_release"
        }
    } else if candidate.is_some() {
        "update_available"
    } else {
        "compatible"
    };
    ModEvidence {
        status: status.into(),
        candidate,
        issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, version: &str, deps: &[(&str, &str)]) -> ModEntry {
        ModEntry {
            mod_id: id.into(),
            name: id.into(),
            source: "moddb".into(),
            mod_db_id: 1,
            release_id: 1,
            version: version.into(),
            file_name: "test.zip".into(),
            sha256: String::new(),
            size_bytes: 0,
            side: "universal".into(),
            dependencies: deps
                .iter()
                .map(|(id, min)| (id.to_string(), min.to_string()))
                .collect(),
            compatible_game_versions: vec!["1.22.7".into()],
            thumbnail_file_name: None,
            integrity_issue: None,
        }
    }

    fn manifest(mods: Vec<ModEntry>) -> Manifest {
        Manifest {
            schema_version: 1,
            game_version: "1.22.7".into(),
            revision: 1,
            mods,
            check: None,
        }
    }

    fn release(id: i64, version: &str, tags: &[&str]) -> Release {
        Release {
            release_id: id,
            mod_id: "fixture".into(),
            version: version.into(),
            file_name: "test.zip".into(),
            compatible_game_versions: tags.iter().map(|tag| tag.to_string()).collect(),
            download_url: String::new(),
        }
    }

    #[test]
    fn minimum_versions_are_semver_not_lexical() {
        assert_eq!(minimum_satisfied("1.10.0", "1.9.0"), Some(true));
        assert_eq!(minimum_satisfied("1.2.0", "1.9.0"), Some(false));
        assert_eq!(minimum_satisfied("1.2.0", ">=1.0"), None);
        assert_eq!(minimum_satisfied("1.2.0", "*"), Some(true));
    }

    #[test]
    fn missing_dependency_and_game_constraint_are_distinct() {
        let current = entry(
            "fixture",
            "1.0.0",
            &[("game", "1.23.0"), ("requiredmod", "2.0.0")],
        );
        let problems = issues(&current, &manifest(vec![current.clone()]));
        assert!(problems.contains(&"game_constraint:1.23.0".to_owned()));
        assert!(problems.contains(&"missing_dependency:requiredmod".to_owned()));
        let other = entry("requiredmod", "1.0.0", &[]);
        let problems = issues(&current, &manifest(vec![current.clone(), other]));
        assert!(problems.contains(&"dependency_version:requiredmod:2.0.0".to_owned()));
    }

    #[test]
    fn compatible_current_and_newer_stable_release_yield_update() {
        let current = entry("fixture", "1.0.0", &[]);
        let set = manifest(vec![current.clone()]);
        let detail = ModDetail {
            mod_db_id: 1,
            asset_id: None,
            name: "fixture".into(),
            description: String::new(),
            side: "universal".into(),
            thumbnail: None,
            releases: vec![
                release(1, "1.0.0", &["1.22.7"]),
                release(2, "2.0.0", &["1.22.7"]),
            ],
        };
        let evidence = evaluate(&current, &set, &detail, false);
        assert_eq!(evidence.status, "update_available");
        assert_eq!(
            evidence.candidate.map(|release| release.release_id),
            Some(2)
        );
    }

    #[test]
    fn unsupported_current_release_requires_update_without_guessing_prefix() {
        let current = entry("fixture", "1.0.0", &[]);
        let set = manifest(vec![current.clone()]);
        let detail = ModDetail {
            mod_db_id: 1,
            asset_id: None,
            name: "fixture".into(),
            description: String::new(),
            side: "universal".into(),
            thumbnail: None,
            releases: vec![
                release(1, "1.0.0", &["1.22.0"]),
                release(2, "2.0.0", &["1.22.7"]),
            ],
        };
        assert_eq!(
            evaluate(&current, &set, &detail, false).status,
            "update_required"
        );
    }

    #[test]
    fn unknown_constraint_is_never_compatible() {
        let current = entry("fixture", "1.0.0", &[("survival", "1.22.7")]);
        let set = manifest(vec![current.clone()]);
        let detail = ModDetail {
            mod_db_id: 1,
            asset_id: None,
            name: "fixture".into(),
            description: String::new(),
            side: "universal".into(),
            thumbnail: None,
            releases: vec![release(1, "1.0.0", &["1.22.7"])],
        };
        assert_eq!(evaluate(&current, &set, &detail, false).status, "unknown");
    }

    #[test]
    fn no_automatic_downgrade_even_when_lower_release_is_compatible() {
        let current = entry("fixture", "2.0.0", &[]);
        let set = manifest(vec![current.clone()]);
        let detail = ModDetail {
            mod_db_id: 1,
            asset_id: None,
            name: "fixture".into(),
            description: String::new(),
            side: "universal".into(),
            thumbnail: None,
            releases: vec![
                release(1, "2.0.0", &["1.22.0"]),
                release(2, "1.5.0", &["1.22.7"]),
            ],
        };
        let evidence = evaluate(&current, &set, &detail, false);
        assert_eq!(evidence.status, "no_compatible_release");
        assert!(evidence.candidate.is_none());
    }

    #[test]
    fn retracted_current_release_preserves_separate_update_evidence() {
        let current = entry("fixture", "1.0.0", &[]);
        let set = manifest(vec![current.clone()]);
        let detail = ModDetail {
            mod_db_id: 1,
            asset_id: None,
            name: "fixture".into(),
            description: String::new(),
            side: "universal".into(),
            thumbnail: None,
            releases: vec![
                release(1, "1.0.0", &["1.22.7"]),
                release(2, "2.0.0", &["1.22.7"]),
            ],
        };
        let evidence = evaluate(&current, &set, &detail, true);
        assert_eq!(evidence.status, "needs_attention");
        assert!(evidence.issues.contains(&"retracted".to_owned()));
        assert_eq!(
            evidence.candidate.map(|release| release.release_id),
            Some(2)
        );
    }
}
