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
