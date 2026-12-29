use super::*;

fn run(src: &str) -> Vec<Finding> {
    crate::test_support::check_java_source(&BulkFetchLinearScanJavaChecker, src).unwrap()
}

fn method(body: &str) -> String {
    format!("class A {{ User f(String id) {{ {body} }} }}")
}

#[test]
fn bulk_fetch_java_flags_for_loop_that_returns_on_match() {
    let src = method(
        "List<User> us = repo.listUsers();\nfor (User u : us) {\n if (u.getId().equals(id)) { return u; }\n}\nreturn null;",
    );
    let found = run(&src);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].line, 2);
    assert!(found[0].message.contains("`listUsers`"));
}

#[test]
fn bulk_fetch_java_recognises_each_key_comparison_shape() {
    for cond in [
        "u.getId().equals(id)",
        "id.equals(u.getId())",
        "u.id == id",
        "Objects.equals(u.getId(), id)",
        "u.getName().equalsIgnoreCase(id)",
    ] {
        let src = method(&format!(
            "for (User u : repo.getAllUsers()) if ({cond}) return u;\nreturn null;"
        ));
        assert_eq!(run(&src).len(), 1, "{cond}");
    }
}

#[test]
fn bulk_fetch_java_flags_stream_filter_find_first() {
    for src in [
        "return repo.listUsers().stream().filter(u -> u.getId().equals(id)).findFirst().orElse(null);",
        "List<User> us = repo.findAllUsers();\nreturn us.stream().filter((u) -> u.id == id).findAny().get();",
    ] {
        assert_eq!(run(&method(src)).len(), 1, "{src}");
    }
}

#[test]
fn bulk_fetch_java_break_ends_the_scan_like_return() {
    let src = method(
        "User r = null;\nfor (User u : repo.listUsers()) { if (u.id == id) { r = u; break; } }\nreturn r;",
    );
    assert_eq!(run(&src).len(), 1);
}

#[test]
fn bulk_fetch_java_is_silent_on_other_scans() {
    for body in [
        "for (User u : repo.listUsers()) { if (u.getId().equals(id)) { log(u); } }\nreturn null;",
        "for (User u : repo.listUsers()) { if (u.isActive()) { return u; } }\nreturn null;",
        "for (User u : repo.listUsers()) { if (u.getId().equals(\"x\")) { return u; } }\nreturn null;",
        "for (User u : repo.listen()) { if (u.getId().equals(id)) { return u; } }\nreturn null;",
        "for (User u : repo.loadMap()) { if (u.getId().equals(id)) { return u; } }\nreturn null;",
        "return repo.listUsers().stream().filter(u -> u.isActive()).findFirst().get();",
        "return repo.listUsers().stream().filter(u -> u.id != id).findFirst().get();",
        "return repo.listUsers().stream().filter(u -> u.id == id).collect(toList());",
        "return repo.getUser(id);",
    ] {
        assert!(run(&method(body)).is_empty(), "{body}");
    }
}

#[test]
fn bulk_fetch_java_filesystem_and_iterator_names_are_not_fetches() {
    for call in [
        "dir.listFiles()",
        "Files.list(path)",
        "xs.listIterator()",
        "File.listRoots()",
    ] {
        let src = method(&format!(
            "for (User u : {call}) {{ if (u.getName().equals(id)) {{ return u; }} }}\nreturn null;"
        ));
        assert!(run(&src).is_empty(), "{call}");
    }
    let src = method("for (User u : repo.list()) { if (u.id == id) return u; }\nreturn null;");
    assert_eq!(run(&src).len(), 1);
}

#[test]
fn bulk_fetch_java_respects_rebinding() {
    let src = method(
        "List<User> us = repo.listUsers();\nus = other();\nfor (User u : us) { if (u.id == id) return u; }\nreturn null;",
    );
    assert!(run(&src).is_empty());
}

#[test]
fn bulk_fetch_java_needs_a_parameter_to_compare() {
    let src = "class A { User f() { for (User u : repo.listUsers()) { if (u.id == 1) return u; } return null; } }";
    assert!(run(src).is_empty());
}

#[test]
fn bulk_fetch_java_scans_a_lambda_or_inner_method_on_its_own_parameters() {
    let src = "class A { Runnable f(String id) { return new Runnable() { public void run() { for (User u : repo.listUsers()) { if (u.id == id) return; } } }; } }";
    assert!(run(src).is_empty());
    let own = "class A { Runnable f(String x) { return new Runnable() { public User g(String id) { for (User u : repo.listUsers()) { if (u.id == id) return u; } return null; } }; } }";
    assert_eq!(run(own).len(), 1);
}

#[test]
fn bulk_fetch_java_skips_test_paths() {
    let src = method("return repo.listUsers().stream().filter(u -> u.id == id).findFirst().get();");
    let at =
        |path| crate::checker::run_checker_configured(NAME, Path::new(path), &src, None).unwrap();
    assert_eq!(at("src/main/java/A.java").len(), 1);
    assert!(at("src/test/java/ATest.java").is_empty());
}
