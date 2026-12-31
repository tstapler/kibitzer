#![allow(non_snake_case)]

use crate::arch_model::{ArchModel, PruneConfig, build_model_from_files};
use crate::test_support::TempRepo;

fn model_with(repo: &TempRepo, include_private: bool) -> ArchModel {
    build_model_from_files(repo.root(), repo.files(), &PruneConfig { include_private })
        .expect("model builds")
}

fn model_of(repo: &TempRepo) -> ArchModel {
    model_with(repo, true)
}

/// 1-based line of the source line carrying `marker` (a trailing `// @x` comment).
fn line_of(src: &str, marker: &str) -> usize {
    src.lines()
        .position(|l| l.trim_end().ends_with(marker))
        .unwrap_or_else(|| panic!("no line marked {marker}"))
        + 1
}

/// Resolved target id of the edge on `line` in the file ending `file`, `None` when unresolved.
fn target(model: &ArchModel, file: &str, line: usize) -> Option<String> {
    let edges: Vec<_> = model
        .call_edges
        .iter()
        .filter(|e| e.file.ends_with(file) && e.line == line)
        .collect();
    assert_eq!(edges.len(), 1, "edges at {file}:{line}: {edges:?}");
    edges[0].resolved.then(|| edges[0].to.clone())
}

fn assert_targets(model: &ArchModel, file: &str, src: &str, expected: &[(&str, Option<&str>)]) {
    for (marker, want) in expected {
        let got = target(model, file, line_of(src, marker));
        assert_eq!(got.as_deref(), *want, "{marker}");
    }
}

const JAVA_APP: &str = "\
package app;
import lib.Util;
import static lib.Helper.go;
import wild.*;
import ext.Base;

class Outer {
    void shared() {}
    public String toString() { return null; }
    class Inner extends Parent {
        void run() {
            shared(); // @outer
            inherited(); // @inherited
            this.own(); // @this
            super.inherited(); // @super
            Util.make(); // @import
            Helper.go2(); // @unimported
            Wild.w(); // @wild
            go(); // @static
            Nested.Deep.d(); // @nested
            lib.Util.make(); // @fqn
            obj.method(); // @value
            toString(); // @object
        }
        void own() {}
    }
    static class Nested { static class Deep { static void d() {} } }
}
class Parent { void inherited() {} }
class Child extends Base {
    void run() {
        helper(); // @external-base
    }
}
";

fn java_repo() -> TempRepo {
    TempRepo::new(
        "jvm-java",
        &[
            ("app/Outer.java", JAVA_APP),
            (
                "lib/Util.java",
                "package lib;\npublic class Util { public static void make() {} }\n",
            ),
            (
                "lib/Helper.java",
                "package lib;\npublic class Helper { public static void go() {} public static void go2() {} }\n",
            ),
            (
                "wild/Wild.java",
                "package wild;\npublic class Wild { public static void w() {} }\n",
            ),
            (
                "app/Base.java",
                "package app;\nclass Base { void helper() {} }\n",
            ),
        ],
    )
}

fn id(model: &ArchModel, file: &str, suffix: &str) -> String {
    model
        .packages
        .values()
        .flat_map(|p| &p.symbols)
        .find(|s| s.file.ends_with(file) && s.id.ends_with(suffix))
        .map(|s| s.id.clone())
        .unwrap_or_else(|| panic!("no symbol {suffix} in {file}"))
}

#[test]
fn java_calls_should_ResolveByType_When_CallNamesThisSuperOrType() {
    let m = model_of(&java_repo());
    let o = "app/Outer.java";
    let want = |f: &str, s: &str| Some(id(&m, f, s));
    let (shared, inherited, own) = (
        want(o, "Outer.shared"),
        want(o, "Parent.inherited"),
        want(o, "Inner.own"),
    );
    let expected: [(&str, Option<String>); 8] = [
        ("// @outer", shared),
        ("// @inherited", inherited.clone()),
        ("// @this", own),
        ("// @super", inherited),
        ("// @import", want("lib/Util.java", "Util.make")),
        ("// @wild", want("wild/Wild.java", "Wild.w")),
        ("// @static", want("lib/Helper.java", "Helper.go")),
        ("// @nested", want(o, "Deep.d")),
    ];
    for (marker, want) in expected {
        assert_eq!(target(&m, o, line_of(JAVA_APP, marker)), want, "{marker}");
    }
    assert_eq!(
        target(&m, o, line_of(JAVA_APP, "// @fqn")),
        want("lib/Util.java", "Util.make"),
        "fully qualified"
    );
}

#[test]
fn java_calls_should_StayUnresolved_When_TargetIsExternalOrNeedsInference() {
    let m = model_of(&java_repo());
    assert_targets(
        &m,
        "app/Outer.java",
        JAVA_APP,
        &[
            // `Helper` is not imported by name (only its static members are).
            ("// @unimported", None),
            ("// @value", None),
            // `Child extends Base` imports `ext.Base`, so the same-package repo `Base` is not it.
            ("// @external-base", None),
            // An inner class has its own Object.toString, never the outer class's.
            ("// @object", None),
        ],
    );
}

const KT_MAIN: &str = "\
package app
import lib.util
import lib.other as renamed
import star.*

class Base {
    fun inherited() {}
    fun callback() {}
    companion object {
        fun make() {}
    }
}

class Child : Base() {
    val callback: () -> Unit = {}
    fun own() {}
    fun require(ok: Boolean) {}
    fun run(f: () -> Unit) {
        own() // @member
        inherited() // @inherited
        this.own() // @this
        this@Child.own() // @label
        super.inherited() // @super
        make() // @companion
        Base.make() // @type
        topLevel() // @toplevel
        util() // @import
        renamed() // @alias
        starFn() // @star
        items.forEach {
            own() // @receiverless
        }
        items.apply {
            own() // @receiver-lambda
        }
        f() // @param
        callback() // @prop
        this.callback() // @this-prop
        require(true) // @stdlib
        ROOT.resolve(1) // @value
        val o = object : Base() {
            fun z() {
                zz() // @anon
            }
        }
    }
    fun localFun() {
        fun topLevel() {}
        topLevel() // @local-fun
    }
}

class Stranger : External() {
    fun go() {
        inherited() // @external-base
        topLevel() // @external-base-top
    }
}

object Single {
    fun p() {}
    fun q() {
        p() // @object
    }
}

fun usesObject() {
    Single.p() // @object-type
}
";

fn kt_repo() -> TempRepo {
    TempRepo::new(
        "jvm-kotlin",
        &[
            ("app/Main.kt", KT_MAIN),
            (
                "app/Top.kt",
                "package app\n\nfun topLevel() {}\nfun callback() {}\n",
            ),
            (
                "lib/Util.kt",
                "package lib\n\nfun util() {}\nfun other() {}\n",
            ),
            ("star/Star.kt", "package star\n\nfun starFn() {}\n"),
        ],
    )
}

#[test]
fn kotlin_calls_should_ResolveByType_When_CallNamesMemberObjectOrPackage() {
    let m = model_of(&kt_repo());
    let o = "app/Main.kt";
    let want = |f: &str, s: &str| Some(id(&m, f, s));
    let own = want(o, "Child.own");
    let inherited = want(o, "Base.inherited");
    let top = want("app/Top.kt", "::topLevel");
    let expected: [(&str, Option<String>); 14] = [
        ("// @member", own.clone()),
        ("// @inherited", inherited.clone()),
        ("// @this", own.clone()),
        ("// @label", own.clone()),
        ("// @super", inherited),
        ("// @companion", want(o, "Base.make")),
        ("// @type", want(o, "Base.make")),
        ("// @toplevel", top),
        ("// @import", want("lib/Util.kt", "::util")),
        ("// @alias", want("lib/Util.kt", "::other")),
        ("// @star", want("star/Star.kt", "::starFn")),
        ("// @receiverless", own),
        ("// @object", want(o, "::p")),
        ("// @object-type", want(o, "::p")),
    ];
    for (marker, want) in expected {
        assert_eq!(target(&m, o, line_of(KT_MAIN, marker)), want, "{marker}");
    }
}

#[test]
fn kotlin_calls_should_StayUnresolved_When_NameIsReboundOrReceiverIsUnknown() {
    let m = model_of(&kt_repo());
    assert_targets(
        &m,
        "app/Main.kt",
        KT_MAIN,
        &[
            ("// @receiver-lambda", None),
            ("// @param", None),
            ("// @prop", None),
            ("// @this-prop", None),
            ("// @stdlib", None),
            ("// @value", None),
            ("// @anon", None),
            ("// @local-fun", None),
            ("// @external-base", None),
            // An unresolved base may define the name, so top-level lookup is not reached.
            ("// @external-base-top", None),
        ],
    );
}

#[test]
fn java_calls_should_NotGuess_When_NameIsRebound_AmbiguousOrHidden() {
    let src = "\
package app;
import a.*;
import b.*;

class Util { static void x() {} }

class Caller {
    private void hidden() {}
    void run(Util Util, List items) {
        Util.x(); // @param-shadows-type
        Other.y(); // @ambiguous-wildcard
        Local.z(); // @local
        new Object() {
            void t() {
                run2(); // @anon-body
            }
        };
        hidden(); // @private
    }
    void run2() {}
    void lambda(List items) {
        items.forEach(Util -> {
            Util.x(); // @lambda-param
        });
    }
}
";
    let repo = TempRepo::new(
        "jvm-java-guess",
        &[
            ("app/App.java", src),
            (
                "a/Other.java",
                "package a;\npublic class Other { public static void y() {} }\n",
            ),
            (
                "b/Other.java",
                "package b;\npublic class Other { public static void y() {} }\n",
            ),
        ],
    );
    let m = model_of(&repo);
    assert_targets(
        &m,
        "app/App.java",
        src,
        &[
            ("// @param-shadows-type", None),
            ("// @ambiguous-wildcard", None),
            ("// @lambda-param", None),
            ("// @anon-body", None),
            (
                "// @private",
                Some(&id(&m, "app/App.java", "Caller.hidden")),
            ),
        ],
    );
}

#[test]
fn java_calls_should_StayUnresolved_When_TargetWasPrunedAsPrivate() {
    let src = "\
package app;
class Base { public void m() {} }
class Sub extends Base {
    private void m() {}
    void go() {
        this.m(); // @pruned
    }
}
";
    let repo = TempRepo::new("jvm-java-pruned", &[("app/App.java", src)]);
    let m = model_with(&repo, false);
    assert_targets(&m, "app/App.java", src, &[("// @pruned", None)]);
    let m = model_with(&repo, true);
    assert_targets(
        &m,
        "app/App.java",
        src,
        &[("// @pruned", Some(&id(&m, "app/App.java", "Sub.m")))],
    );
}

#[test]
fn java_calls_should_NotResolveToTheOtherClass_When_TwoFilesShareAClassName() {
    let src = "\
package a;
class Dup { void m() {} }
class User {
    void go() {
        Dup.m(); // @same-file
    }
}
";
    let repo = TempRepo::new(
        "jvm-java-dup",
        &[
            ("a/User.java", src),
            ("a/Dup.java", "package a;\nclass Dup { void m() {} }\n"),
        ],
    );
    let m = model_of(&repo);
    // The same-file declaration wins over the same-package file; no edge crosses to `Dup.java`.
    let edge = m
        .call_edges
        .iter()
        .find(|e| e.line == line_of(src, "// @same-file"))
        .unwrap();
    assert!(edge.resolved, "{edge:?}");
}

#[test]
fn kotlin_calls_should_ResolveExtensionReceivers_AndNearestSourceSet() {
    let ext = "\
package app

fun Base.extFn() {
    inherited() // @ext-member
    topLevel() // @ext-top
}

fun String.strExt() {
    topLevel() // @ext-unknown-receiver
}
";
    let use_common = "package app\n\nfun common() {\n    plat() // @plat\n}\n";
    let repo = TempRepo::new(
        "jvm-kotlin-ext",
        &[
            ("app/Ext.kt", ext),
            (
                "app/Base.kt",
                "package app\n\nclass Base {\n    fun inherited() {}\n}\nfun topLevel() {}\n",
            ),
            (
                "src/commonMain/Plat.kt",
                "package app\n\nexpect fun plat()\n",
            ),
            (
                "src/jvmMain/Plat.kt",
                "package app\n\nactual fun plat() {}\n",
            ),
            ("src/commonMain/Use.kt", use_common),
            ("src/jvmMain/Use.kt", use_common),
        ],
    );
    let m = model_of(&repo);
    assert_targets(
        &m,
        "app/Ext.kt",
        ext,
        &[
            (
                "// @ext-member",
                Some(&id(&m, "app/Base.kt", "Base.inherited")),
            ),
            ("// @ext-top", Some(&id(&m, "app/Base.kt", "::topLevel"))),
            ("// @ext-unknown-receiver", None),
        ],
    );
    for set in ["commonMain", "jvmMain"] {
        let file = format!("src/{set}/Use.kt");
        assert_targets(
            &m,
            &file,
            use_common,
            &[(
                "// @plat",
                Some(&id(&m, &format!("src/{set}/Plat.kt"), "::plat")),
            )],
        );
    }
}

/// Go-shaped positives for every call-graph consumer, in Java and Kotlin. The model must hold
/// resolved edges (so the silence is not an empty-input artifact) and no consumer may report
/// anything for a `.java`, `.kt` or `.kts` file until T3.6 lifts the exclusion.
#[test]
fn call_graph_consumers_should_StaySilent_When_RepoIsJavaOrKotlin() {
    let repo = TempRepo::new(
        "jvm-calls-silent",
        &[
            (
                "j/Inner.java",
                "package j;\npublic class Inner {\n  public int a() { return 1; }\n  public int b() { return 2; }\n  public int c() { return 3; }\n}\n",
            ),
            (
                "j/Outer.java",
                "package j;\npublic class Outer {\n  private Inner inner = new Inner();\n  public int a() { return inner.a(); }\n  public int b() { return inner.b(); }\n  public int c() { return inner.c(); }\n  private int unused() { return 1; }\n  private int once() { return 2; }\n  public int caller() { return once(); }\n}\n",
            ),
            (
                "j/Base.java",
                "package j;\npublic class Base {\n  public int k() { return 1; }\n  public int shared() { return 3; }\n}\n",
            ),
            (
                "j/Sub.java",
                "package j;\npublic class Sub extends Base {\n  @Override public int k() { return 2; }\n  public int run() { return this.shared(); }\n}\n",
            ),
            (
                "j/Other.java",
                "package j;\npublic class Other extends Base {\n  public int own() { return 4; }\n}\n",
            ),
            (
                "k/Inner.kt",
                "package k\n\nclass Inner {\n    fun a() = 1\n    fun b() = 2\n    fun c() = 3\n}\n",
            ),
            (
                "k/Outer.kt",
                "package k\n\nclass Outer {\n    private val inner = Inner()\n    fun a() = inner.a()\n    fun b() = inner.b()\n    fun c() = inner.c()\n    private fun unused() = 1\n    private fun once() = 2\n    fun caller() = once()\n}\n",
            ),
            (
                "k/Base.kt",
                "package k\n\nopen class Base {\n    open fun k() = 1\n    fun shared() = 3\n}\n",
            ),
            (
                "k/Sub.kt",
                "package k\n\nclass Sub : Base() {\n    override fun k() = 2\n    fun run() = this.shared()\n}\n",
            ),
            (
                "k/Other.kt",
                "package k\n\nclass Other : Base() {\n    fun own() = 4\n}\n",
            ),
        ],
    );
    let model = model_of(&repo);
    for needle in ["Outer.caller", "Sub.run"] {
        assert!(
            model
                .call_edges
                .iter()
                .any(|e| e.resolved && e.from.ends_with(needle)),
            "{needle}: {:?}",
            model.call_edges
        );
    }
    let defaults = crate::config::default_checks();
    for name in [
        "remove-middle-man",
        "single-call-site-delegation",
        "unreferenced-private-symbol",
        "push-down-method",
        "push-down-field",
        "pull-up-method",
        "pull-up-field",
        "remove-subclass",
        "collapse-hierarchy",
    ] {
        let excluded: Vec<String> = defaults
            .iter()
            .find(|c| c.architecture_checker.as_deref() == Some(name))
            .map_or(&[][..], |c| &c.scope[..])
            .iter()
            .filter(|g| g.starts_with('!'))
            .cloned()
            .collect();
        let findings = repo
            .run_registry_entry(name, &crate::config::ArchitectureConfig::default())
            .expect("checker runs");
        let kept: Vec<_> = findings
            .iter()
            .filter(|f| {
                f.file.as_ref().is_none_or(|p| {
                    let rel = p.strip_prefix(repo.root()).unwrap_or(p);
                    crate::glob::matches_scope(&rel.to_string_lossy(), &excluded)
                })
            })
            .collect();
        assert!(kept.is_empty(), "{name} fired: {kept:?}");
    }
}

#[test]
fn kotlin_calls_should_StayUnresolved_When_FactoryFunctionSharesAClassName() {
    let src = "package app\n\nfun user() {\n    Builder() // @ctor\n    plain() // @plain\n}\n";
    let repo = TempRepo::new(
        "jvm-kotlin-ctor",
        &[
            ("app/User.kt", src),
            (
                "app/Builder.kt",
                "package app\n\nclass Builder\nfun Builder(x: Int): Builder = Builder()\nfun plain() {}\n",
            ),
        ],
    );
    let m = model_of(&repo);
    assert_targets(
        &m,
        "app/User.kt",
        src,
        &[
            ("// @ctor", None),
            ("// @plain", Some(&id(&m, "app/Builder.kt", "::plain"))),
        ],
    );
}

#[test]
fn java_calls_should_NotGuess_When_ImplicitMembersFieldsOrAmbiguousBasesApply() {
    let src = "\
package app;
import static a.S1.*;
import static b.S2.*;

class Util { static void x() {} }
interface I1 { default void d() {} }
interface I2 { default void d() {} }
record Rec(int count) {
    int total() {
        return count(); // @record-accessor
    }
}
class Holder {
    Object Util;
    void count() {}
    void viaField() {
        Util.x(); // @field-shadows-type
    }
}
class Both implements I1, I2 {
    void go() {
        I1.super.d();
        d(); // @two-defaults
    }
}
class Wide implements Runnable {
    void helper() {}
    class Inner implements Runnable {
        void go() {
            helper(); // @inert-base
            both(); // @two-static-wildcards
        }
    }
}
class Strange extends Mystery {
    class Inner {
        void go() {
            helper2(); // @outer-has-external-base
        }
    }
    void helper2() {}
}
";
    let repo = TempRepo::new(
        "jvm-java-implicit",
        &[
            ("app/App.java", src),
            (
                "a/S1.java",
                "package a;\npublic class S1 { public static void both() {} }\n",
            ),
            (
                "b/S2.java",
                "package b;\npublic class S2 { public static void both() {} }\n",
            ),
        ],
    );
    let m = model_of(&repo);
    assert_targets(
        &m,
        "app/App.java",
        src,
        &[
            ("// @record-accessor", None),
            ("// @field-shadows-type", None),
            ("// @two-defaults", None),
            ("// @two-static-wildcards", None),
            (
                "// @inert-base",
                Some(&id(&m, "app/App.java", "Wide.helper")),
            ),
            (
                "// @outer-has-external-base",
                Some(&id(&m, "app/App.java", "Strange.helper2")),
            ),
        ],
    );
}

#[test]
fn kotlin_calls_should_StayUnresolved_When_TwoSourceSetsAreEquallyNear() {
    let call = "package app\n\nfun go() {\n    twin() // @twin\n}\n";
    let rec = "package app\n\nfun again(n: Int) {\n    again(n - 1) // @recursion\n}\n";
    let repo = TempRepo::new(
        "jvm-kotlin-tie",
        &[
            ("src/Use.kt", call),
            ("src/Rec.kt", rec),
            ("src/a/Twin.kt", "package app\n\nfun twin() {}\n"),
            ("src/b/Twin.kt", "package app\n\nfun twin() {}\n"),
        ],
    );
    let m = model_of(&repo);
    assert_targets(&m, "src/Use.kt", call, &[("// @twin", None)]);
    assert_targets(
        &m,
        "src/Rec.kt",
        rec,
        &[("// @recursion", Some(&id(&m, "src/Rec.kt", "::again")))],
    );
}

#[test]
fn kotlin_calls_should_StayUnresolved_When_ExtensionOfTheReceiverMayWin() {
    let ext = "\
package app

class Base

fun Base.viaExt() {
    helper() // @ext-on-receiver
    helper2() // @ext-on-other-receiver
    other() // @ext-free
}

fun Base.helper() {}
fun helper() {}
class Other
fun Other.helper2() {}
fun helper2() {}
fun other() {}
";
    let repo = TempRepo::new("jvm-kotlin-ext-wins", &[("app/Ext.kt", ext)]);
    let m = model_of(&repo);
    assert_targets(
        &m,
        "app/Ext.kt",
        ext,
        &[
            (
                "// @ext-on-receiver",
                Some(&id(&m, "app/Ext.kt", "::helper")),
            ),
            ("// @ext-on-other-receiver", None),
            ("// @ext-free", Some(&id(&m, "app/Ext.kt", "::other"))),
        ],
    );
}

#[test]
fn callee_text_should_KeepOnlyNamedForms_When_CallIsJavaOrKotlin() {
    use crate::checker::{GrammarCache, Language};
    let java = "class A { void m() { a.B.c(); this.d(); super.e(); f(); g().h(); new X().i(); } }";
    let kotlin = "fun m() {\n    a.B.c()\n    this.d()\n    super.e()\n    this@A.f()\n    g()\n    h().i()\n    (j)()\n}\n";
    for (language, src, want) in [
        (
            Language::Java,
            java,
            vec!["a.B.c", "this.d", "super.e", "f", "g"],
        ),
        (
            Language::Kotlin,
            kotlin,
            vec!["a.B.c", "this.d", "super.e", "this@A.f", "g", "h"],
        ),
    ] {
        let tree = GrammarCache::new().parse(language, src).unwrap();
        let (sites, _) =
            crate::symbol_extract::extract_call_sites_and_jvm_facts(language, src, &tree, "pkg");
        let got: Vec<&str> = sites.iter().map(|s| s.callee_text.as_str()).collect();
        assert_eq!(got, want, "{language:?}");
    }
}

#[test]
fn java_calls_should_PickTheRightSuperAndScope_When_NamesCollide() {
    let src = "\
package app;
import static a.S1.both;
import static b.S2.*;

class Holder {
    void count() {}
    record Rec(int count) {
        int total() {
            return count(); // @record-accessor
        }
    }
    void useLocal() {
        int count = 0;
        count(); // @method-beside-local
    }
    class First { static class Builder { static void build() {} } }
    class Second { static class Builder { static void build() {} } }
    void other() {
        Builder.build(); // @builder-in-two-outers
        both(); // @single-static-wins
    }
}
class EnumHolder {
    void values() {}
    enum Color {
        RED;
        void go() {
            values(); // @enum-implicit
        }
    }
}
class Declaring { static class Helper { static void h() {} } }
class Elsewhere {
    void go() {
        Helper.h(); // @invisible-nested
    }
}
class Cyc1 extends Cyc2 {}
class Cyc2 extends Cyc1 {
    void go() {
        loop(); // @cycle
    }
}
class WithIface implements Iface {
    void go() {
        super.d(); // @iface-default-via-super
    }
}
interface Iface { default void d() {} }
";
    let repo = TempRepo::new(
        "jvm-java-collide",
        &[
            ("app/App.java", src),
            (
                "a/S1.java",
                "package a;\npublic class S1 { public static void both() {} }\n",
            ),
            (
                "b/S2.java",
                "package b;\npublic class S2 { public static void both() {} }\n",
            ),
        ],
    );
    let m = model_of(&repo);
    assert_targets(
        &m,
        "app/App.java",
        src,
        &[
            ("// @record-accessor", None),
            (
                "// @method-beside-local",
                Some(&id(&m, "app/App.java", "Holder.count")),
            ),
            ("// @builder-in-two-outers", None),
            (
                "// @single-static-wins",
                Some(&id(&m, "a/S1.java", "S1.both")),
            ),
            ("// @cycle", None),
            ("// @enum-implicit", None),
            ("// @invisible-nested", None),
            ("// @iface-default-via-super", None),
        ],
    );
}

#[test]
fn kotlin_calls_should_StayUnresolved_When_TwoSupertypesDefineTheName() {
    let src = "\
package app

open class A {
    open fun f() {}
}
interface I {
    fun f() {}
}
class C : A(), I {
    fun go() {
        super.f() // @ambiguous-super
        super<A>.f() // @labelled-super
    }
}
";
    let repo = TempRepo::new("jvm-kotlin-super", &[("app/App.kt", src)]);
    let m = model_of(&repo);
    assert_targets(
        &m,
        "app/App.kt",
        src,
        &[
            ("// @ambiguous-super", None),
            ("// @labelled-super", Some(&id(&m, "app/App.kt", "A.f"))),
        ],
    );
}

#[test]
fn kotlin_calls_should_FollowDeclarationShapes_When_ClassesNestOrCarryProperties() {
    let src = "\
package app

class Outer(val injected: () -> Unit) {
    object Nested {
        fun deep() {}
    }
    fun own() {}
    fun own2() {}
    fun go() {
        injected() // @ctor-property
        val stored = {
            own() // @plain-lambda
        }
        Outer.Nested.deep() // @nested-object
    }
    fun go2() {
        items.forEach { own ->
            own() // @lambda-param
        }
    }
}

class Wrapper {
    fun values() {}
    enum class Color { RED;
        fun go() {
            values() // @enum-implicit
        }
    }
}

fun Outer?.viaNullable() {
    own() // @nullable-receiver
}

fun injected() {}

fun Outer.withLocalClass() {
    class Local {
        fun m() {
            own2() // @local-class-in-ext
        }
    }
}
fun own2() {}
";
    let repo = TempRepo::new("jvm-kotlin-shapes", &[("app/App.kt", src)]);
    let m = model_of(&repo);
    assert_targets(
        &m,
        "app/App.kt",
        src,
        &[
            ("// @ctor-property", None),
            ("// @plain-lambda", Some(&id(&m, "app/App.kt", "Outer.own"))),
            ("// @lambda-param", None),
            (
                "// @nested-object",
                Some(&id(&m, "app/App.kt", "Outer.deep")),
            ),
            ("// @enum-implicit", None),
            ("// @local-class-in-ext", None),
            (
                "// @nullable-receiver",
                Some(&id(&m, "app/App.kt", "Outer.own")),
            ),
        ],
    );
}

#[test]
fn call_edges_should_BeDropped_When_CalleeChainExceedsTheLengthCap() {
    let chain = vec!["segment"; 40].join(".");
    let src = format!("class A {{ void m() {{ {chain}.call(); brief(); }} }}");
    let repo = TempRepo::new("jvm-java-cap", &[("A.java", &src)]);
    let m = model_of(&repo);
    let callees: Vec<&str> = m.call_edges.iter().map(|e| e.to.as_str()).collect();
    assert_eq!(callees, ["brief"]);
}

#[test]
fn call_edges_should_StayInTheirLanguage_When_JavaAndGoShareANameInOneRepo() {
    let java =
        "package app;\nclass A {\n    void m() {\n        orphan(); // @java-call\n    }\n}\n";
    let repo = TempRepo::new(
        "jvm-go-mixed",
        &[
            ("app/A.java", java),
            (
                "pkg/pkg.go",
                "package pkg\n\nfunc orphan() {}\n\nfunc Bar() {\n\tBaz()\n}\n\nfunc Baz() {}\n",
            ),
        ],
    );
    let m = model_of(&repo);
    assert_targets(&m, "app/A.java", java, &[("// @java-call", None)]);
    assert_eq!(
        target(&m, "pkg/pkg.go", 6),
        Some(id(&m, "pkg/pkg.go", "::Baz"))
    );
}

#[test]
fn kotlin_calls_should_ResolveTheFunction_When_LocalValReusesItsName() {
    let src = "\
package app

class Holder {
    fun status() {}
    fun commit() {
        val status = status() // @own-initializer
        status() // @after-declaration
    }
}
";
    let repo = TempRepo::new("jvm-kotlin-initializer", &[("app/App.kt", src)]);
    let m = model_of(&repo);
    assert_targets(
        &m,
        "app/App.kt",
        src,
        &[
            (
                "// @own-initializer",
                Some(&id(&m, "app/App.kt", "Holder.status")),
            ),
            ("// @after-declaration", None),
        ],
    );
}

#[test]
fn kotlin_calls_should_StayUnresolved_When_LocalFunctionCallsItself() {
    let src = "\
package app

fun rec(n: Int) {}

fun outer() {
    fun rec(n: Int) {
        rec(n - 1) // @local-recursion
    }
}
";
    let repo = TempRepo::new("jvm-kotlin-local-rec", &[("app/App.kt", src)]);
    let m = model_of(&repo);
    assert_targets(&m, "app/App.kt", src, &[("// @local-recursion", None)]);
}

#[test]
fn kotlin_calls_should_StayUnresolved_When_LocalNameMerelyStartsWithThisOrSuper() {
    let src = "\
package app

fun superFn() {}
fun thisBar() {}
fun helper() {}

class C {
    fun go() {
        val superFn = { 1 }
        superFn() // @super-prefix
        val thisBar = { 2 }
        thisBar() // @this-prefix
        val helper = { 3 }
        helper() // @plain
    }
}
";
    let repo = TempRepo::new("jvm-kotlin-keyword-prefix", &[("app/App.kt", src)]);
    let m = model_of(&repo);
    assert_targets(
        &m,
        "app/App.kt",
        src,
        &[
            ("// @super-prefix", None),
            ("// @this-prefix", None),
            ("// @plain", None),
        ],
    );
}

#[test]
fn java_calls_should_NotResolveToRepoClass_When_ExternalBaseMayDeclareMemberType() {
    let helper = "package p;\npublic class Helper { public static void go() {} }\n";
    let external = "\
package p;
class Use2 extends ext.Lib {
    void a() { Helper.go(); } // @external-base
}
class Use3 implements Runnable {
    public void run() { Helper.go(); } // @inert-base
}
class Use4 extends Plain {
    void a() { Helper.go(); } // @resolved-base-no-member
}
class Plain {}
class Use5 extends Holder {
    void a() { Helper.go(); } // @resolved-base-member
}
class Holder { static class Helper { static void go() {} } }
class Use6 {
    static class Helper { static void go() {} }
    class In extends ext.Lib {
        void a() { Helper.go(); } // @own-outer-shadowed-by-inherited
    }
    void b() { Helper.go(); } // @declared-member
}
class Use7 extends ext.Lib {
    static class Helper { static void go() {} }
    void a() { Helper.go(); } // @declared-beats-inherited
    void anon() {
        new ext.Lib() {
            void f() { Helper.go(); } // @anonymous-body
        };
    }
}
class Use8 extends Mid {
    void a() { Helper.go(); } // @transitive-external
}
class Mid extends ext.Lib {}
";
    let repo = TempRepo::new(
        "jvm-java-member-types",
        &[("p/Helper.java", helper), ("p/Use.java", external)],
    );
    let m = model_of(&repo);
    assert_targets(
        &m,
        "p/Use.java",
        external,
        &[
            ("// @external-base", None),
            (
                "// @inert-base",
                Some(&id(&m, "p/Helper.java", "Helper.go")),
            ),
            (
                "// @resolved-base-no-member",
                Some(&id(&m, "p/Helper.java", "Helper.go")),
            ),
            ("// @resolved-base-member", None),
            ("// @own-outer-shadowed-by-inherited", None),
            (
                "// @declared-member",
                Some(&id(&m, "p/Use.java", "Helper.go")),
            ),
            (
                "// @declared-beats-inherited",
                Some(&id(&m, "p/Use.java", "Helper.go")),
            ),
            ("// @anonymous-body", None),
            ("// @transitive-external", None),
        ],
    );
}

#[test]
fn kotlin_calls_should_StayUnresolved_When_NameIsImplicitOrBoundInAnUnusualForm() {
    let src = "\
package app

fun copy() {}
fun helper() {}
fun maxOf() {}
fun synchronized() {}

data class D(val a: Int) {
    fun go() {
        copy() // @data-copy
    }
}

class C(val x: List<Int>) {
    fun catcher() {
        try {
            helper() // @before-catch
        } catch (helper: Exception) {
            helper() // @catch-param
        }
    }
    fun stdlib() {
        maxOf() // @maxOf
        synchronized() // @synchronized
    }
    fun receiverless(m: MutableMap<Int, Int>) {
        m.getOrPut(1) {
            helper() // @getOrPut
        }
        x.sumOf {
            helper() // @sumOf
        }
    }
    fun receiver() {
        with(x) {
            this.plain() // @this-in-receiver-lambda
        }
    }
    fun plain() {}
    inner class In {
        fun other() {}
        fun go() {
            this@C.plain() // @labelled-owner
            this@C.other() // @labelled-owner-lacks
            this@Missing.plain() // @unknown-label
        }
    }
}
";
    let repo = TempRepo::new("jvm-kotlin-unusual", &[("app/App.kt", src)]);
    let m = model_of(&repo);
    let helper = id(&m, "app/App.kt", "helper");
    assert_targets(
        &m,
        "app/App.kt",
        src,
        &[
            ("// @data-copy", None),
            ("// @before-catch", Some(&helper)),
            ("// @catch-param", None),
            ("// @maxOf", None),
            ("// @synchronized", None),
            ("// @getOrPut", Some(&helper)),
            ("// @sumOf", Some(&helper)),
            ("// @this-in-receiver-lambda", None),
            ("// @labelled-owner", Some(&id(&m, "app/App.kt", "C.plain"))),
            ("// @labelled-owner-lacks", None),
            ("// @unknown-label", None),
        ],
    );
}

#[test]
fn java_calls_should_StayUnresolved_When_TypeNameIsBoundByAnUnusualForm() {
    let util = "package p;\npublic class Util { public static void run() {} }\n";
    let src = "\
package p;
import java.util.List;
class Use {
    void forEach(List<Util> l) {
        for (Util Util : l) { Util.run(); } // @enhanced-for
    }
    void caught() {
        try { } catch (RuntimeException Util) { Util.run(); } // @catch
    }
    void resource() throws Exception {
        try (java.io.Reader Util = null) { Util.run(); } // @resource
    }
    void pattern(Object o) {
        if (o instanceof String Util) { Util.run(); } // @instanceof
    }
    void lambda() {
        java.util.function.BiConsumer<String, String> f = (Util, y) -> Util.run(); // @inferred
    }
    void plain() { Util.run(); } // @unbound
}
";
    let repo = TempRepo::new(
        "jvm-java-bound-forms",
        &[("p/Util.java", util), ("p/Use.java", src)],
    );
    let m = model_of(&repo);
    assert_targets(
        &m,
        "p/Use.java",
        src,
        &[
            ("// @enhanced-for", None),
            ("// @catch", None),
            ("// @resource", None),
            ("// @instanceof", None),
            ("// @inferred", None),
            ("// @unbound", Some(&id(&m, "p/Util.java", "Util.run"))),
        ],
    );
}

#[test]
fn java_calls_should_NotSkipPastAnExternalStaticImport_When_ALaterWildcardMatches() {
    let util = "package p;\npublic class Util { public static void run() {} }\n";
    let src = "\
package q;
import static ext.Lib.run;
import static p.Util.*;
class Use {
    void go() { run(); } // @single-import-external
}
";
    let repo = TempRepo::new(
        "jvm-java-static-import",
        &[("p/Util.java", util), ("q/Use.java", src)],
    );
    let m = model_of(&repo);
    assert_targets(
        &m,
        "q/Use.java",
        src,
        &[("// @single-import-external", None)],
    );
}

#[test]
fn java_calls_should_StayUnresolved_When_EnumConstantBodyCallsABareName() {
    let src = "\
package p;
enum E {
    A { void f() { helper(); } }; // @constant-body
    void helper() {}
}
";
    let repo = TempRepo::new("jvm-java-enum-body", &[("p/E.java", src)]);
    let m = model_of(&repo);
    assert_targets(&m, "p/E.java", src, &[("// @constant-body", None)]);
}

#[test]
fn java_calls_should_ResolveThroughInertBasesAndObjectMethods_ByTheirListedNames() {
    let lib = "package lib;\npublic class U {\n";
    let inert = [
        "Closeable",
        "Cloneable",
        "Serializable",
        "AutoCloseable",
        "Comparable",
    ];
    let object = ["finalize", "clone", "wait"];
    let mut u = String::from(lib);
    let mut users = String::from("package q;\nimport static lib.U.*;\n");
    for (i, base) in inert.iter().enumerate() {
        u.push_str(&format!("public static void inert{i}() {{}}\n"));
        users.push_str(&format!(
            "class I{i} implements {base} {{ void go() {{ inert{i}(); }} }}\n"
        ));
    }
    for name in object {
        u.push_str(&format!("public static void {name}() {{}}\n"));
        users.push_str(&format!(
            "class O{name} {{ void go() {{ {name}(); }} }} // @o-{name}\n"
        ));
    }
    u.push_str("}\n");
    let repo = TempRepo::new(
        "jvm-java-tables",
        &[("lib/U.java", &u), ("q/Use.java", &users)],
    );
    let m = model_of(&repo);
    for (i, base) in inert.iter().enumerate() {
        let line = line_of(&users, &format!("{{ inert{i}(); }} }}"));
        assert_eq!(
            target(&m, "q/Use.java", line),
            Some(id(&m, "lib/U.java", &format!("U.inert{i}"))),
            "{}",
            base
        );
    }
    for name in object {
        assert_eq!(
            target(&m, "q/Use.java", line_of(&users, &format!("// @o-{name}"))),
            None,
            "{name}"
        );
    }
}

#[test]
fn kotlin_calls_should_StayUnresolved_When_ALocalClassInAReceiverLambdaCallsAnOuterName() {
    let src = "\
package app

class Holder {
    fun m() {}
    fun go(x: Int) {
        with(x) {
            object Inner {
                fun run() {
                    m() // @outer-name-behind-receiver
                }
            }
        }
    }
}
";
    let repo = TempRepo::new("jvm-kotlin-lambda-class", &[("app/App.kt", src)]);
    let m = model_of(&repo);
    assert_targets(
        &m,
        "app/App.kt",
        src,
        &[("// @outer-name-behind-receiver", None)],
    );
}

#[test]
fn java_calls_should_ResolveInherited_When_TheBaseHasAnExternalBaseOfItsOwn() {
    let src = "\
package p;
class Base extends ext.Lib { void m() {} static class Inner { void k() {} } }
class A extends Base {
    void go() { m(); } // @inherited-bare
}
class Outer {
    class B extends Base {
        void go() { m(); } // @nested-subclass
    }
}
";
    let repo = TempRepo::new("jvm-java-mixed-bases", &[("p/A.java", src)]);
    let m = model_of(&repo);
    let want = id(&m, "p/A.java", "Base.m");
    assert_targets(
        &m,
        "p/A.java",
        src,
        &[
            ("// @inherited-bare", Some(&want)),
            ("// @nested-subclass", Some(&want)),
        ],
    );
}

#[test]
fn jvm_calls_should_StayUnresolved_When_AnOverloadOfAnotherArityMayBeTheTarget() {
    let java = "\
package p;
class A { void m() {} void v() {} void same() {} void w(String s) {} }
class I { void m(int x) {} }
class B extends A {
    void m(int x) {}
    void v(int... a) {}
    void w(int a) {}
    void w() {}
    void same() {}
    void t() {
        m(); // @overload
        v(1, 2); // @varargs
        w(str); // @merged
        same(); // @override
    }
}
class C extends A implements ext.Marker {
    void same() {}
    void u() { same(); } // @unknown-base
}
class Two {
    void o() {}
    void o(int x) {}
    void t() { o(1); } // @same-class
}
";
    let kt = "\
package q
open class KA {
    fun m() {}
    fun d(s: String) {}
    fun same() {}
    fun v(s: String) {}
}
class KB : KA() {
    fun m(x: Int) {}
    fun d(a: Int = 0) {}
    fun v(vararg a: Int) {}
    fun same() {}
    fun t() {
        m() // @k-overload
        d(str) // @k-default
        v(str) // @k-vararg
        same() // @k-override
    }
}
";
    let repo = TempRepo::new("jvm-overloads", &[("p/A.java", java), ("q/K.kt", kt)]);
    let m = model_of(&repo);
    assert_targets(
        &m,
        "p/A.java",
        java,
        &[
            ("// @overload", None),
            ("// @varargs", None),
            ("// @merged", None),
            ("// @override", Some(&id(&m, "p/A.java", "B.same"))),
            ("// @unknown-base", Some(&id(&m, "p/A.java", "C.same"))),
            ("// @same-class", Some(&id(&m, "p/A.java", "Two.o"))),
        ],
    );
    assert_targets(
        &m,
        "q/K.kt",
        kt,
        &[
            ("// @k-overload", None),
            ("// @k-default", None),
            ("// @k-vararg", None),
            ("// @k-override", Some(&id(&m, "q/K.kt", "KB.same"))),
        ],
    );
}

#[test]
fn java_calls_should_StayUnresolved_When_TwoBasesDefineTheNameAndTheClassOverridesIt() {
    let src = "\
package p;
interface I { void m(int x); }
class A { void m() {} }
class B extends A implements I {
    void m() {}
    void t() { m(); } // @conflict
}
";
    let repo = TempRepo::new("jvm-overload-conflict", &[("p/B.java", src)]);
    let m = model_of(&repo);
    assert_targets(&m, "p/B.java", src, &[("// @conflict", None)]);
}

/// One class per table entry, so deleting any single entry flips exactly one assertion.
#[test]
fn java_calls_should_NotFallToAStaticImport_When_NameIsAnObjectOrImplicitEnumMember() {
    let object = [
        "toString",
        "equals",
        "hashCode",
        "getClass",
        "notify",
        "notifyAll",
        "wait",
        "clone",
        "finalize",
    ];
    let enum_names = ["values", "valueOf", "ordinal", "name", "compareTo"];
    let mut lib = String::from("package lib;\npublic class U {\n");
    let mut users = String::from("package q;\nimport static lib.U.*;\n");
    for name in object.iter().chain(&enum_names) {
        lib.push_str(&format!("public static void {name}() {{}}\n"));
    }
    for name in object {
        users.push_str(&format!(
            "class O{name} {{ void go() {{ {name}(); }} }} // @o-{name}\n"
        ));
    }
    for name in enum_names {
        users.push_str(&format!(
            "enum E{name} {{ A; void go() {{ {name}(); }} }} // @e-{name}\n"
        ));
    }
    lib.push_str("}\n");
    let repo = TempRepo::new(
        "jvm-java-implicit-members",
        &[("lib/U.java", &lib), ("q/Use.java", &users)],
    );
    let m = model_of(&repo);
    let mut wrong = Vec::new();
    for (prefix, name) in object
        .iter()
        .map(|n| ("o", n))
        .chain(enum_names.iter().map(|n| ("e", n)))
    {
        let marker = format!("// @{prefix}-{name}");
        if target(&m, "q/Use.java", line_of(&users, &marker)).is_some() {
            wrong.push(marker);
        }
    }
    assert!(wrong.is_empty(), "resolved: {wrong:?}");
}

#[test]
fn java_calls_should_IgnoreEveryInertBase_When_ResolvingThroughAStaticImport() {
    let inert = [
        ("Object", "extends"),
        ("Any", "extends"),
        ("Serializable", "implements"),
        ("Cloneable", "implements"),
        ("Comparable", "implements"),
        ("AutoCloseable", "implements"),
        ("Closeable", "implements"),
        ("Runnable", "implements"),
    ];
    let mut lib = String::from("package lib;\npublic class U {\n");
    let mut users = String::from("package q;\nimport static lib.U.*;\n");
    for (i, (base, kw)) in inert.iter().enumerate() {
        lib.push_str(&format!("public static void hit{i}() {{}}\n"));
        users.push_str(&format!(
            "class I{i} {kw} {base} {{ void go() {{ hit{i}(); }} }}\n"
        ));
    }
    lib.push_str("}\n");
    let repo = TempRepo::new(
        "jvm-java-inert-bases",
        &[("lib/U.java", &lib), ("q/Use.java", &users)],
    );
    let m = model_of(&repo);
    let mut wrong = Vec::new();
    for (i, (base, _)) in inert.iter().enumerate() {
        let line = line_of(&users, &format!("{{ hit{i}(); }} }}"));
        let want = Some(id(&m, "lib/U.java", &format!("U.hit{i}")));
        if target(&m, "q/Use.java", line) != want {
            wrong.push(*base);
        }
    }
    assert!(wrong.is_empty(), "unresolved: {wrong:?}");
}

#[test]
fn kotlin_calls_should_FollowTheStdlibAndReceiverlessTables_ForEveryListedName() {
    let stdlib = [
        "require",
        "check",
        "error",
        "assert",
        "TODO",
        "println",
        "print",
        "listOf",
        "mapOf",
        "setOf",
        "arrayOf",
        "emptyList",
        "mutableListOf",
        "lazy",
        "run",
        "with",
        "apply",
        "let",
        "also",
        "repeat",
        "synchronized",
        "maxOf",
        "minOf",
    ];
    let receiverless = [
        "let",
        "also",
        "map",
        "mapNotNull",
        "mapIndexed",
        "flatMap",
        "forEach",
        "forEachIndexed",
        "filter",
        "filterNot",
        "any",
        "all",
        "none",
        "first",
        "firstOrNull",
        "find",
        "count",
        "sumOf",
        "sortedBy",
        "groupBy",
        "associate",
        "associateBy",
        "fold",
        "reduce",
        "takeIf",
        "takeUnless",
        "use",
        "repeat",
        "lazy",
        "synchronized",
        "onEach",
        "getOrPut",
        "getOrElse",
        "require",
        "check",
        "assert",
    ];
    let mut src = String::from("package app\n\nfun helper() {}\n");
    for name in stdlib {
        src.push_str(&format!("fun {name}() {{}}\n"));
    }
    src.push_str("class C(val x: List<Int>) {\n");
    for name in stdlib {
        src.push_str(&format!("    fun s_{name}() {{ {name}() }} // @s-{name}\n"));
    }
    for name in receiverless {
        src.push_str(&format!(
            "    fun r_{name}() {{\n        x.{name} {{\n            helper() // @r-{name}\n        }}\n    }}\n"
        ));
    }
    src.push_str("}\n");
    let repo = TempRepo::new("jvm-kotlin-tables", &[("app/App.kt", &src)]);
    let m = model_of(&repo);
    let helper = id(&m, "app/App.kt", "::helper");
    let mut wrong = Vec::new();
    for name in stdlib {
        let marker = format!("// @s-{name}");
        if target(&m, "app/App.kt", line_of(&src, &marker)).is_some() {
            wrong.push(marker);
        }
    }
    for name in receiverless {
        let marker = format!("// @r-{name}");
        if target(&m, "app/App.kt", line_of(&src, &marker)) != Some(helper.clone()) {
            wrong.push(marker);
        }
    }
    assert!(wrong.is_empty(), "wrong: {wrong:?}");
}

/// The supertype-lookup depth cap trades recall on absurdly deep nesting for termination.
#[test]
fn java_calls_should_StayUnresolved_When_NestingIsDeeperThanTheTypeLookupCap() {
    let build = |levels: usize| {
        let mut src = String::from("package p;\nclass T { void m() {} }\n");
        for k in 0..levels {
            src.push_str(&format!("class E{k} {{}}\n"));
        }
        for k in 0..levels {
            src.push_str(&format!("class C{k} extends E{k} {{\n"));
        }
        src.push_str(&format!(
            "class Leaf extends T {{ void go() {{ m(); }} }} // @deep\n{}",
            "}\n".repeat(levels)
        ));
        src
    };
    let (shallow, deep) = (build(3), build(12));
    let repo = TempRepo::new(
        "jvm-deep-nesting",
        &[
            ("p/Shallow.java", &shallow),
            ("q/Deep.java", &deep.replace("package p;", "package q;")),
        ],
    );
    let m = model_of(&repo);
    let found = |file: &str, src: &str| target(&m, file, line_of(src, "// @deep"));
    assert_eq!(
        found("p/Shallow.java", &shallow),
        Some(id(&m, "p/Shallow.java", "T.m"))
    );
    assert_eq!(found("q/Deep.java", &deep), None);
}
