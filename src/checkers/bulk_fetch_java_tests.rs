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
        "for (User u : repo.listUsers()) { if (Foo.equals(u.getId(), id)) return u; }\nreturn null;",
        "for (User u : repo.listUsers()) { if (users.id == id) return u; }\nreturn null;",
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
        "Collections.list(en)",
        "java.util.Collections.list(en)",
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

#[test]
fn bulk_fetch_java_ignores_exits_that_belong_to_nested_scopes() {
    for inner in [
        "switch (k) { case 1: log(); break; default: break; }",
        "while (more()) { break; }",
        "for (int i = 0; i < 2; i++) { break; }",
        "for (Item x : u.items()) { break; }",
        "do { break; } while (more());",
        "inner: for (int i = 0; i < 3; i++) { break inner; }",
        "lbl: { break lbl; }",
        "Runnable r = () -> { return; };",
        "Runnable r = new Runnable() { public void run() { return; } };",
    ] {
        let src = method(&format!(
            "for (User u : repo.listUsers()) {{ if (u.id.equals(id)) {{ {inner} }} }}\nreturn null;"
        ));
        assert!(run(&src).is_empty(), "{inner}");
    }
}

#[test]
fn bulk_fetch_java_counts_exits_that_still_leave_the_scanned_loop() {
    for inner in [
        "switch (k) { case 1: return u; default: log(); }",
        "while (more()) { return u; }",
        "log(); break;",
    ] {
        let src = method(&format!(
            "for (User u : repo.listUsers()) {{ if (u.id.equals(id)) {{ {inner} }} }}\nreturn null;"
        ));
        assert_eq!(run(&src).len(), 1, "{inner}");
    }
}

#[test]
fn bulk_fetch_java_ignores_a_match_whose_break_only_leaves_an_inner_loop() {
    let src = method(
        "for (User u : repo.listUsers()) { while (more()) { if (u.id.equals(id)) { break; } } }\nreturn null;",
    );
    assert!(run(&src).is_empty());
}

#[test]
fn bulk_fetch_java_does_not_enter_lambdas_or_anonymous_class_bodies() {
    let lambda = method(
        "Supplier<User> s = () -> { for (User u : repo.listUsers()) { if (u.id.equals(id)) return u; } return null; };\nreturn s.get();",
    );
    assert!(run(&lambda).is_empty());
    let init = method(
        "return new Object() { { for (User u : repo.listUsers()) { if (u.id.equals(id)) return; } } }.u;",
    );
    assert!(run(&init).is_empty());
}

#[test]
fn bulk_fetch_java_parallel_stream_and_extra_prefixes_are_recognised() {
    for src in [
        "for (User u : (repo.listUsers())) if (u.id == id) return u;\nreturn null;",
        "return repo.listUsers().parallelStream().filter(u -> u.id == id).findFirst().get();",
        "for (User u : repo.fetchAllUsers()) if (u.id == id) return u;\nreturn null;",
        "for (User u : repo.loadAllUsers()) if (u.id == id) return u;\nreturn null;",
    ] {
        assert_eq!(run(&method(src)).len(), 1, "{src}");
    }
}

#[test]
fn bulk_fetch_java_needs_a_single_lambda_parameter_and_filter_argument() {
    for src in [
        "return repo.listUsers().stream().filter((u, v) -> u.id == id).findFirst().get();",
        "return repo.listUsers().stream().filter(u -> u.id == id, extra).findFirst().get();",
    ] {
        assert!(run(&method(src)).is_empty(), "{src}");
    }
}

#[test]
fn bulk_fetch_java_scans_only_java_files() {
    assert_eq!(BulkFetchLinearScanJavaChecker.file_globs(), ["**/*.java"]);
}

#[test]
fn bulk_fetch_java_does_not_enter_a_local_interface_method() {
    let src = method(
        "interface Q { default void g() { for (User u : repo.listUsers()) { if (u.id == id) return; } } }\nreturn null;",
    );
    assert!(run(&src).is_empty());
}

#[test]
fn bulk_fetch_java_a_labelled_break_to_the_scanned_loop_counts() {
    let src = method(
        "outer: for (User u : repo.listUsers()) { if (u.id.equals(id)) { while (more()) { break outer; } } }\nreturn null;",
    );
    assert_eq!(run(&src).len(), 1);
}

#[test]
fn bulk_fetch_java_only_equality_methods_are_key_matches() {
    for cond in [
        "u.id.startsWith(id)",
        "u.getName().contains(id)",
        "Objects.hash(u.id, id)",
    ] {
        let for_loop = method(&format!(
            "for (User u : repo.listUsers()) if ({cond}) return u;\nreturn null;"
        ));
        assert!(run(&for_loop).is_empty(), "{cond}");
        let stream = method(&format!(
            "return repo.listUsers().stream().filter(u -> {cond}).findFirst().get();"
        ));
        assert!(run(&stream).is_empty(), "{cond}");
    }
}

#[test]
fn bulk_fetch_java_a_member_or_call_on_a_parameter_names_the_parameter() {
    for key in ["req.getId()", "req.id", "id"] {
        let src = format!(
            "class A {{ User f(Req req, String id) {{ for (User u : repo.listUsers()) if (u.getId().equals({key})) return u;\nreturn null; }} }}"
        );
        assert_eq!(run(&src).len(), 1, "{key}");
    }
    let src = "class A { User f(Req req, String id) { for (User u : repo.listUsers()) if (u.getId().equals(other.getId())) return u;\nreturn null; } }";
    assert!(run(src).is_empty());
}

#[test]
fn bulk_fetch_java_reports_the_line_of_the_stream_find_call() {
    let src = method(
        "log();\nreturn repo.listUsers()\n  .stream()\n  .filter(u -> u.getId().equals(id))\n  .findFirst().orElse(null);",
    );
    let found = run(&src);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].line, 2, "the chain starts on the `return` line");
}
