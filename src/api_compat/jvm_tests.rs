//! Java and Kotlin extraction edge cases; the shared fixtures live in `tests.rs`.

use std::collections::HashSet;

use super::*;
use crate::checker::{GrammarCache, Language};

fn parse_with(lang: Language, src: &str) -> Vec<PublicSymbol> {
    let tree = GrammarCache::new().parse(lang, src).unwrap();
    extract_symbols(lang, tree.root_node(), src, Scope::Public)
}

fn changes(lang: Language, before: &str, after: &str) -> Vec<ApiChange> {
    let cache = |s: &str| GrammarCache::new().parse(lang, s).unwrap();
    let (bt, ht) = (cache(before), cache(after));
    let version = |root, source| Version { root, source };
    compare(
        lang,
        version(bt.root_node(), before),
        version(ht.root_node(), after),
        HashSet::new,
    )
}

fn java(before: &str, after: &str) -> Vec<ApiChange> {
    changes(Language::Java, before, after)
}

fn kotlin(before: &str, after: &str) -> Vec<ApiChange> {
    changes(Language::Kotlin, before, after)
}

fn keys(lang: Language, src: &str) -> Vec<String> {
    let mut keys: Vec<String> = parse_with(lang, src).into_iter().map(|s| s.key).collect();
    keys.sort();
    keys
}

/// The single reported change, as `(kind, summary)`.
fn only(found: Vec<ApiChange>) -> (ChangeKind, String) {
    assert_eq!(found.len(), 1, "{found:?}");
    (found[0].kind, found[0].summary.clone())
}

// ---- Java ------------------------------------------------------------------------------

#[test]
fn java_only_public_declarations_are_api() {
    let src = "public class A {\n public int a; protected int b; int c; private int d;\n \
               public void m() {} protected void n() {} void o() {} private void p() {}\n \
               public A() {} A(int x) {}\n}\nclass Hidden { public void h() {} }\n";
    assert_eq!(keys(Language::Java, src), ["A", "A.<init>", "A.a", "A.m"]);
}

#[test]
fn java_nested_types_follow_their_owner_and_interface_members_are_implicitly_public() {
    let src = "public class A {\n public static class In { public void x() {} void y() {} }\n \
               static class Pkg { public void z() {} }\n \
               public interface I { void run(); int K = 1; private void p() {} \
               default void d() {} class Nested {} }\n}\n";
    assert_eq!(
        keys(Language::Java, src),
        [
            "A",
            "A.<init>",
            "A.I",
            "A.I.K",
            "A.I.Nested",
            "A.I.Nested.<init>",
            "A.I.d",
            "A.I.run",
            "A.In",
            "A.In.<init>",
            "A.In.x"
        ]
    );
}

#[test]
fn java_parameter_and_return_changes_are_classified() {
    let base = "public class A { public int f(int a, String b) { return a; } }\n";
    let cases = [
        (
            "public class A { public int f(int a, String b, int c) { return a; } }\n",
            "gained a required parameter",
        ),
        (
            "public class A { public int f(int a) { return a; } }\n",
            "lost a parameter",
        ),
        (
            "public class A { public int f(long a, String b) { return 0; } }\n",
            "parameters changed",
        ),
        (
            "public class A { public long f(int a, String b) { return a; } }\n",
            "return type changed",
        ),
    ];
    for (after, what) in cases {
        let (kind, summary) = only(java(base, after));
        assert_eq!(kind, ChangeKind::Breaking, "{what}");
        assert!(summary.contains(what), "{summary}");
    }
}

#[test]
fn java_renaming_a_parameter_or_editing_a_body_or_annotation_is_not_a_change() {
    let base = "public class A {\n public int f(int a) { return a; }\n public int X = 1;\n}\n";
    let after = "public class A {\n @Deprecated\n // reason\n public int f(final int renamed) { return 2; }\n \
                 @Nullable public int X = 99;\n}\n";
    assert!(java(base, after).is_empty(), "{:?}", java(base, after));
}

#[test]
fn java_varargs_added_at_the_end_is_additive() {
    let (kind, summary) = only(java(
        "public class A { public void f(int a) {} }\n",
        "public class A { public void f(int a, String... rest) {} }\n",
    ));
    assert_eq!(kind, ChangeKind::Additive);
    assert!(summary.contains("optional parameter"), "{summary}");
}

#[test]
fn java_narrowing_visibility_reports_as_no_longer_public() {
    for (before, after) in [
        (
            "public class A { public void f() {} }\n",
            "public class A { void f() {} }\n",
        ),
        (
            "public class A { public void f() {} }\n",
            "public class A { protected void f() {} }\n",
        ),
        (
            "public class A { public int x; }\n",
            "public class A { private int x; }\n",
        ),
        ("public class A {}\n", "class A {}\n"),
    ] {
        let (kind, summary) = only(java(before, after));
        assert_eq!(kind, ChangeKind::Breaking, "{before}");
        assert!(summary.contains("no longer public"), "{summary}");
    }
}

#[test]
fn java_widening_package_private_to_public_is_a_promotion() {
    let (kind, summary) = only(java(
        "public class A { void f(int a) {} }\n",
        "public class A { public void f(int a) {} }\n",
    ));
    assert_eq!(kind, ChangeKind::Additive);
    assert!(
        summary.contains("was not public and is now public"),
        "{summary}"
    );
}

#[test]
fn java_new_members_are_reported_only_when_they_break_implementers() {
    let class =
        |body: &str| format!("public abstract class A {{ public void keep() {{}} {body} }}\n");
    assert!(java(&class(""), &class("public void extra() {}")).is_empty());
    let (kind, _) = only(java(&class(""), &class("public abstract void must();")));
    assert_eq!(kind, ChangeKind::Breaking);

    let iface = |body: &str| format!("public interface I {{ void keep(); {body} }}\n");
    assert!(java(&iface(""), &iface("default void d() {}")).is_empty());
    assert!(java(&iface(""), &iface("static void s() {}")).is_empty());
    let (kind, _) = only(java(&iface(""), &iface("void must();")));
    assert_eq!(kind, ChangeKind::Breaking);
}

#[test]
fn java_enum_constants_records_and_annotation_elements() {
    let (kind, _) = only(java(
        "public enum E { A, B }\n",
        "public enum E { A, B, C }\n",
    ));
    assert_eq!(kind, ChangeKind::Additive);
    let (kind, summary) = only(java("public enum E { A, B }\n", "public enum E { A }\n"));
    assert_eq!(kind, ChangeKind::Breaking);
    assert!(summary.contains("E.B"), "{summary}");

    let record = |c: &str| format!("public record R({c}) {{ public int sum() {{ return 0; }} }}\n");
    let (kind, summary) = only(java(&record("int x"), &record("int x, int y")));
    assert_eq!(kind, ChangeKind::Breaking);
    assert!(summary.contains("R.y"), "{summary}");
    let (_, summary) = only(java(&record("int x"), &record("long x")));
    assert!(summary.contains("R.x"), "{summary}");

    let ann =
        |body: &str| format!("public @interface Ann {{ String keep() default \"\"; {body} }}\n");
    assert!(java(&ann(""), &ann("int opt() default 1;")).is_empty());
    let (kind, _) = only(java(&ann(""), &ann("int required();")));
    assert_eq!(kind, ChangeKind::Breaking);
}

#[test]
fn java_overloads_share_a_key_so_only_a_vanished_one_is_reported() {
    let two = "public class A { public A(int a) {} public A(String s) {} }\n";
    let one = "public class A { public A(int a) {} }\n";
    let (_, summary) = only(java(two, one));
    assert!(summary.contains("several declarations"), "{summary}");
    assert!(java(one, two).is_empty());
}

#[test]
fn java_field_type_changes_but_initializers_do_not() {
    let found = java(
        "public class A { public static final int X = 1, Y = 2; }\n",
        "public class A { public static final long X = 1, Y = 2; }\n",
    );
    let mut keys: Vec<_> = found.iter().map(|c| c.key.as_str()).collect();
    keys.sort();
    assert_eq!(
        keys,
        ["A.X", "A.Y"],
        "one finding per declarator: {found:?}"
    );
    assert!(
        java(
            "public class A { public static final int X = 1; }\n",
            "public class A { public static final int X = 2; }\n",
        )
        .is_empty()
    );
}

#[test]
fn java_declarations_inside_bodies_are_not_members() {
    let src = "public class A {\n public Object f() {\n  class Local { public void l() {} }\n  \
               return new Object() { public void anon() {} };\n }\n \
               public Runnable r = new Runnable() { public void run() {} };\n \
               static { class S { public void s() {} } }\n}\n";
    assert_eq!(keys(Language::Java, src), ["A", "A.<init>", "A.f", "A.r"]);
}

#[test]
fn java_all_scope_lists_hidden_declarations_too() {
    let src = "class A { void f() {} private int x; }\n";
    let tree = GrammarCache::new().parse(Language::Java, src).unwrap();
    let all = extract_symbols(Language::Java, tree.root_node(), src, Scope::All);
    let names: Vec<_> = all.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(names, ["A", "A.<init>", "A.f", "A.x"]);
    assert!(parse_with(Language::Java, src).is_empty());
}

#[test]
fn java_type_header_changes_are_breaking_but_annotations_are_not() {
    let (kind, _) = only(java(
        "public class A extends B {}\n",
        "public class A extends C {}\n",
    ));
    assert_eq!(kind, ChangeKind::Breaking);
    assert!(
        java(
            "public class A extends B {}\n",
            "@Deprecated\npublic class A extends B {}\n"
        )
        .is_empty()
    );
}

// ---- Kotlin ----------------------------------------------------------------------------

#[test]
fn kotlin_declarations_are_public_unless_marked_otherwise() {
    let src = "class A {\n fun a() {}\n public fun b() {}\n private fun c() {}\n \
               internal fun d() {}\n protected fun e() {}\n val p = 1\n private val q = 2\n}\n\
               private class Hidden { fun h() {} }\ninternal fun top() {}\nfun pub() {}\n";
    assert_eq!(
        keys(Language::Kotlin, src),
        ["A", "A.<init>", "A.a", "A.b", "A.p", "pub"]
    );
}

#[test]
fn kotlin_parameter_changes_are_classified() {
    let base = "fun f(a: Int, b: String) {}\n";
    let cases = [
        (
            "fun f(a: Int, b: String, c: Int) {}\n",
            "gained a required parameter",
        ),
        ("fun f(a: Int) {}\n", "lost a parameter"),
        ("fun f(a: Int, b: Long) {}\n", "parameters changed"),
        ("fun f(a: Int, renamed: String) {}\n", "parameters changed"),
        ("fun f(a: Int, b: String): Int = 1\n", "return type changed"),
    ];
    for (after, what) in cases {
        let (kind, summary) = only(kotlin(base, after));
        assert_eq!(kind, ChangeKind::Breaking, "{what}");
        assert!(summary.contains(what), "{summary}");
    }
}

#[test]
fn kotlin_defaults_and_vararg_make_a_parameter_optional() {
    let (kind, summary) = only(kotlin(
        "fun f(a: Int) {}\n",
        "fun f(a: Int, b: Int = 3) {}\n",
    ));
    assert_eq!(kind, ChangeKind::Additive);
    assert!(summary.contains("optional parameter"), "{summary}");
    let (kind, summary) = only(kotlin(
        "fun f(a: Int, b: Int) {}\n",
        "fun f(a: Int, b: Int = 3) {}\n",
    ));
    assert_eq!(kind, ChangeKind::Additive);
    assert!(summary.contains("made a parameter optional"), "{summary}");
    let (kind, _) = only(kotlin(
        "fun f(a: Int) {}\n",
        "fun f(a: Int, vararg r: String) {}\n",
    ));
    assert_eq!(kind, ChangeKind::Additive);
    assert!(
        kotlin("fun f(a: Int = 1) {}\n", "fun f(a: Int = 2) {}\n").is_empty(),
        "a changed default value is not a signature change"
    );
}

#[test]
fn kotlin_inferred_and_unit_return_types_are_stable() {
    for (before, after) in [
        ("fun f() = 5\n", "fun f(): Int = 5\n"),
        ("fun f() {}\n", "fun f(): Unit {}\n"),
        ("fun f(): Unit {}\n", "fun f() {}\n"),
        ("fun f() { g() }\n", "fun f() = g()\n/*x*/"),
    ] {
        let found = kotlin(before, after);
        assert!(
            found.iter().all(|c| !c.summary.contains("return type")),
            "{before} -> {after}: {found:?}"
        );
    }
    let (_, summary) = only(kotlin("fun f(): Int = 5\n", "fun f(): Long = 5\n"));
    assert!(summary.contains("return type changed"), "{summary}");
}

#[test]
fn kotlin_primary_constructor_properties_and_visibility() {
    let src = "class A private constructor(val a: Int, private val b: Int, c: Int = 1)\n\
               class B(val a: Int, var b: String, c: Int)\n";
    assert_eq!(
        keys(Language::Kotlin, src),
        ["A", "A.a", "B", "B.<init>", "B.a", "B.b"]
    );
    let (kind, summary) = only(kotlin(
        "class B(val a: Int)\n",
        "class B(val a: Int, val b: Int)\n",
    ));
    assert_eq!(kind, ChangeKind::Breaking);
    assert!(summary.contains("B.<init>"), "{summary}");
    let (kind, _) = only(kotlin(
        "class B(val a: Int = 1)\n",
        "class B(val a: Int = 1, b: Int = 2)\n",
    ));
    assert_eq!(kind, ChangeKind::Additive);
}

#[test]
fn kotlin_secondary_constructors_share_one_key() {
    let two = "class A(a: Int) {\n constructor(s: String) : this(1)\n}\n";
    let one = "class A(a: Int)\n";
    let (_, summary) = only(kotlin(two, one));
    assert!(summary.contains("A.<init>"), "{summary}");
}

#[test]
fn kotlin_private_secondary_constructor_edits_are_not_api() {
    let before = "class A(a: Int) {\n private constructor(s: String) : this(1)\n}\n";
    let after = "class A(a: Int) {\n private constructor(s: String, n: Int) : this(1)\n}\n";
    assert!(kotlin(before, after).is_empty());
}

#[test]
fn kotlin_companion_object_and_extension_keys() {
    let src = "class A {\n    companion object {\n        fun make() {}\n        private fun p() {}\n    }\n    \
               object Inner {\n        fun x() {}\n    }\n}\nfun String.shout() {}\nval String.len: Int get() = 1\n";
    assert_eq!(
        keys(Language::Kotlin, src),
        [
            "A",
            "A.<init>",
            "A.Companion",
            "A.Companion.make",
            "A.Inner",
            "A.Inner.x",
            "String.len",
            "String.shout"
        ]
    );
}

#[test]
fn kotlin_enum_entries_interfaces_and_abstract_members() {
    let (kind, _) = only(kotlin(
        "enum class E { A, B }\n",
        "enum class E { A, B, C }\n",
    ));
    assert_eq!(kind, ChangeKind::Additive);
    let iface = |body: &str| format!("interface I {{ fun keep() {body} }}\n");
    assert!(kotlin(&iface(""), "interface I { fun keep()\n fun d() {} }\n").is_empty());
    let (kind, _) = only(kotlin(
        &iface(""),
        "interface I { fun keep()\n fun must() }\n",
    ));
    assert_eq!(kind, ChangeKind::Breaking);
    let (kind, _) = only(kotlin(
        &iface(""),
        "interface I { fun keep()\n val p: Int }\n",
    ));
    assert_eq!(kind, ChangeKind::Breaking);
    assert!(
        kotlin(
            &iface(""),
            "interface I { fun keep()\n val p: Int get() = 1 }\n"
        )
        .is_empty()
    );
}

#[test]
fn kotlin_narrowing_visibility_reports_as_no_longer_public() {
    for (before, after) in [
        ("fun f() {}\n", "internal fun f() {}\n"),
        (
            "class A { fun f() {} }\n",
            "class A { private fun f() {} }\n",
        ),
        (
            "class A { fun f() {} }\n",
            "class A { protected fun f() {} }\n",
        ),
        ("class A\n", "internal class A\n"),
    ] {
        let (kind, summary) = only(kotlin(before, after));
        assert_eq!(kind, ChangeKind::Breaking, "{before}");
        assert!(summary.contains("no longer public"), "{summary}");
    }
}

#[test]
fn kotlin_widening_to_public_is_a_promotion() {
    for (before, after) in [
        ("internal fun f(a: Int) {}\n", "fun f(a: Int) {}\n"),
        ("private val v = 1\n", "val v = 1\n"),
    ] {
        let (kind, summary) = only(kotlin(before, after));
        assert_eq!(kind, ChangeKind::Additive, "{before}");
        assert!(summary.contains("now public"), "{summary}");
    }
}

#[test]
fn kotlin_annotations_comments_and_bodies_are_not_changes() {
    let before = "class A {\n fun f(a: Int): Int { return a }\n val x: Int = 1\n}\n";
    let after = "@Deprecated(\"x\")\nclass A {\n @JvmStatic\n // why\n fun f(a: Int): Int { return 7 }\n \
                 val x: Int = 2\n}\n";
    assert!(
        kotlin(before, after).is_empty(),
        "{:?}",
        kotlin(before, after)
    );
}

#[test]
fn kotlin_class_header_changes_but_not_the_constructor_twice() {
    let (kind, summary) = only(kotlin("open class A : B()\n", "open class A : C()\n"));
    assert_eq!(kind, ChangeKind::Breaking);
    assert!(summary.contains("class `A`"), "{summary}");
    let found = kotlin("class A(a: Int)\n", "class A(a: Int, b: Int)\n");
    assert_eq!(found.len(), 1, "{found:?}");
}

#[test]
fn kotlin_declarations_inside_bodies_are_not_members() {
    let src = "class A {\n    fun f() {\n        fun local() {}\n        val l = object {\n            fun anon() {}\n        }\n    }\n    \
               val r = Runnable {\n        fun inner() {}\n    }\n}\nfun top() {\n    class L {\n        fun x() {}\n    }\n}\n";
    assert_eq!(
        keys(Language::Kotlin, src),
        ["A", "A.<init>", "A.f", "A.r", "top"]
    );
}

#[test]
fn kotlin_type_aliases_are_tracked() {
    let (kind, _) = only(kotlin("typealias Id = String\n", "typealias Id = Long\n"));
    assert_eq!(kind, ChangeKind::Breaking);
    assert!(
        kotlin(
            "private typealias Id = String\n",
            "private typealias Id = Long\n"
        )
        .is_empty()
    );
}

// ---- registration ------------------------------------------------------------------------

#[test]
fn the_checkers_are_registered_opt_in_and_only_for_their_own_files() {
    let defaults = crate::config::default_checks();
    for (name, lang, glob) in [
        ("api-compat-java", Language::Java, "**/*.java"),
        ("api-compat-kotlin", Language::Kotlin, "**/*.kt"),
    ] {
        let checker = crate::checker::lookup(name).expect(name);
        assert_eq!(checker.language(), Some(lang));
        assert_eq!(checker.file_globs(), [glob], "{name}");
        assert!(!defaults.iter().any(|c| c.name == name), "{name} is opt-in");
    }
}

#[test]
fn kotlin_one_line_bodies_that_the_grammar_wraps_in_error_nodes_are_still_read() {
    assert_eq!(
        keys(Language::Kotlin, "class A { fun f() {} }\n"),
        ["A", "A.<init>", "A.f"]
    );
    assert_eq!(
        keys(Language::Kotlin, "interface I { fun keep() }\n"),
        ["I", "I.keep"]
    );
}

#[test]
fn java_enum_methods_and_signature_text_keep_their_modifiers() {
    let found = java(
        "public enum E { A; public static int f(int a) { return a; } }\n",
        "public enum E { A; public static int f(int a, int b) { return a; } }\n",
    );
    let (_, summary) = only(found.clone());
    assert!(summary.contains("E.f"), "{summary}");
    assert_eq!(
        found[0].before.as_deref(),
        Some("public static int f(int a)")
    );
    assert_eq!(
        found[0].after.as_deref(),
        Some("public static int f(int a, int b)")
    );
}

#[test]
fn kotlin_spelling_out_the_default_public_modifier_is_not_a_change() {
    assert!(
        kotlin(
            "class A {\n    val x: Int = 1\n    fun f() {}\n}\n",
            "public class A {\n    public val x: Int = 1\n    public fun f() {}\n}\n"
        )
        .is_empty()
    );
}

#[test]
fn kotlin_a_top_level_parse_error_yields_no_verdict_instead_of_a_false_removal() {
    let before = "open class C {\n fun a() {}\n object Nested { fun z() {} }\n}\n";
    let after = "open class C {\n fun a() {}\n object Nested { fun z() {} }\n \
                 private class Hid { fun x() {} }\n}\n";
    let tree = GrammarCache::new().parse(Language::Kotlin, after).unwrap();
    assert!(
        named_children(tree.root_node())
            .iter()
            .any(|n| n.is_error()),
        "fixture no longer triggers a top-level ERROR: {}",
        tree.root_node().to_sexp()
    );
    assert_eq!(kotlin(before, after), []);
    assert_eq!(kotlin(after, before), []);
}

#[test]
fn a_clean_tree_is_still_diffed_after_the_partial_tree_guard() {
    let (kind, _) = only(kotlin("class C { fun a() {} }\n", "class C { }\n"));
    assert_eq!(kind, ChangeKind::Breaking);
}

#[test]
fn java_array_declarator_dimensions_are_part_of_the_type() {
    let (kind, _) = only(java(
        "public class A { public int a; }\n",
        "public class A { public int a[]; }\n",
    ));
    assert_eq!(kind, ChangeKind::Breaking);
    let (kind, _) = only(java(
        "public class A { public void f(int a) {} }\n",
        "public class A { public void f(int a[]) {} }\n",
    ));
    assert_eq!(kind, ChangeKind::Breaking);
}

#[test]
fn java_abstract_method_signature_text_has_no_trailing_punctuation() {
    let found = java(
        "public interface I { void run(); }\n",
        "public interface I { void run(int x); }\n",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].before.as_deref(), Some("void run()"));
    assert_eq!(found[0].after.as_deref(), Some("void run(int x)"));
}

#[test]
fn kotlin_enum_and_constructor_signatures_read_cleanly() {
    let syms = parse_with(
        Language::Kotlin,
        "enum class E { A }\nclass K @Inject constructor(val x: Int) {\n \
         constructor(a: String) : this(1)\n}\n",
    );
    let sig = |key: &str| syms.iter().find(|s| s.key == key).unwrap().clone();
    assert_eq!(sig("E").kind, "enum");
    assert_eq!(sig("K.<init>").signature, "constructor(val x: Int)");
    let secondary = syms
        .iter()
        .filter(|s| s.key == "K.<init>")
        .map(|s| s.signature.as_str())
        .collect::<Vec<_>>();
    assert!(
        secondary.contains(&"constructor(a: String)"),
        "{secondary:?}"
    );
}

#[test]
fn java_modifier_only_changes_are_not_classified_on_any_declaration() {
    for (before, after) in [
        ("public final class A {}\n", "public class A {}\n"),
        ("public class A {}\n", "public abstract class A {}\n"),
        (
            "public class A { public final int x = 1; }\n",
            "public class A { public int x = 1; }\n",
        ),
        (
            "public class A { public static void f() {} }\n",
            "public class A { public void f() {} }\n",
        ),
        (
            "public class A { public synchronized void f() {} }\n",
            "public class A { public void f() {} }\n",
        ),
        // A modifier change on one overload must not read as a removed declaration.
        (
            "public class A { public static void f(int a) {} public void f(String s) {} }\n",
            "public class A { public void f(int a) {} public void f(String s) {} }\n",
        ),
    ] {
        assert_eq!(java(before, after), [], "{before} -> {after}");
    }
    // The shown signature still carries the modifiers of a real change.
    let found = java(
        "public final class A { public final int x; }\n",
        "public final class A { public final long x; }\n",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].before.as_deref(), Some("public final int x"));
}

#[test]
fn kotlin_modifier_only_changes_are_not_classified_on_any_declaration() {
    for (before, after) in [
        ("open class A\n", "class A\n"),
        ("data class A(val x: Int)\n", "class A(val x: Int)\n"),
        (
            "class A { open val x: Int = 1 }\n",
            "class A { val x: Int = 1 }\n",
        ),
        ("const val X = 1\n", "val X = 1\n"),
        ("suspend fun f() {}\n", "fun f() {}\n"),
        ("class A { open fun f() {} }\n", "class A { fun f() {} }\n"),
    ] {
        assert_eq!(kotlin(before, after), [], "{before} -> {after}");
    }
    // `val` to `var` is part of the declaration text, not a modifier.
    let (kind, _) = only(kotlin("val x: Int = 1\n", "var x: Int = 1\n"));
    assert_eq!(kind, ChangeKind::Breaking);
}

#[test]
fn java_a_syntax_error_anywhere_yields_no_verdict_instead_of_a_false_removal() {
    let ok = "public class A {\n public void f() {\n  int x = 1;\n }\n public void g() {}\n}\n";
    let broken = "public class A {\n public void f() {\n  int x = ;\n public void g() {}\n}\n";
    let tree = GrammarCache::new().parse(Language::Java, broken).unwrap();
    let top_level_error = named_children(tree.root_node())
        .iter()
        .any(|n| n.is_error());
    assert!(
        tree.root_node().has_error() && !top_level_error,
        "fixture must be an error below the top level: {}",
        tree.root_node().to_sexp()
    );
    assert_eq!(java(ok, broken), []);
    assert_eq!(java(broken, ok), []);
}

#[test]
fn kotlin_a_syntax_error_inside_a_body_or_initializer_yields_no_verdict() {
    for (ok, broken) in [
        (
            "class A {\n val p = 1\n fun g() {}\n}\n",
            "class A {\n val p = 1 +\n fun g() {}\n}\n",
        ),
        (
            "class A {\n fun f() = 1\n fun g() {}\n}\n",
            "class A {\n fun f() = 1 +\n fun g() {}\n}\n",
        ),
    ] {
        let tree = GrammarCache::new().parse(Language::Kotlin, broken).unwrap();
        let top_level_error = named_children(tree.root_node())
            .iter()
            .any(|n| n.is_error());
        assert!(
            tree.root_node().has_error() && !top_level_error,
            "fixture must be an error below the top level: {}",
            tree.root_node().to_sexp()
        );
        assert_eq!(kotlin(ok, broken), [], "{broken}");
        assert_eq!(kotlin(broken, ok), [], "{broken}");
    }
}

#[test]
fn java_renaming_a_method_type_parameter_is_not_a_change() {
    for (before, after) in [
        (
            "public class A { public <T> void f(T t) {} }\n",
            "public class A { public <U> void f(U t) {} }\n",
        ),
        (
            "public class A { public <T extends Comparable<T>> T max(T a, T b) { return a; } }\n",
            "public class A { public <E extends Comparable<E>> E max(E a, E b) { return a; } }\n",
        ),
        // Only the parameter and return types are compared when the header text differs.
        (
            "public class A { public <T> T f(T t) throws Exception { return t; } }\n",
            "public class A { public <U> U f(U t) { return t; } }\n",
        ),
        // An overload makes the key shared, so the header text is compared instead.
        (
            "public class A { public <T> void f(T t) {} public void f(int a) {} }\n",
            "public class A { public <U> void f(U t) {} public void f(int a) {} }\n",
        ),
        // `Tx` is a different identifier from the renamed `T`.
        (
            "public class A { public <T> void f(T a, Tx b) {} }\n",
            "public class A { public <U> void f(U a, Tx b) {} }\n",
        ),
    ] {
        assert_eq!(java(before, after), [], "{before} -> {after}");
    }
    for after in [
        "public class A { public <U> void f(U t, U extra) {} }\n",
        "public class A { public <U> void f(String t) {} }\n",
        "public class A { public <U, V> void f(V t) {} }\n",
    ] {
        let (kind, _) = only(java(
            "public class A { public <T> void f(T t) {} }\n",
            after,
        ));
        assert_eq!(kind, ChangeKind::Breaking, "{after}");
    }
}

#[test]
fn java_renaming_a_class_type_parameter_still_reads_as_a_change() {
    let (kind, _) = only(java("public class Box<T> {}\n", "public class Box<U> {}\n"));
    assert_eq!(kind, ChangeKind::Breaking);
}

#[test]
fn java_and_kotlin_removing_one_overload_reports_several_declarations() {
    let (kind, summary) = only(java(
        "public class A { public void f(int a) {} public void f(String s) {} }\n",
        "public class A { public void f(int a) {} }\n",
    ));
    assert_eq!(kind, ChangeKind::Breaking);
    assert!(summary.contains("several declarations"), "{summary}");
    assert_eq!(
        java(
            "public class A { public void f(int a) {} }\n",
            "public class A { public void f(int a) {} public void f(String s) {} }\n",
        ),
        []
    );
    let (_, summary) = only(kotlin(
        "class A {\n fun f(a: Int) {}\n fun f(s: String) {}\n}\n",
        "class A {\n fun f(a: Int) {}\n}\n",
    ));
    assert!(summary.contains("several declarations"), "{summary}");
}

#[test]
fn kotlin_one_line_bodies_without_separators_get_no_verdict() {
    // The grammar emits a top-level ERROR for these; the multi-line form is checked.
    for (before, after) in [
        (
            "class A { fun g() {}  fun h() {} }\n",
            "class A { fun g() {} }\n",
        ),
        (
            "class A { companion object { fun f() {} } }\n",
            "class A { companion object { } }\n",
        ),
    ] {
        assert_eq!(kotlin(before, after), [], "{before}");
    }
    let (_, summary) = only(kotlin(
        "class A {\n fun g() {}\n fun h() {}\n}\n",
        "class A {\n fun g() {}\n}\n",
    ));
    assert!(summary.contains("A.h"), "{summary}");
}

#[test]
fn kotlin_kind_labels_name_constants_objects_and_enum_classes() {
    let (_, summary) = only(kotlin("const val X = 1\n", "\n"));
    assert!(summary.starts_with("constant `X`"), "{summary}");
    let (_, summary) = only(kotlin("object O\n", "\n"));
    assert!(summary.starts_with("object `O`"), "{summary}");
    let (_, summary) = only(kotlin(
        "class A {\n companion object {\n }\n}\n",
        "class A\n",
    ));
    assert!(summary.starts_with("companion object"), "{summary}");
}

#[test]
fn kotlin_a_new_abstract_class_member_breaks_implementers() {
    let class = |body: &str| format!("abstract class A {{\n fun keep() {{}}\n {body}\n}}\n");
    let (kind, _) = only(kotlin(&class(""), &class("abstract fun must()")));
    assert_eq!(kind, ChangeKind::Breaking);
    assert!(kotlin(&class(""), &class("open fun extra() {}")).is_empty());
}

#[test]
fn kotlin_promotion_says_not_public_like_java() {
    let (_, summary) = only(kotlin("internal fun f(a: Int) {}\n", "fun f(a: Int) {}\n"));
    assert!(summary.contains("was not public"), "{summary}");
}

#[test]
fn java_deleting_a_redundant_record_accessor_is_not_a_removal() {
    let before = "public record R(int a) { public int a() { return a; } }\n";
    assert_eq!(java(before, "public record R(int a) { }\n"), []);
    // An overload with arguments is not the accessor and still counts.
    let (_, summary) = only(java(
        "public record R(int a) { public int a(int x) { return x; } }\n",
        "public record R(int a) { }\n",
    ));
    assert!(summary.contains("R.a"), "{summary}");
}

#[test]
fn java_throws_and_array_bracket_position_do_not_change_overload_groups_or_fields() {
    let two = |throws: &str| {
        format!(
            "public class A {{ public void f(int a) {throws} {{}} public void f(String s) {{}} }}\n"
        )
    };
    assert_eq!(java(&two("throws Exception"), &two("")), []);
    assert_eq!(
        java(
            "public class A { public int b[]; }\n",
            "public class A { public int[] b; }\n"
        ),
        []
    );
}

#[test]
fn kotlin_changing_a_default_on_an_overloaded_callable_is_not_a_change() {
    let f = |d: &str| format!("class A {{\n fun f(a: Int = {d})\n fun f(s: String)\n}}\n");
    assert_eq!(kotlin(&f("1"), &f("2")), []);
    let c =
        |d: &str| format!("class A(val a: Int = {d}) {{\n constructor(s: String): this(1)\n}}\n");
    assert_eq!(kotlin(&c("1"), &c("2")), []);
    // Dropping an overload is still reported.
    let (_, summary) = only(kotlin(&f("1"), "class A {\n fun f(a: Int = 1)\n}\n"));
    assert!(summary.contains("several declarations"), "{summary}");
}

#[test]
fn kotlin_a_new_abstract_property_breaks_implementers_but_a_plain_one_does_not() {
    let class = |body: &str| format!("abstract class A {{\n fun keep() {{}}\n {body}\n}}\n");
    let (kind, summary) = only(kotlin(&class(""), &class("abstract val x: Int")));
    assert_eq!(kind, ChangeKind::Breaking);
    assert!(summary.contains("A.x"), "{summary}");
    assert!(kotlin(&class(""), &class("val y: Int = 1")).is_empty());
}

#[test]
fn kotlin_a_nullable_receiver_is_part_of_the_key() {
    assert_eq!(
        keys(Language::Kotlin, "fun String?.f() {}\nfun String.f() {}\n"),
        ["String.f", "String?.f"]
    );
}

#[test]
fn kotlin_parameter_annotations_are_not_api_shape() {
    let before = "fun f(a: Int, vararg b: Int) {}\nclass A(val x: Int)\n";
    let after =
        "fun f(@Suppress(\"x\") a: Int, @A vararg b: Int) {}\nclass A(@Inject val x: Int)\n";
    assert_eq!(kotlin(before, after), []);
    // An annotated parameter is still required: annotations must not read as `vararg`.
    let (kind, summary) = only(kotlin("fun g() {}\n", "fun g(@A a: Int) {}\n"));
    assert_eq!(kind, ChangeKind::Breaking);
    assert!(summary.contains("gained a required parameter"), "{summary}");
    // Only `vararg` makes a modifier-carrying parameter optional.
    let (_, summary) = only(kotlin(
        "fun h() {}\n",
        "fun h(noinline cb: () -> Unit) {}\n",
    ));
    assert!(summary.contains("gained a required parameter"), "{summary}");
}

#[test]
fn kotlin_renaming_a_function_type_parameter_is_not_a_change() {
    let f = |t: &str| format!("fun <{t} : Any> f(a: {t}, b: List<{t}>): {t}? = null\n");
    assert_eq!(kotlin(&f("T"), &f("U")), []);
    let ext = |t: &str| format!("fun <{t}> List<{t}>.g(a: {t}) {{}}\n");
    assert_eq!(kotlin(&ext("T"), &ext("U")), []);
    // A real change next to a rename is still reported.
    let (_, summary) = only(kotlin(
        &f("T"),
        "fun <U : Any> f(a: U, b: List<U>, c: Int): U? = null\n",
    ));
    assert!(summary.contains("gained a required parameter"), "{summary}");
}

#[test]
fn kotlin_the_display_signature_omits_the_default_public_modifier() {
    let syms = parse_with(Language::Kotlin, "public fun f() {}\npublic open class C\n");
    let shown: Vec<&str> = syms.iter().map(|s| s.signature.as_str()).collect();
    assert!(shown.iter().all(|s| !s.contains("public")), "{shown:?}");
}

#[test]
fn kotlin_a_parenthesized_function_type_receiver_is_part_of_the_key() {
    assert_eq!(
        keys(Language::Kotlin, "fun (() -> Unit).f() {}\n"),
        ["(() -> Unit).f"]
    );
}

#[test]
fn java_a_dollar_in_a_type_parameter_name_is_one_identifier() {
    let f = |t: &str| format!("public class A {{ public <{t}> {t} m({t} a) {{ return a; }} }}\n");
    assert_eq!(java(&f("T$"), &f("U$")), []);
}

#[test]
fn java_parameter_names_annotations_and_final_do_not_change_an_overload_group() {
    let two = |first: &str| {
        format!("public class A {{ public void f({first}) {{}} public void f(String s) {{}} }}\n")
    };
    let base = two("int a");
    for after in [
        "int b",
        "@Deprecated int a",
        "final int a",
        "final @Deprecated int zz",
    ] {
        assert_eq!(java(&base, &two(after)), [], "{after}");
    }
    // A changed parameter type is still a changed declaration.
    let (kind, summary) = only(java(&base, &two("long a")));
    assert_eq!(kind, ChangeKind::Breaking);
    assert!(summary.contains("several declarations"), "{summary}");
}

#[test]
fn kotlin_an_explicit_type_added_to_or_dropped_from_an_inferred_one_is_not_a_change() {
    for (a, b) in [
        ("val x = 1", "val x: Int = 1"),
        ("fun f() = 1", "fun f(): Int = 1"),
    ] {
        let wrap = |d: &str| format!("class A {{\n    {d}\n}}\n");
        assert_eq!(kotlin(&wrap(a), &wrap(b)), [], "{a} -> {b}");
        assert_eq!(kotlin(&wrap(b), &wrap(a)), [], "{b} -> {a}");
    }
    let wrap = |d: &str| format!("class A {{\n    {d}\n}}\n");
    // A real type change, or a val that became a var, still reports.
    assert_eq!(
        kotlin(&wrap("val x: Int = 1"), &wrap("val x: String = \"\"")).len(),
        1
    );
    assert_eq!(kotlin(&wrap("var x = 1"), &wrap("val x: Int = 1")).len(), 1);
    assert_eq!(kotlin(&wrap("val x: Int = 1"), &wrap("var x = 1")).len(), 1);
}

#[test]
fn overrides_are_not_api_and_the_implicit_default_constructor_is() {
    let removed = |found: Vec<ApiChange>| found.iter().any(|c| c.removed);
    assert_eq!(
        java(
            "public class A { @Override public String toString() { return \"\"; } }\n",
            "public class A { }\n"
        ),
        []
    );
    assert_eq!(
        kotlin(
            "class A {\n    override fun toString() = \"\"\n}\n",
            "class A\n"
        ),
        []
    );
    // An explicit no-arg constructor is the implicit one spelled out.
    assert_eq!(
        java("public class A { public A() {} }\n", "public class A { }\n"),
        []
    );
    assert_eq!(
        java("public class A { }\n", "public class A { public A() {} }\n"),
        []
    );
    assert_eq!(kotlin("class A\n", "class A()\n"), []);
    // Adding a constructor takes the implicit one away.
    assert!(
        !java(
            "public class A { }\n",
            "public class A { public A(int x) {} }\n"
        )
        .is_empty()
    );
    assert!(!kotlin("class A\n", "class A(val n: Int)\n").is_empty());
    assert!(!kotlin("class A\n", "class A {\n    constructor(n: Int)\n}\n").is_empty());
    // Removing a real public method still reports.
    assert!(removed(java(
        "public class A { public void f() {} }\n",
        "public class A { }\n"
    )));
    // Interfaces, enums, records and a sealed class have no public implicit constructor.
    for src in [
        "public interface I { }\n",
        "public enum E { X }\n",
        "public record R(int a) { }\n",
    ] {
        assert!(
            !keys(Language::Java, src)
                .iter()
                .any(|k| k.ends_with("<init>")),
            "{src}"
        );
    }
    assert!(
        !keys(Language::Kotlin, "sealed class S\n")
            .iter()
            .any(|k| k.ends_with("<init>"))
    );
}

#[test]
fn kotlin_a_one_line_private_setter_is_not_an_enum_entry() {
    assert_eq!(
        kotlin(
            "class A { var x: Int = 1 }\n",
            "class A { var x: Int = 1; private set }\n"
        ),
        []
    );
    // A real enum entry is still tracked.
    assert!(!kotlin("enum class E { A }\n", "enum class E { A, B }\n").is_empty());
}
