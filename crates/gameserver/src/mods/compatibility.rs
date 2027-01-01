//! Compatibility is evidence about a desired set, not a deployment verdict.
use std::collections::HashMap;

use downloader::mods::{ModDetail, Release, choose_release};
use serde::{Deserialize, Serialize};

use super::{Manifest, ModEntry};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModEvidence {
    pub status: CompatibilityStatus,
    pub candidate: Option<Release>,
    pub issues: Vec<CompatibilityIssue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompatibilityStatus {
    Compatible,
    UpdateAvailable,
    UpdateRequired,
    NoCompatibleRelease,
    NeedsAttention,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum CompatibilityIssue {
    ClientOnly,
    InvalidArchive,
    GameConstraint { minimum: String },
    UnknownConstraint { id: String, minimum: String },
    MissingDependency { mod_id: String },
    DependencyVersion { mod_id: String, minimum: String },
    Retracted, // Preserved for deserializing older compatibility snapshots.
    Withdrawn,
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

fn newer_version(candidate: &str, current: &str) -> bool {
    match (
        semver::Version::parse(candidate),
        semver::Version::parse(current),
    ) {
        (Ok(candidate), Ok(current)) => candidate > current,
        _ => false,
    }
}

pub fn issues(entry: &ModEntry, manifest: &Manifest) -> Vec<CompatibilityIssue> {
    let mut issues = Vec::new();
    if entry.side.eq_ignore_ascii_case("client") {
        issues.push(CompatibilityIssue::ClientOnly);
    }
    if entry.integrity_issue.is_some() {
        issues.push(CompatibilityIssue::InvalidArchive);
    }
    for (id, minimum) in &entry.dependencies {
        if id.eq_ignore_ascii_case("game") {
            match minimum_satisfied(&manifest.game_version, minimum) {
                Some(true) => {}
                Some(false) => issues.push(CompatibilityIssue::GameConstraint {
                    minimum: minimum.clone(),
                }),
                None => issues.push(CompatibilityIssue::UnknownConstraint {
                    id: "game".into(),
                    minimum: minimum.clone(),
                }),
            }
        } else if id.eq_ignore_ascii_case("survival") || id.eq_ignore_ascii_case("creative") {
            // These are bundled by the game. Their independent versions are not
            // exposed by the runner inventory, so never guess a comparison.
            if !minimum.is_empty() && minimum != "*" {
                issues.push(CompatibilityIssue::UnknownConstraint {
                    id: id.clone(),
                    minimum: minimum.clone(),
                });
            }
        } else {
            match manifest
                .mods
                .iter()
                .find(|mod_| mod_.mod_id.eq_ignore_ascii_case(id))
            {
                None => issues.push(CompatibilityIssue::MissingDependency { mod_id: id.clone() }),
                Some(dependency) => match minimum_satisfied(&dependency.version, minimum) {
                    Some(true) => {}
                    Some(false) => issues.push(CompatibilityIssue::DependencyVersion {
                        mod_id: id.clone(),
                        minimum: minimum.clone(),
                    }),
                    None => issues.push(CompatibilityIssue::UnknownConstraint {
                        id: id.clone(),
                        minimum: minimum.clone(),
                    }),
                },
            }
        }
    }
    issues.sort();
    issues
}

pub fn evaluate(entry: &ModEntry, manifest: &Manifest, detail: &ModDetail) -> ModEvidence {
    let mut issues = issues(entry, manifest);
    if detail.side.eq_ignore_ascii_case("client") {
        issues.push(CompatibilityIssue::ClientOnly);
    }
    let current = detail.releases.iter().find(|release| {
        Some(release.release_id) == entry.release_id
            && release.mod_id.eq_ignore_ascii_case(&entry.mod_id)
            && release.version == entry.version
    });
    if entry.release_id.is_some() && current.is_none() {
        issues.push(CompatibilityIssue::Withdrawn);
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
        Some(release.release_id) != entry.release_id
            && minimum_satisfied(&release.version, &entry.version) == Some(true)
            && (entry.release_id.is_some() || newer_version(&release.version, &entry.version))
    });
    let blocking = issues
        .iter()
        .any(|issue| !matches!(issue, CompatibilityIssue::UnknownConstraint { .. }));
    let unknown = issues
        .iter()
        .any(|issue| matches!(issue, CompatibilityIssue::UnknownConstraint { .. }));
    let status = if blocking {
        CompatibilityStatus::NeedsAttention
    } else if unknown {
        CompatibilityStatus::Unknown
    } else if entry.release_id.is_none() {
        if candidate.is_some() {
            CompatibilityStatus::UpdateAvailable
        } else {
            CompatibilityStatus::Unknown
        }
    } else if !supported {
        if candidate.is_some() {
            CompatibilityStatus::UpdateRequired
        } else {
            CompatibilityStatus::NoCompatibleRelease
        }
    } else if candidate.is_some() {
        CompatibilityStatus::UpdateAvailable
    } else {
        CompatibilityStatus::Compatible
    };
    ModEvidence {
        status,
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
            mod_db_id: Some(1),
            release_id: Some(1),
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
    fn dependency_issue_has_structured_camel_case_fields() {
        let value = serde_json::to_value(CompatibilityIssue::MissingDependency {
            mod_id: "fixture".into(),
        })
        .unwrap();

        assert_eq!(
            value,
            serde_json::json!({"kind": "missing_dependency", "modId": "fixture"})
        );
    }

    #[test]
    fn missing_dependency_and_game_constraint_are_distinct() {
        let current = entry(
            "fixture",
            "1.0.0",
            &[("game", "1.23.0"), ("requiredmod", "2.0.0")],
        );
        let problems = issues(&current, &manifest(vec![current.clone()]));
        assert!(problems.contains(&CompatibilityIssue::GameConstraint {
            minimum: "1.23.0".into()
        }));
        assert!(problems.contains(&CompatibilityIssue::MissingDependency {
            mod_id: "requiredmod".into()
        }));
        let other = entry("requiredmod", "1.0.0", &[]);
        let problems = issues(&current, &manifest(vec![current.clone(), other]));
        assert!(problems.contains(&CompatibilityIssue::DependencyVersion {
            mod_id: "requiredmod".into(),
            minimum: "2.0.0".into()
        }));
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
            description_html: String::new(),
            side: "universal".into(),
            thumbnail: None,
            releases: vec![
                release(1, "1.0.0", &["1.22.7"]),
                release(2, "2.0.0", &["1.22.7"]),
            ],
        };
        let evidence = evaluate(&current, &set, &detail);
        assert_eq!(evidence.status, CompatibilityStatus::UpdateAvailable);
        assert_eq!(
            evidence.candidate.map(|release| release.release_id),
            Some(2)
        );
    }

    #[test]
    fn linked_local_mod_without_release_identity_can_offer_a_newer_release() {
        let mut current = entry("fixture", "1.0.0", &[]);
        current.source = "local".into();
        current.release_id = None;
        let set = manifest(vec![current.clone()]);
        let detail = ModDetail {
            mod_db_id: 1,
            asset_id: None,
            name: "fixture".into(),
            description: String::new(),
            description_html: String::new(),
            side: "universal".into(),
            thumbnail: None,
            releases: vec![
                release(1, "1.0.0", &["1.22.7"]),
                release(2, "2.0.0", &["1.22.7"]),
            ],
        };
        let evidence = evaluate(&current, &set, &detail);
        assert_eq!(evidence.status, CompatibilityStatus::UpdateAvailable);
        assert!(!evidence.issues.contains(&CompatibilityIssue::Withdrawn));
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
            description_html: String::new(),
            side: "universal".into(),
            thumbnail: None,
            releases: vec![
                release(1, "1.0.0", &["1.22.0"]),
                release(2, "2.0.0", &["1.22.7"]),
            ],
        };
        assert_eq!(
            evaluate(&current, &set, &detail).status,
            CompatibilityStatus::UpdateRequired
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
            description_html: String::new(),
            side: "universal".into(),
            thumbnail: None,
            releases: vec![release(1, "1.0.0", &["1.22.7"])],
        };
        assert_eq!(
            evaluate(&current, &set, &detail).status,
            CompatibilityStatus::Unknown
        );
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
            description_html: String::new(),
            side: "universal".into(),
            thumbnail: None,
            releases: vec![
                release(1, "2.0.0", &["1.22.0"]),
                release(2, "1.5.0", &["1.22.7"]),
            ],
        };
        let evidence = evaluate(&current, &set, &detail);
        assert_eq!(evidence.status, CompatibilityStatus::NoCompatibleRelease);
        assert!(evidence.candidate.is_none());
    }
}
