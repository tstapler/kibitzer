//! T3.6g and T3.6h: the five hierarchy checks that read language data (`is_constant_return`,
//! `__init__`, indentation bodies, `self` receivers) fire on Java, Kotlin and Python once the
//! default exclusion is lifted, and the default catalog stays silent on all three.
#![allow(non_snake_case)]

use crate::config::{ArchitectureConfig, Check, default_checks};
use crate::test_support::TempRepo;

#[derive(Clone, Copy)]
struct Lang {
    name: &'static str,
    file: &'static str,
}

const JAVA: Lang = Lang {
    name: "java",
    file: "A.java",
};
const KOTLIN: Lang = Lang {
    name: "kotlin",
    file: "a.kt",
};
const PYTHON: Lang = Lang {
    name: "python",
    file: "a.py",
};
const ALL: [Lang; 3] = [JAVA, KOTLIN, PYTHON];

fn default_check(name: &str) -> Check {
    default_checks()
        .into_iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("{name} missing from default_checks()"))
}

/// Whether `name` reports on `src`, under its default scope or with the exclusion lifted.
fn fires(name: &str, lang: Lang, src: &str, default_scope: bool) -> bool {
    let repo = TempRepo::new("hierarchy-port", &[(lang.file, src)]);
    let mut check = default_check(name);
    if !default_scope {
        check.scope = vec![];
    }
    let result = crate::check::run_architecture_check(
        &check,
        repo.root(),
        repo.files(),
        &ArchitectureConfig::default(),
    )
    .unwrap();
    !result.passed && result.output.contains(&format!("[{name}]"))
}

struct Case {
    check: &'static str,
    /// Per language: (firing source, quiet source that differs by the one guarded property).
    java: (&'static str, &'static str),
    kotlin: (&'static str, &'static str),
    python: (&'static str, &'static str),
}

impl Case {
    fn sources(&self, lang: Lang) -> (&'static str, &'static str) {
        match lang.name {
            "java" => self.java,
            "kotlin" => self.kotlin,
            _ => self.python,
        }
    }
}

const CASES: &[Case] = &[
    Case {
        check: "remove-subclass",
        java: (
            "class Base {}\nclass S extends Base { String kind() { return \"x\"; } }\n",
            "class Base {}\nclass S extends Base { String kind() { return name; } }\n",
        ),
        kotlin: (
            "open class Base\nclass S : Base() {\n    fun kind(): String = \"x\"\n}\n",
            "open class Base\nclass S : Base() {\n    fun kind(): String = \"x$y\"\n}\n",
        ),
        python: (
            "class Base:\n    pass\n\nclass S(Base):\n    def kind(self):\n        return \"x\"\n",
            "class Base:\n    pass\n\nclass S(Base):\n    def kind(self):\n        return self.name\n",
        ),
    },
    Case {
        check: "collapse-hierarchy",
        java: (
            "public class Base { public int a() { return 1; } public int b() { return 2; } public int c() { return 3; } }\npublic class S extends Base { public int a() { return 4; } public int b() { return 5; } public int c() { return 6; } }\n",
            "public class Base { public int a() { return 1; } public int b() { return 2; } public int c() { return 3; } }\npublic class S extends Base { public int a() { return 4; } public int d() { return 5; } public int e() { return 6; } }\n",
        ),
        kotlin: (
            "open class Base {\n    open fun a() = 1\n    open fun b() = 2\n    open fun c() = 3\n}\nclass S : Base() {\n    override fun a() = 4\n    override fun b() = 5\n    override fun c() = 6\n}\n",
            "open class Base {\n    open fun a() = 1\n    open fun b() = 2\n    open fun c() = 3\n}\nclass S : Base() {\n    override fun a() = 4\n    fun d() = 5\n    fun e() = 6\n}\n",
        ),
        python: (
            "class Base:\n    def a(self): return 1\n    def b(self): return 2\n    def c(self): return 3\n\nclass S(Base):\n    def a(self): return 4\n    def b(self): return 5\n    def c(self): return 6\n",
            "class Base:\n    def a(self): return 1\n    def b(self): return 2\n    def c(self): return 3\n\nclass S(Base):\n    def a(self): return 4\n    def d(self): return 5\n    def e(self): return 6\n",
        ),
    },
    Case {
        check: "push-down-method",
        java: (
            "public class Base { public int exec() { return 1; } }\nclass A extends Base { public int go() { return exec(); } }\nclass B extends Base { public int other() { return 2; } }\n",
            "public class Base { public int exec() { return 1; } }\nclass A extends Base { public int go() { return exec(); } }\nclass B extends Base { public int other() { return exec(); } }\n",
        ),
        kotlin: (
            "open class Base {\n    fun exec(): Int { return 1 }\n}\nclass A : Base() {\n    fun go(): Int { return exec() }\n}\nclass B : Base() {\n    fun other(): Int { return 2 }\n}\n",
            "open class Base {\n    fun exec(): Int { return 1 }\n}\nclass A : Base() {\n    fun go(): Int { return exec() }\n}\nclass B : Base() {\n    fun other(): Int { return exec() }\n}\n",
        ),
        python: (
            "class Base:\n    def exec(self):\n        return 1\n\nclass A(Base):\n    def go(self):\n        return self.exec()\n\nclass B(Base):\n    def other(self):\n        return 2\n",
            "class Base:\n    def exec(self):\n        return 1\n\nclass A(Base):\n    def go(self):\n        return self.exec()\n\nclass B(Base):\n    def other(self):\n        return self.exec()\n",
        ),
    },
    Case {
        check: "pull-up-method",
        java: (
            "class Base { void log(int x) {} }\nclass A extends Base {\n  int doIt() {\n    int total = 2;\n    log(total);\n    return total + 1;\n  }\n}\nclass B extends Base {\n  int doIt() {\n    int total = 2;\n    log(total);\n    return total + 1;\n  }\n}\n",
            "class Base { void log(int x) {} }\nclass A extends Base {\n  int doIt() {\n    int total = 2;\n    log(total);\n    return total + 1;\n  }\n}\nclass B extends Base {\n  int doIt() {\n    int total = 3;\n    log(total);\n    return total + 1;\n  }\n}\n",
        ),
        kotlin: (
            "open class Base\nclass A : Base() {\n    fun doIt(): Int {\n        val total = 2\n        println(total)\n        return total + 1\n    }\n}\nclass B : Base() {\n    fun doIt(): Int {\n        val total = 2\n        println(total)\n        return total + 1\n    }\n}\n",
            "open class Base\nclass A : Base() {\n    fun doIt(): Int {\n        val total = 2\n        println(total)\n        return total + 1\n    }\n}\nclass B : Base() {\n    fun doIt(): Int {\n        val total = 3\n        println(total)\n        return total + 1\n    }\n}\n",
        ),
        python: (
            "class Base:\n    pass\n\nclass A(Base):\n    def do(self):\n        total = 2\n        if total:\n            print(total)\n        return total + 1\n\nclass B(Base):\n    def do(self):\n        total = 2\n        if total:\n            print(total)\n        return total + 1\n",
            "class Base:\n    def log(self, x):\n        pass\n\nclass A(Base):\n    def do(self):\n        total = 2\n        super().log(total)\n        return total + 1\n\nclass B(Base):\n    def do(self):\n        total = 2\n        super().log(total)\n        return total + 1\n",
        ),
    },
    Case {
        check: "pull-up-constructor-body",
        java: (
            "class Base { int[] items; void log(int x) {} }\nclass A extends Base {\n  A() {\n    this.items = new int[]{1, 2};\n    log(items.length);\n  }\n}\nclass B extends Base {\n  B() {\n    this.items = new int[]{1, 2};\n    log(items.length);\n  }\n}\n",
            "class Base { int[] items; void log(int x) {} }\nclass A extends Base {\n  A() {\n    this.items = new int[]{1, 2};\n    log(items.length);\n  }\n}\nclass B extends Base {\n  B() {\n    this.items = new int[]{1, 3};\n    log(items.length);\n  }\n}\n",
        ),
        kotlin: (
            "open class Base\nclass A() : Base() {\n    constructor(x: Int) : this() {\n        println(x)\n        println(x + 1)\n    }\n}\nclass B() : Base() {\n    constructor(x: Int) : this() {\n        println(x)\n        println(x + 1)\n    }\n}\n",
            "open class Base\nclass A() : Base() {\n    constructor(x: Int) : this() {\n        println(x)\n        println(x + 1)\n    }\n}\nclass B() : Base() {\n    constructor(x: Int) : this() {\n        println(x)\n        println(x + 2)\n    }\n}\n",
        ),
        python: (
            "class Base:\n    pass\n\nclass A(Base):\n    def __init__(self):\n        self.items = [1, 2]\n        self.count = len(self.items)\n\nclass B(Base):\n    def __init__(self):\n        self.items = [1, 2]\n        self.count = len(self.items)\n",
            "class Base:\n    def __init__(self, n):\n        self.n = n\n\nclass A(Base):\n    def __init__(self):\n        super().__init__(1)\n        self.count = 1\n\nclass B(Base):\n    def __init__(self):\n        super().__init__(1)\n        self.count = 1\n",
        ),
    },
];

#[test]
fn hierarchy_checks_should_Fire_When_ExclusionLiftedOnJavaKotlinAndPython() {
    for case in CASES {
        for lang in ALL {
            let (fire, _) = case.sources(lang);
            assert!(
                fires(case.check, lang, fire, false),
                "{} should fire on {}",
                case.check,
                lang.name
            );
        }
    }
}

#[test]
fn hierarchy_checks_should_StaySilent_When_OneGuardedPropertyDiffers() {
    for case in CASES {
        for lang in ALL {
            let (_, quiet) = case.sources(lang);
            assert!(
                !fires(case.check, lang, quiet, false),
                "{} should be silent on the quiet {} source",
                case.check,
                lang.name
            );
        }
    }
}

#[test]
fn default_hierarchy_checks_should_StaySilent_When_OnlyJavaKotlinOrPythonExists() {
    // `pull-up-method` and `pull-up-constructor-body` have been on by default for Java and
    // Kotlin since before the port; only Python is new to them.
    let jvm_default_on = ["pull-up-method", "pull-up-constructor-body"];
    for case in CASES {
        for lang in ALL {
            if lang.name != "python" && jvm_default_on.contains(&case.check) {
                continue;
            }
            let (fire, _) = case.sources(lang);
            assert!(
                !fires(case.check, lang, fire, true),
                "{} must stay excluded on {} by default",
                case.check,
                lang.name
            );
        }
    }
}

#[test]
fn default_hierarchy_checks_should_KeepGoAndRust_When_JavaAndKotlinAreExcluded() {
    for name in ["remove-subclass", "collapse-hierarchy"] {
        let scope = default_check(name).scope;
        for path in ["a.go", "a.ts", "a.rs"] {
            assert!(crate::glob::matches_scope(path, &scope), "{name} {path}");
        }
        for path in ["A.java", "a.kt", "a.kts", "a.py"] {
            assert!(!crate::glob::matches_scope(path, &scope), "{name} {path}");
        }
    }
}

#[test]
fn remove_subclass_should_StaySilent_When_ConstantReturnIsOnlyInANestedFunction() {
    let python = "class Base:\n    pass\n\nclass S(Base):\n    def kind(self):\n        def helper():\n            return 1\n        return self.pick(helper)\n";
    let java = "class Base {}\nclass S extends Base { Object kind() { return new Object() { int h() { return 1; } }; } }\n";
    let kotlin = "open class Base\nclass S : Base() {\n    fun kind(): () -> Int = { 1 }\n}\n";
    for (lang, src) in [(PYTHON, python), (JAVA, java), (KOTLIN, kotlin)] {
        assert!(!fires("remove-subclass", lang, src, false), "{}", lang.name);
    }
}

#[test]
fn remove_subclass_should_StaySilent_When_AnyMethodIsNotConstant() {
    let python = "class Base:\n    pass\n\nclass S(Base):\n    def kind(self):\n        return \"x\"\n    def other(self):\n        return self.v\n";
    assert!(!fires("remove-subclass", PYTHON, python, false));
}

#[test]
fn pull_up_method_should_FollowPythonBlockStructure_When_IndentationDiffers() {
    let class = |name: &str, tail: &str| {
        format!(
            "class {name}(Base):\n    def do(self, t):\n        if t:\n            t = t + 1\n{tail}"
        )
    };
    let inside = "            return t\n";
    let outside = "        return t\n";
    let src = |b: &str| {
        format!(
            "class Base:\n    pass\n\n{}\n{}",
            class("A", outside),
            class("B", b)
        )
    };
    assert!(fires("pull-up-method", PYTHON, &src(outside), false));
    assert!(!fires("pull-up-method", PYTHON, &src(inside), false));
}

fn py_siblings(a_def: &str, b_def: &str, body: &str) -> String {
    let m = |def: &str, n: &str| format!("    {def}\n{}", body.replace("N", n));
    format!(
        "class Base:\n    pass\n\nclass A(Base):\n{}\nclass B(Base):\n{}",
        m(a_def, "1"),
        m(b_def, "2")
    )
}

#[test]
fn pull_up_method_should_ReadWholeBody_When_HeaderDefaultHoldsHashOrBracket() {
    // The `if` block is nested under the def, so a body that wrongly starts at the second line
    // would still look identical if the differing `a = N` line were skipped.
    let body = "        a = N\n        if d:\n            print(d)\n        return a\n";
    for default in ["\"#\"", "'#'", "\")\"", "\"(\"", "'\\\"#'", "\"\"\"#\"\"\""] {
        let def = format!("def do(self, d={default}):");
        assert!(
            !fires(
                "pull-up-method",
                PYTHON,
                &py_siblings(&def, &def, body),
                false
            ),
            "{default}: bodies differ in `a = N`"
        );
    }
    let same = "        a = 1\n        if d:\n            print(d)\n        return a\n";
    let def = "def do(self, d=\"#\"):";
    let src = py_siblings(def, def, same);
    assert!(
        fires("pull-up-method", PYTHON, &src, false),
        "identical bodies still fire"
    );
}

#[test]
fn pull_up_method_should_StaySilent_When_DecoratorOrAsyncDiffers() {
    let body = "        a = 1\n        if d:\n            print(d)\n        return a\n";
    let plain = "def do(self, d):";
    for other in [
        "@staticmethod\n    def do(self, d):",
        "async def do(self, d):",
    ] {
        let src = py_siblings(plain, other, body);
        assert!(!fires("pull-up-method", PYTHON, &src, false), "{other}");
    }
    assert!(fires(
        "pull-up-method",
        PYTHON,
        &py_siblings(plain, plain, body),
        false
    ));
}
