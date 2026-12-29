use super::*;

fn run(src: &str) -> Vec<Finding> {
    crate::test_support::check_python_source(&BulkFetchLinearScanPythonChecker, src).unwrap()
}

#[test]
fn bulk_fetch_python_flags_for_loop_that_returns_on_match() {
    let src = "def f(repo, name):\n    users = repo.list_users()\n    for u in users:\n        if u.name == name:\n            return u\n    return None\n";
    let found = run(src);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].line, 3);
    assert!(found[0].message.contains("`list_users`"));
}

#[test]
fn bulk_fetch_python_flags_next_over_a_generator() {
    for src in [
        "def f(repo, id):\n    xs = repo.get_all_users()\n    return next((u for u in xs if u.id == id), None)\n",
        "async def f(repo, id: int):\n    xs = await repo.fetch_all_items()\n    return next(i for i in xs if id == i.id)\n",
        "def f(id):\n    return next((u for u in list_users() if u['id'] == id), None)\n",
    ] {
        assert_eq!(run(src).len(), 1, "{src}");
    }
}

#[test]
fn bulk_fetch_python_break_ends_the_scan_like_return() {
    let src = "def f(r, id):\n    xs = r.list_users()\n    for u in xs:\n        if u.id == id:\n            break\n";
    assert_eq!(run(src).len(), 1);
}

#[test]
fn bulk_fetch_python_is_silent_on_other_scans() {
    for src in [
        "def f(id):\n    xs = list_users()\n    for u in xs:\n        if u.id == id:\n            log(u)\n",
        "def f(id):\n    xs = listen()\n    return next((u for u in xs if u.id == id), None)\n",
        "def f(id):\n    xs = list_users()\n    return next((u for u in xs if u.active), None)\n",
        "def f():\n    xs = list_users()\n    return next((u for u in xs if u.id == 1), None)\n",
        "def f(id):\n    xs = list_users()\n    return [u for u in xs if u.id == id]\n",
        "def f(m, id):\n    xs = load_map()\n    return xs.get(id)\n",
    ] {
        assert!(run(src).is_empty(), "{src}");
    }
}

#[test]
fn bulk_fetch_python_builtin_list_and_directory_names_are_not_fetches() {
    for name in [
        "list",
        "list_to_dict",
        "list_into_set",
        "list_dir",
        "listdir",
    ] {
        let src = format!(
            "def f(xs, id):\n    ys = {name}(xs)\n    for u in ys:\n        if u.id == id:\n            return u\n"
        );
        assert!(run(&src).is_empty(), "{src}");
    }
    let src = "def f(id):\n    ys = list_users_by_org()\n    for u in ys:\n        if u.id == id:\n            return u\n";
    assert_eq!(run(src).len(), 1);
}

#[test]
fn bulk_fetch_python_respects_rebinding() {
    let src = "def f(id):\n    xs = list_users()\n    xs = other()\n    for u in xs:\n        if u.id == id:\n            return u\n";
    assert!(run(src).is_empty());
}

#[test]
fn bulk_fetch_python_ignores_self_as_the_compared_parameter() {
    let src = "class C:\n    def f(self):\n        xs = list_users()\n        for u in xs:\n            if u.owner == self:\n                return u\n";
    assert!(run(src).is_empty());
}

#[test]
fn bulk_fetch_python_scans_a_nested_function_on_its_own_parameters() {
    let src = "def outer(id):\n    xs = list_users()\n    def inner(name):\n        for u in xs:\n            if u.name == name:\n                return u\n    return inner\n";
    assert!(run(src).is_empty());
    let own = "def outer(id):\n    def inner(name):\n        xs = list_users()\n        for u in xs:\n            if u.name == name:\n                return u\n    return inner\n";
    assert_eq!(run(own).len(), 1);
}

#[test]
fn bulk_fetch_python_skips_test_paths() {
    let src = "def f(id):\n    return next((u for u in list_users() if u.id == id), None)\n";
    let at =
        |path| crate::checker::run_checker_configured(NAME, Path::new(path), src, None).unwrap();
    assert_eq!(at("src/a.py").len(), 1);
    assert!(at("tests/test_a.py").is_empty());
}

#[test]
fn bulk_fetch_python_ignores_inequality_comparisons() {
    let src =
        "def f(id):\n    for u in list_users():\n        if u.id != id:\n            return u\n";
    assert!(run(src).is_empty());
}

#[test]
fn bulk_fetch_python_needs_a_single_equality() {
    let src = "def f(id, other):\n    for u in list_users():\n        if u.id == id == other:\n            return u\n";
    assert!(run(src).is_empty());
}

#[test]
fn bulk_fetch_python_matches_every_prefix_and_wrapper() {
    for call in ["find_all_users()", "load_all_users()", "(list_users())"] {
        let src = format!(
            "def f(id):\n    for u in {call}:\n        if u.id == id:\n            return u\n"
        );
        assert_eq!(run(&src).len(), 1, "{src}");
    }
}

#[test]
fn bulk_fetch_python_conversion_and_listing_segments_are_not_fetches() {
    for name in ["list_as_set", "list_from_file", "list_dirs"] {
        let src = format!(
            "def f(id):\n    for u in {name}():\n        if u.id == id:\n            return u\n"
        );
        assert!(run(&src).is_empty(), "{src}");
    }
}

#[test]
fn bulk_fetch_python_matches_subscripted_parameters_and_default_forms() {
    for src in [
        "def f(ids):\n    for u in list_users():\n        if u.id == ids[0]:\n            return u\n",
        "def f(id='x'):\n    for u in list_users():\n        if u.id == id:\n            return u\n",
        "def f(id: str = 'x'):\n    for u in list_users():\n        if u.id == id:\n            return u\n",
    ] {
        assert_eq!(run(src).len(), 1, "{src}");
    }
}

#[test]
fn bulk_fetch_python_ignores_cls_and_other_callees_named_like_next() {
    for src in [
        "class C:\n    @classmethod\n    def f(cls):\n        for u in list_users():\n            if u.owner == cls:\n                return u\n",
        "def f(id):\n    xs = list_users()\n    return first((u for u in xs if u.id == id), None)\n",
    ] {
        assert!(run(src).is_empty(), "{src}");
    }
}

#[test]
fn bulk_fetch_python_does_not_scan_nested_scopes_with_the_outer_parameters() {
    for src in [
        "def f(id):\n    xs = list_users()\n    g = lambda: next((u for u in xs if u.id == id), None)\n    return g\n",
        "def f(id):\n    xs = list_users()\n    class K:\n        v = next((u for u in xs if u.id == id), None)\n    return K\n",
        "def f(id):\n    xs = list_users()\n    def g():\n        return next((u for u in xs if u.id == id), None)\n    return g\n",
    ] {
        assert!(run(src).is_empty(), "{src}");
    }
}

#[test]
fn bulk_fetch_python_needs_a_plain_loop_variable() {
    let src = "def f(id):\n    for o.cur in list_users():\n        if o.cur.id == id:\n            return o\n";
    assert!(run(src).is_empty());
}

#[test]
fn bulk_fetch_python_exit_inside_a_nested_scope_is_not_the_scans_exit() {
    for src in [
        "def f(id):\n    for u in list_users():\n        if u.id == id:\n            def g():\n                return 1\n",
        "def f(id):\n    for u in list_users():\n        if u.id == id:\n            for x in u.kids:\n                break\n",
        "def f(id):\n    for u in list_users():\n        def g():\n            if u.id == id:\n                return u\n",
    ] {
        assert!(run(src).is_empty(), "{src}");
    }
}

#[test]
fn bulk_fetch_python_return_inside_a_nested_loop_still_exits() {
    let src = "def f(id):\n    for u in list_users():\n        if u.id == id:\n            for x in u.kids:\n                return x\n";
    assert_eq!(run(src).len(), 1);
}

#[test]
fn bulk_fetch_python_method_named_list_is_a_bulk_fetch() {
    let src = "def f(repo, id):\n    for u in repo.list():\n        if u.id == id:\n            return u\n";
    assert_eq!(run(src).len(), 1);
}

#[test]
fn bulk_fetch_python_parenthesised_condition_matches() {
    let src =
        "def f(id):\n    for u in list_users():\n        if (u.id == id):\n            return u\n";
    assert_eq!(run(src).len(), 1);
}

#[test]
fn bulk_fetch_python_next_finding_anchors_on_the_next_line() {
    let src = "def f(id):\n    x = 1\n    return next(\n        (u for u in list_users() if u.id == id), None)\n";
    assert_eq!(run(src)[0].line, 3);
}
