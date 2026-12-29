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
        "for ((a, b) in repo.listUsers()) { if (a == id) return b }\nreturn null",
    ] {
        assert!(run(&func(body)).is_empty(), "{body}");
    }
}

#[test]
fn bulk_fetch_kotlin_list_literals_and_file_listings_are_not_fetches() {
    for call in ["listOf(a, b)", "dir.listFiles()", "xs.listIterator()"] {
        let src = func(&format!("return {call}.first {{ it.id == id }}"));
        assert!(run(&src).is_empty(), "{call}");
    }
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
