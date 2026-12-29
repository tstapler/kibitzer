use super::*;

fn ts(src: &str) -> Vec<Finding> {
    crate::test_support::check_typescript_source(&BulkFetchLinearScanTypeScriptChecker, src)
        .unwrap()
}

fn js(src: &str) -> Vec<Finding> {
    crate::test_support::check_javascript_source(&BulkFetchLinearScanJavaScriptChecker, src)
        .unwrap()
}

#[test]
fn bulk_fetch_js_flags_find_on_a_bound_fetch() {
    let src = "async function f(repo, id) {\n  const xs = await repo.listUsers();\n  return xs.find(u => u.id === id);\n}";
    for found in [ts(src), js(src)] {
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].line, 3);
        assert!(found[0].message.contains("`listUsers`"));
    }
}

#[test]
fn bulk_fetch_js_flags_for_of_that_returns_on_match() {
    let src = "function f(r, name) {\n  const all = r.getAllUsers();\n  for (const u of all) {\n    if (u.name == name) { return u; }\n  }\n  return null;\n}";
    let found = ts(src);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].line, 3);
    assert_eq!(js(src).len(), 1);
}

#[test]
fn bulk_fetch_js_flags_chained_fetch_arrow_and_typed_params() {
    for src in [
        "const f = async (id: number) => (await listUsers()).find(u => id === u.id);",
        "async function f(id: number) { return (await fetchAllItems()).findIndex((i) => i.id === id); }",
        "async function f(r: R, id: string) { const xs = await r.listUsers() as U[]; return xs.find(function (u) { return u.id === id; }); }",
        "async function f(id) { const xs = await listUsers(); return xs.filter(u => u.ok).find(u => u.id === id); }",
    ] {
        assert_eq!(ts(src).len(), 1, "{src}");
    }
}

#[test]
fn bulk_fetch_js_is_silent_on_keyed_lookups_and_other_scans() {
    for src in [
        "function f(m, id) { const xs = m.loadMap(); return xs.get(id); }",
        "function f(id) { const xs = listen(); return xs.find(u => u.id === id); }",
        "function f(id) { const xs = listUsers(); return xs.find(u => u.active); }",
        "function f(id) { const xs = listUsers(); return xs.filter(u => u.id === id).length; }",
        "function f() { const xs = listUsers(); return xs.find(u => u.id === 1); }",
        "function f(id) { const xs = listUsers(); for (const u of xs) { if (u.id === id) { log(u); } } }",
        "function f(id) { const xs = listUsers(); for (const k in xs) { if (k.id === id) { return k; } } }",
    ] {
        assert!(js(src).is_empty(), "{src}");
    }
}

#[test]
fn bulk_fetch_js_respects_shadowing_and_reassignment() {
    for src in [
        "function f(id) { let x = listUsers(); x = other(); return x.find(u => u.id === id); }",
        "function f(id) { const x = listUsers(); const { x } = pair(); return x.find(u => u.id === id); }",
    ] {
        assert!(js(src).is_empty(), "{src}");
    }
    assert_eq!(
        js("function f(id) { let x = listUsers(); x = x.filter(u => u.ok); return x.find(u => u.id === id); }").len(),
        1
    );
}

#[test]
fn bulk_fetch_js_needs_the_compared_value_to_be_a_parameter() {
    for src in [
        "function f(r, id) { const want = pick(); const xs = r.listUsers(); return xs.find(u => u.id === want); }",
        "function f(r, id) { const xs = r.listUsers(); return xs.find(u => u.id === u.parentId); }",
    ] {
        assert!(js(src).is_empty(), "{src}");
    }
}

#[test]
fn bulk_fetch_js_boundary_names() {
    let at = |name: &str| {
        js(&format!(
            "function f(id) {{ const x = {name}(); return x.find(u => u.id === id); }}"
        ))
        .len()
    };
    assert_eq!(at("listUsersByOrg"), 1);
    assert_eq!(at("loadAllUsers"), 1);
    assert_eq!(at("listing"), 0);
    assert_eq!(at("listen"), 0);
}

#[test]
fn bulk_fetch_js_scans_a_nested_function_on_its_own_parameters() {
    let src = "function outer(id) {\n  return items.map(async (name) => {\n    const xs = await listUsers();\n    return xs.find(u => u.name === name);\n  });\n}";
    assert_eq!(js(src).len(), 1);
    let outer_param = "function outer(id) {\n  const xs = listUsers();\n  return items.map((name) => xs.find(u => u.id === id));\n}";
    assert!(js(outer_param).is_empty());
}

#[test]
fn bulk_fetch_js_skips_test_paths() {
    let src = "function f(id) { return listUsers().find(u => u.id === id); }";
    let at = |path| {
        crate::checker::run_checker_configured(
            "bulk-fetch-linear-scan-javascript",
            Path::new(path),
            src,
            None,
        )
        .unwrap()
    };
    assert_eq!(at("src/a.js").len(), 1);
    assert!(at("src/a.test.js").is_empty());
}

#[test]
fn bulk_fetch_js_ignores_inequality_comparisons() {
    let src = "function f(id) { const xs = listUsers(); return xs.find(u => u.id !== id); }";
    assert!(js(src).is_empty());
}

#[test]
fn bulk_fetch_js_break_ends_the_scan_like_return() {
    let src = "function f(r, id) { const xs = r.listUsers(); for (const u of xs) { if (u.id === id) break; } }";
    assert_eq!(js(src).len(), 1);
}

#[test]
fn bulk_fetch_js_sees_through_wrappers_and_every_prefix() {
    let at = |call: &str| {
        ts(&format!(
            "function f(id) {{ return {call}.find(u => u.id === id); }}"
        ))
        .len()
    };
    assert_eq!(at("findAllUsers()"), 1);
    assert_eq!(at("getAllUsers()"), 1);
    assert_eq!(at("fetchAllUsers()"), 1);
    assert_eq!(at("listUsers()!"), 1);
    assert_eq!(at("(listUsers() satisfies U[])"), 1);
    assert_eq!(at("(listUsers() as U[])"), 1);
}

#[test]
fn bulk_fetch_js_matches_optional_chains_and_parameter_shapes() {
    for src in [
        "function f(id) { return listUsers().find(u => u?.id === id); }",
        "function f(id) { return listUsers().find(u => u.id === id?.key); }",
        "function f(id?: string) { return listUsers().find(u => u.id === id); }",
        "function f(id = 'x') { return listUsers().find(u => u.id === id); }",
        "function f(id: string = 'x') { return listUsers().find(u => u.id === id); }",
    ] {
        assert_eq!(ts(src).len(), 1, "{src}");
    }
}

#[test]
fn bulk_fetch_js_scans_every_function_form() {
    for src in [
        "class C { m(id) { return listUsers().find(u => u.id === id); } }",
        "function* g(id) { return listUsers().find(u => u.id === id); }",
        "const g = function* (id) { return listUsers().find(u => u.id === id); };",
        "const h = function (id) { return listUsers().find(u => u.id === id); };",
        "const h = function named(id) { return listUsers().find(u => u.id === id); };",
    ] {
        assert_eq!(js(src).len(), 1, "{src}");
    }
}

#[test]
fn bulk_fetch_js_covers_every_javascript_extension() {
    let globs = BulkFetchLinearScanJavaScriptChecker.file_globs().to_vec();
    assert_eq!(globs, ["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"]);
}

#[test]
fn bulk_fetch_js_matches_a_defaulted_javascript_parameter() {
    let src = "function f(id = 'x') { return listUsers().find(u => u.id === id); }";
    assert_eq!(js(src).len(), 1);
}

#[test]
fn bulk_fetch_js_exit_inside_a_nested_scope_is_not_the_scans_exit() {
    for src in [
        "function f(id) { for (const u of listUsers()) { if (u.id === id) { const g = () => { return 1 }; } } }",
        "function f(id) { for (const u of listUsers()) { if (u.id === id) { for (const x of u.kids) { break; } } } }",
        "function f(id) { for (const u of listUsers()) { if (u.id === id) { switch (u.k) { case 1: break; } } } }",
        "function f(id) { for (const u of listUsers()) { const g = () => { if (u.id === id) { return u; } }; } }",
    ] {
        assert!(js(src).is_empty(), "{src}");
    }
}

#[test]
fn bulk_fetch_js_return_inside_a_nested_loop_still_exits() {
    let src = "function f(id) { for (const u of listUsers()) { if (u.id === id) { for (const x of u.kids) { return x; } } } }";
    assert_eq!(js(src).len(), 1);
}

#[test]
fn bulk_fetch_js_accepts_bracket_access_like_python() {
    for src in [
        "function f(id) { for (const u of listUsers()) { if (u['id'] === id) return u; } }",
        "function f(id) { return listUsers().find(u => u['id'] === id); }",
    ] {
        assert_eq!(js(src).len(), 1, "{src}");
    }
}

#[test]
fn bulk_fetch_js_find_finding_anchors_on_the_method_line() {
    let src = "function f(id) {\n  return listUsers()\n    .find(u => u.id === id);\n}";
    assert_eq!(js(src)[0].line, 3);
}
