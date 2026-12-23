use super::*;
use crate::architecture_checks::ArchFinding;

fn scoped(scope: &[&str]) -> Check {
    Check {
        name: "import-cycle".to_string(),
        command: None,
        checker: None,
        architecture_checker: Some("import-cycle".to_string()),
        severity: Severity::Advisory,
        scope: scope.iter().map(|s| s.to_string()).collect(),
        triggers: vec!["batch".to_string()],
        message: None,
        output_format: None,
        options: None,
    }
}

fn finding(file: Option<&str>, related: &[&str]) -> ArchFinding {
    ArchFinding {
        file: file.map(PathBuf::from),
        line: Some(1),
        message: "m".to_string(),
        severity_override: None,
        operation: None,
        related_files: related.iter().map(PathBuf::from).collect(),
    }
}

#[test]
#[allow(non_snake_case)]
fn retain_in_scope_should_KeepFinding_When_AnchorOutOfScopeButRelatedInScope() {
    let check = scoped(&["!**/vendor/**"]);
    let kept = retain_in_scope(
        vec![finding(Some("/r/vendor/a.go"), &["/r/pkg/b.go"])],
        &check,
        Path::new("/r"),
    );
    assert_eq!(kept.len(), 1);
}

#[test]
#[allow(non_snake_case)]
fn retain_in_scope_should_DropFinding_When_AllLocationsOutOfScope() {
    let check = scoped(&["!**/vendor/**"]);
    let kept = retain_in_scope(
        vec![finding(Some("/r/vendor/a.go"), &["/r/vendor/b.go"])],
        &check,
        Path::new("/r"),
    );
    assert!(kept.is_empty());
}

#[test]
#[allow(non_snake_case)]
fn retain_in_scope_should_KeepRepoLevelFinding_When_NoFile() {
    let check = scoped(&["!**/vendor/**"]);
    let kept = retain_in_scope(vec![finding(None, &[])], &check, Path::new("/r"));
    assert_eq!(kept.len(), 1);
}
