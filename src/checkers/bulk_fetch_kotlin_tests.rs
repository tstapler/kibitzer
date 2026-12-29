use super::*;

fn run(src: &str) -> Vec<Finding> {
    crate::test_support::check_kotlin_source(&BulkFetchLinearScanKotlinChecker, src).unwrap()
}

fn func(body: &str) -> String {
    format!("fun f(id: String): User? {{\n{body}\n}}")
}

#[test]
fn bulk_fetch_kotlin_flags_for_loop_that_returns_on_match() {
    let src = func(
        "val us = repo.listUsers()\nfor (u in us) {\n if (u.id == id) return u\n}\nreturn null",
    );
    let found = run(&src);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].line, 3);
    assert!(found[0].message.contains("`listUsers`"));
}

#[test]
fn bulk_fetch_kotlin_flags_lookup_lambdas() {
    for body in [
        "return repo.listUsers().first { it.id == id }",
        "return repo.getAllUsers().firstOrNull { u -> u.id == id }",
        "val xs = repo.findAllUsers()\nreturn xs.find { id == it.id }",
        "return repo.listUsers().asSequence().singleOrNull { it.id.equals(id) }",
        "return listUsers().last { it?.id == id }",
        "return repo.listUsers().first { it.id == id?.trim() }",
        "return (repo.listUsers()).first { it.id == id }",
        "for (u in (repo.listUsers())) { if (u.id == id) return u }\nreturn null",
    ] {
        assert_eq!(run(&func(body)).len(), 1, "{body}");
    }
}

#[test]
fn bulk_fetch_kotlin_flags_expression_bodied_and_suspend_functions() {
    let src = "suspend fun f(id: String) = repo.listUsers().find { it.id == id }";
    assert_eq!(run(src).len(), 1);
}

#[test]
fn bulk_fetch_kotlin_break_ends_the_scan_like_return() {
    let src = func(
        "var r: User? = null\nfor (u in repo.listUsers()) { if (u.id == id) { r = u; break } }\nreturn r",
    );
    assert_eq!(run(&src).len(), 1);
}

#[test]
fn bulk_fetch_kotlin_is_silent_on_other_scans() {
    for body in [
        "for (u in repo.listUsers()) { if (u.id == id) { log(u) } }\nreturn null",
        "return repo.listUsers().first { it.active }",
        "return repo.listUsers().first { it.id == \"x\" }",
        "return repo.listUsers().first { it.id != id }",
        "return repo.listUsers().filter { it.id == id }.firstOrNull()",
        "return repo.listUsers().map { it.id == id }.first()",
        "return repo.listen().first { it.id == id }",
        "return repo.loadMap().first { it.id == id }",
        "return repo.getUser(id)",
        "return repo.listUsers().first { a, b -> a.id == id }",
        "return repo.listUsers().first { log(it)\nit.id == id }",
        "return repo.listUsers().first { it.id.equals(id, true) }",
        "return repo.listUsers().first { it.id.startsWith(id) }",
        "return repo.listUsers().first { it.id == id\nlog(it) }",
        "for ((a, b) in repo.listUsers()) { if (a.id == id) return b }\nreturn null",
        "for ((a, b) in repo.listUsers()) { if (a == id) return b }\nreturn null",
    ] {
        assert!(run(&func(body)).is_empty(), "{body}");
    }
}

#[test]
fn bulk_fetch_kotlin_list_literals_and_file_listings_are_not_fetches() {
    for call in [
        "listOf(a, b)",
        "listOfNotNull(a, b)",
        "dir.listFiles()",
        "xs.listIterator()",
        "dir.listDirectoryEntries()",
        "Files.list(dir)",
        "Files.list(dir).asSequence()",
        "java.nio.file.Files.list(dir)",
        "Collections.list(en)",
    ] {
        let src = func(&format!("return {call}.first {{ it.id == id }}"));
        assert!(run(&src).is_empty(), "{call}");
    }
    let src = func("return repo.list().first { it.id == id }");
    assert_eq!(run(&src).len(), 1);
}

#[test]
fn bulk_fetch_kotlin_a_member_or_call_on_a_parameter_names_the_parameter() {
    for key in ["id.trim()", "id.length", "id?.trim()"] {
        let src = func(&format!(
            "return repo.listUsers().first {{ it.id == {key} }}"
        ));
        assert_eq!(run(&src).len(), 1, "{key}");
    }
    let src = func("return repo.listUsers().first { it.id == other.trim() }");
    assert!(run(&src).is_empty());
}

#[test]
fn bulk_fetch_kotlin_reports_the_line_of_the_find_call() {
    let src =
        func("val us = repo.listUsers()\nreturn us\n  .asSequence()\n  .first { it.id == id }");
    let found = run(&src);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].line, 3, "the chain starts on the `return` line");
}

#[test]
fn bulk_fetch_kotlin_respects_rebinding() {
    let src = func("var us = repo.listUsers()\nus = other()\nreturn us.first { it.id == id }");
    assert!(run(&src).is_empty());
}

#[test]
fn bulk_fetch_kotlin_needs_a_parameter_to_compare() {
    let src = "fun f(): User? = repo.listUsers().first { it.id == 1 }";
    assert!(run(src).is_empty());
}

#[test]
fn bulk_fetch_kotlin_scans_a_nested_function_on_its_own_parameters() {
    let src = "fun outer(id: String) {\n val xs = repo.listUsers()\n fun inner(name: String) = xs.first { it.name == name }\n}";
    assert!(run(src).is_empty());
    let own = "fun outer(id: String) {\n fun inner(name: String) = repo.listUsers().first { it.name == name }\n}";
    assert_eq!(run(own).len(), 1);
}

#[test]
fn bulk_fetch_kotlin_skips_test_paths() {
    let src = func("return repo.listUsers().first { it.id == id }");
    let at =
        |path| crate::checker::run_checker_configured(NAME, Path::new(path), &src, None).unwrap();
    assert_eq!(at("src/main/kotlin/A.kt").len(), 1);
    assert!(at("src/test/kotlin/ATest.kt").is_empty());
}

#[test]
fn bulk_fetch_kotlin_ignores_exits_that_belong_to_nested_scopes() {
    for inner in [
        "for (k in 1..2) { break }",
        "while (more()) { break }",
        "do { break } while (more())",
        "inner@ for (k in 1..2) { break@inner }",
        "run { return@run }",
        "val g = fun(): Int { return 1 }",
        "fun g() { return }",
        "val o = object : R { override fun run() { return } }",
    ] {
        let src = func(&format!(
            "for (u in repo.listUsers()) {{ if (u.id == id) {{ {inner} }} }}\nreturn null"
        ));
        assert!(run(&src).is_empty(), "{inner}");
    }
}

#[test]
fn bulk_fetch_kotlin_counts_exits_that_still_leave_the_scanned_loop() {
    for inner in [
        "when (k) { 1 -> break\nelse -> log() }",
        "for (k in 1..2) { return u }",
        "log(); break",
    ] {
        let src = func(&format!(
            "for (u in repo.listUsers()) {{ if (u.id == id) {{ {inner} }} }}\nreturn null"
        ));
        assert_eq!(run(&src).len(), 1, "{inner}");
    }
}

#[test]
fn bulk_fetch_kotlin_ignores_a_match_whose_break_only_leaves_an_inner_loop() {
    let src = func(
        "for (u in repo.listUsers()) { while (more()) { if (u.id == id) { break } } }\nreturn null",
    );
    assert!(run(&src).is_empty());
}

#[test]
fn bulk_fetch_kotlin_every_find_method_and_passthrough_is_recognised() {
    for method in [
        "single",
        "singleOrNull",
        "last",
        "lastOrNull",
        "findLast",
        "indexOfFirst",
    ] {
        let src = func(&format!(
            "return repo.listUsers().{method} {{ it.id == id }}"
        ));
        assert_eq!(run(&src).len(), 1, "{method}");
    }
    let src = func("return repo.listUsers().asIterable().first { it.id == id }");
    assert_eq!(run(&src).len(), 1);
}

#[test]
fn bulk_fetch_kotlin_extra_prefixes_are_recognised_and_list_roots_is_not_a_fetch() {
    for call in ["fetchAllUsers()", "loadAllUsers()"] {
        let src = func(&format!("return repo.{call}.first {{ it.id == id }}"));
        assert_eq!(run(&src).len(), 1, "{call}");
    }
    let src = func("return File.listRoots().first { it.id == id }");
    assert!(run(&src).is_empty());
}

#[test]
fn bulk_fetch_kotlin_scans_kotlin_source_and_script_files() {
    assert_eq!(
        BulkFetchLinearScanKotlinChecker.file_globs(),
        ["**/*.kt", "**/*.kts"]
    );
}

#[test]
fn bulk_fetch_kotlin_does_not_enter_anonymous_functions() {
    let src = func(
        "val g = fun(): User? { for (u in repo.listUsers()) { if (u.id == id) return u }\nreturn null }\nreturn g()",
    );
    assert!(run(&src).is_empty());
}

#[test]
fn bulk_fetch_kotlin_does_not_enter_object_literal_initializers() {
    let src = func(
        "val o = object { init { for (u in repo.listUsers()) { if (u.id == id) return } } }\nreturn null",
    );
    assert!(run(&src).is_empty());
}

#[test]
fn bulk_fetch_kotlin_a_labelled_break_to_the_scanned_loop_counts() {
    let src = func(
        "outer@ for (u in repo.listUsers()) { if (u.id == id) { while (more()) { break@outer } } }\nreturn null",
    );
    assert_eq!(run(&src).len(), 1);
}

#[test]
fn bulk_fetch_kotlin_a_call_on_a_parameter_still_names_the_parameter() {
    let src =
        "fun f(key: (String) -> String): User? = repo.listUsers().first { it.id == key(\"a\") }";
    assert_eq!(run(src).len(), 1);
}
