//! Opt-in `remove-middle-man`, `single-call-site-delegation` and `unreferenced-private-symbol`
//! for Python, Java and Kotlin, run over the call edges those languages gained in T3.3c-e.
//! The model keeps only `exported`, so the two symbol checks read the declaration header back
//! and keep plain `private` (Python: `_name`) members with no annotation or decorator; any extra
//! textual occurrence of the name vetoes a finding.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::arch_model::{ArchModel, SymbolKind, SymbolNode};
use crate::architecture_checks::{ArchFinding, ArchModelChecker};
use crate::checker::Language;
use crate::config::ArchitectureConfig;
use crate::single_call_site_delegation::{call_site_counts, finding_for};
use crate::unreferenced_symbols::{
    ENTRYPOINT_NAMES, build_word_occurrence_counts, is_plausible_identifier,
};

/// Lines of declaration header read back; covers annotations stacked above a signature.
const HEADER_LINES: usize = 8;

/// Private Java/Kotlin members the JVM calls by name, so no call site ever mentions them.
const JVM_RUNTIME_INVOKED: &[&str] = &[
    "writeObject",
    "readObject",
    "readObjectNoData",
    "readResolve",
    "writeReplace",
];

pub struct MiddleManLangChecker {
    name: &'static str,
    language: Language,
}

pub struct SingleCallSiteLangChecker {
    name: &'static str,
    language: Language,
}

pub struct UnreferencedLangChecker {
    name: &'static str,
    language: Language,
}

pub const MIDDLE_MAN_LANG_CHECKERS: [MiddleManLangChecker; 3] = [
    MiddleManLangChecker {
        name: "remove-middle-man-python",
        language: Language::Python,
    },
    MiddleManLangChecker {
        name: "remove-middle-man-java",
        language: Language::Java,
    },
    MiddleManLangChecker {
        name: "remove-middle-man-kotlin",
        language: Language::Kotlin,
    },
];

pub const SINGLE_CALL_SITE_LANG_CHECKERS: [SingleCallSiteLangChecker; 3] = [
    SingleCallSiteLangChecker {
        name: "single-call-site-delegation-python",
        language: Language::Python,
    },
    SingleCallSiteLangChecker {
        name: "single-call-site-delegation-java",
        language: Language::Java,
    },
    SingleCallSiteLangChecker {
        name: "single-call-site-delegation-kotlin",
        language: Language::Kotlin,
    },
];

pub const UNREFERENCED_LANG_CHECKERS: [UnreferencedLangChecker; 3] = [
    UnreferencedLangChecker {
        name: "unreferenced-private-symbol-python",
        language: Language::Python,
    },
    UnreferencedLangChecker {
        name: "unreferenced-private-symbol-java",
        language: Language::Java,
    },
    UnreferencedLangChecker {
        name: "unreferenced-private-symbol-kotlin",
        language: Language::Kotlin,
    },
];

/// The nine opt-in per-language siblings, for `architecture_checks::model_registry`.
pub fn lang_checkers() -> Vec<Box<dyn ArchModelChecker>> {
    let mut out: Vec<Box<dyn ArchModelChecker>> = Vec::new();
    out.extend(MIDDLE_MAN_LANG_CHECKERS.map(|c| Box::new(c) as Box<dyn ArchModelChecker>));
    out.extend(SINGLE_CALL_SITE_LANG_CHECKERS.map(|c| Box::new(c) as Box<dyn ArchModelChecker>));
    out.extend(UNREFERENCED_LANG_CHECKERS.map(|c| Box::new(c) as Box<dyn ArchModelChecker>));
    out
}

fn in_language(sym: &SymbolNode, language: Language) -> bool {
    Language::for_path(&sym.file) == Some(language)
}

/// A constructor is invoked by `new`/`Type(...)`, which is not a call edge.
fn is_constructor(sym: &SymbolNode, language: Language) -> bool {
    match language {
        Language::Python => matches!(sym.name.as_str(), "__init__" | "__new__"),
        Language::Java => sym.parent.as_deref() == Some(sym.name.as_str()),
        _ => sym.name == "constructor",
    }
}

impl ArchModelChecker for MiddleManLangChecker {
    fn name(&self) -> &str {
        self.name
    }

    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let implementers = crate::middle_man::implementer_type_ids(model);
        let mut declarations = Declarations::default();
        let mut findings: Vec<ArchFinding> = model
            .packages
            .values()
            .flat_map(|pkg| {
                crate::middle_man::findings_for_package(pkg, &model.repo_root, self.name, |sym| {
                    in_language(sym, self.language)
                        && !is_constructor(sym, self.language)
                        && !crate::middle_man::implements_declared_interface(sym, &implementers)
                        && !declarations.overrides(sym, self.language)
                })
            })
            .collect();
        findings.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
        findings
    }
}

fn has_word(text: &str, word: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(|w| w == word)
}

/// Source lines per file, read once; an unreadable file reads as "not a plain private member".
#[derive(Default)]
struct Declarations {
    files: HashMap<PathBuf, Option<Vec<String>>>,
}

impl Declarations {
    fn is_plain_private(&mut self, sym: &SymbolNode, language: Language) -> bool {
        if is_constructor(sym, language)
            || !matches!(sym.kind, SymbolKind::Function | SymbolKind::Method)
        {
            return false;
        }
        if language != Language::Python && JVM_RUNTIME_INVOKED.contains(&sym.name.as_str()) {
            return false;
        }
        if language == Language::Python {
            let dunder = sym.name.starts_with("__") && sym.name.ends_with("__");
            // `exported` is false only for `_`-prefixed names, so a public name never gets here.
            return !dunder && !self.is_decorated(sym);
        }
        let Some(header) = self.header(sym) else {
            return false;
        };
        let has_word = |w: &str| has_word(&header, w);
        // `a + b` and `a()` reach an `operator fun` without ever naming it.
        !header.contains('@') && has_word("private") && !has_word("operator")
    }

    /// Java `@Override` / Kotlin `override`: the supertype forces the method, so a forward is not
    /// a middle man to remove.
    fn overrides(&mut self, sym: &SymbolNode, language: Language) -> bool {
        match (language, self.header(sym)) {
            (Language::Java, Some(h)) => h.contains("@Override"),
            (Language::Kotlin, Some(h)) => has_word(&h, "override"),
            _ => false,
        }
    }

    /// Everything before the parameter list: annotations, modifiers, type and name.
    fn header(&mut self, sym: &SymbolNode) -> Option<String> {
        let lines = self.lines(sym)?;
        let header = lines
            .iter()
            .skip(sym.line.saturating_sub(1))
            .take(HEADER_LINES)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        Some(header.split('(').next().unwrap_or_default().to_string())
    }

    /// A decorator line sits directly above the `def`, possibly several for a multi-line call.
    fn is_decorated(&mut self, sym: &SymbolNode) -> bool {
        let Some(lines) = self.lines(sym) else {
            return true;
        };
        lines
            .iter()
            .take(sym.line.saturating_sub(1))
            .rev()
            .take_while(|l| !l.trim().is_empty())
            .any(|l| l.trim_start().starts_with('@'))
    }

    fn lines(&mut self, sym: &SymbolNode) -> Option<&Vec<String>> {
        self.files
            .entry(sym.file.clone())
            .or_insert_with(|| {
                std::fs::read_to_string(&sym.file)
                    .ok()
                    .map(|t| t.lines().map(str::to_string).collect())
            })
            .as_ref()
    }
}

fn candidates(
    model: &ArchModel,
    language: Language,
    keep: impl Fn(&SymbolNode) -> bool,
) -> Vec<&SymbolNode> {
    let mut declarations = Declarations::default();
    model
        .packages
        .values()
        .flat_map(|pkg| pkg.symbols.iter())
        .filter(|s| !s.exported && in_language(s, language) && keep(s))
        .filter(|s| declarations.is_plain_private(s, language))
        .filter(|s| is_plausible_identifier(&s.name))
        .collect()
}

impl ArchModelChecker for SingleCallSiteLangChecker {
    fn name(&self) -> &str {
        self.name
    }

    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let counts = call_site_counts(model);
        let candidates = candidates(model, self.language, |s| {
            s.is_pure_delegation && counts.get(s.id.as_str()).copied() == Some(1)
        });
        if candidates.is_empty() {
            return Vec::new();
        }
        let words = build_word_occurrence_counts(model);
        let mut findings: Vec<ArchFinding> = candidates
            .into_iter()
            // Its declaration and its one call: a third occurrence is a value use, an override,
            // a call the edges missed or a same-named symbol, none of which may be inlined blindly.
            .filter(|s| words.get(&s.name).copied().unwrap_or(0) <= 2)
            .map(|s| finding_for(s, self.name))
            .collect();
        findings.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
        findings
    }
}

impl ArchModelChecker for UnreferencedLangChecker {
    fn name(&self) -> &str {
        self.name
    }

    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let resolved: HashSet<&str> = model
            .call_edges
            .iter()
            .filter(|e| e.resolved)
            .map(|e| e.to.as_str())
            .collect();
        let candidates = candidates(model, self.language, |s| {
            !ENTRYPOINT_NAMES.contains(&s.name.as_str()) && !resolved.contains(s.id.as_str())
        });
        if candidates.is_empty() {
            return Vec::new();
        }
        let words = build_word_occurrence_counts(model);
        let mut findings: Vec<ArchFinding> = candidates
            .into_iter()
            .filter(|s| words.get(&s.name).copied().unwrap_or(0) <= 1)
            .map(|s| ArchFinding {
                related_files: Vec::new(),
                file: Some(s.file.clone()),
                line: Some(s.line),
                message: format!(
                    "[{}] private {} `{}` has no resolved caller anywhere in the repo — likely \
                     dead code (Fowler, Remove Dead Code)",
                    self.name,
                    s.kind.function_or_method_word(),
                    s.name
                ),
                severity_override: None,
                operation: None,
            })
            .collect();
        findings.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
        findings
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use crate::test_support::TempRepo;

    fn run(name: &str, files: &[(&str, &str)]) -> Vec<String> {
        let repo = TempRepo::new("delegation-langs", files);
        repo.run_registry_entry(name, &ArchitectureConfig::default())
            .unwrap()
            .into_iter()
            .map(|f| f.message)
            .collect()
    }

    fn fixture(check: &str, lang_dir: &str, file: &str) -> String {
        let path = format!(
            "{}/testdata/language-parity-model/{check}/{lang_dir}/{file}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(path).unwrap()
    }

    const LANGS: [(&str, &str, &str); 3] = [
        ("python", "py", "a.py"),
        ("java", "java", "a.java"),
        ("kotlin", "kt", "a.kt"),
    ];

    #[test]
    fn every_check_should_FireOnItsOwnLanguageFixtureAndOnlyThere() {
        for base in [
            "remove-middle-man",
            "single-call-site-delegation",
            "unreferenced-private-symbol",
        ] {
            for (lang, dir, file) in LANGS {
                let name = format!("{base}-{lang}");
                let src = fixture(&name, dir, file);
                let found = run(&name, &[(file, &src)]);
                assert_eq!(found.len(), 1, "{name}: {found:?}");
                assert!(found[0].starts_with(&format!("[{name}] ")), "{found:?}");
                for (other, ..) in LANGS.iter().filter(|(l, ..)| *l != lang) {
                    let silent = run(&format!("{base}-{other}"), &[(file, &src)]);
                    assert!(silent.is_empty(), "{base}-{other} on {lang}: {silent:?}");
                }
                let base_silent = run(base, &[(file, &src)]);
                assert!(base_silent.is_empty(), "{base} on {lang}: {base_silent:?}");
            }
        }
    }

    const PY_OUTER: &str = "class Inner:\n    def a(self): return 1\n\nclass Outer:\n    def __init__(self):\n        self.inner = Inner()\n    def a(self):\n        return self.inner.a()\n    def b(self):\n        return self.inner.b()\n    def c(self):\n        return self.inner.c()\n";

    #[test]
    fn middle_man_should_IgnoreConstructorsInTheRatio() {
        let found = run("remove-middle-man-python", &[("a.py", PY_OUTER)]);
        assert!(
            found[0].contains("delegates 3/3 methods through field 'inner'"),
            "{found:?}"
        );
        let java = "class Outer {\n  private Inner inner;\n  Outer() { this.inner = new Inner(); }\n  int a() { return this.inner.a(); }\n  int b() { return this.inner.b(); }\n  int c() { return this.inner.c(); }\n}\n";
        let found = run("remove-middle-man-java", &[("Outer.java", java)]);
        assert!(found[0].contains("delegates 3/3 methods"), "{found:?}");
    }

    #[test]
    fn middle_man_should_StaySilent_When_RatioOrShapeDoesNotQualify() {
        let two_of_three = PY_OUTER.replace("        return self.inner.c()", "        return 1");
        assert!(run("remove-middle-man-python", &[("a.py", &two_of_three)]).is_empty());
        let adapter = PY_OUTER.replace("Outer", "OuterAdapter");
        assert!(run("remove-middle-man-python", &[("a.py", &adapter)]).is_empty());
        let two_methods = "class O:\n    def a(self):\n        return self.i.a()\n    def b(self):\n        return self.i.b()\n";
        assert!(run("remove-middle-man-python", &[("a.py", two_methods)]).is_empty());
        let bare = "class Outer {\n  int a() { return inner.a(); }\n  int b() { return inner.b(); }\n  int c() { return inner.c(); }\n}\n";
        assert!(run("remove-middle-man-java", &[("Outer.java", bare)]).is_empty());
        let other = "class Outer {\n  int a() { return other.inner.a(); }\n  int b() { return other.inner.b(); }\n  int c() { return other.inner.c(); }\n}\n";
        assert!(run("remove-middle-man-java", &[("Outer.java", other)]).is_empty());
        let labelled = "class Outer {\n    fun a(): Int { return this@Outer.inner.a() }\n    fun b(): Int { return this@Outer.inner.b() }\n    fun c(): Int { return this@Outer.inner.c() }\n}\n";
        assert!(run("remove-middle-man-kotlin", &[("a.kt", labelled)]).is_empty());
    }

    #[test]
    fn middle_man_should_FindBareFieldReceivers_When_JavaOrKotlinDeclaresTheField() {
        let java = "class Outer {\n  private Inner inner;\n  int a() { return inner.a(); }\n  int b() { return inner.b(); }\n  int c() { return inner.c(); }\n}\n";
        let found = run("remove-middle-man-java", &[("Outer.java", java)]);
        assert!(
            found[0].contains("delegates 3/3 methods through field 'inner'"),
            "{found:?}"
        );
        let kt = "class Outer(private val inner: Inner) {\n    fun a(): Int = inner.a()\n    fun b(): Int = inner.b()\n    fun c(): Int = inner.c()\n}\n";
        let found = run("remove-middle-man-kotlin", &[("a.kt", kt)]);
        assert!(
            found[0].contains("delegates 3/3 methods through field 'inner'"),
            "{found:?}"
        );
        let static_calls = java.replace("private Inner inner;", "");
        assert!(run("remove-middle-man-java", &[("Outer.java", &static_calls)]).is_empty());
    }

    #[test]
    fn middle_man_should_StaySilent_When_ForwardsAreForcedBySupertypeOverrides() {
        let java = "class Outer extends Base {\n  private Inner inner;\n  @Override int a() { return inner.a(); }\n  @Override int b() { return inner.b(); }\n  @Override int c() { return inner.c(); }\n}\n";
        assert!(run("remove-middle-man-java", &[("Outer.java", java)]).is_empty());
        let kt = "class KOuter(private val inner: Inner) : Base() {\n    override fun a(): Int = inner.a()\n    override fun b(): Int = inner.b()\n    override fun c(): Int = inner.c()\n}\n";
        assert!(run("remove-middle-man-kotlin", &[("a.kt", kt)]).is_empty());
        // Two plain forwards among overrides: the overrides leave the ratio, 2 < 3 methods.
        let mixed = kt.replace(
            "override fun c(): Int = inner.c()",
            "fun c(): Int = inner.c()",
        );
        assert!(run("remove-middle-man-kotlin", &[("a.kt", &mixed)]).is_empty());
    }

    #[test]
    fn middle_man_should_IgnorePythonDunderNewInTheRatio() {
        let src = PY_OUTER.replace("__init__", "__new__");
        let found = run("remove-middle-man-python", &[("a.py", &src)]);
        assert!(found[0].contains("delegates 3/3 methods"), "{found:?}");
    }

    #[test]
    fn middle_man_should_StaySilent_When_TypeImplementsADeclaredInterface() {
        let java = "interface Svc { int a(); int b(); int c(); }\nclass Outer implements Svc {\n  private Inner inner;\n  public int a() { return this.inner.a(); }\n  public int b() { return this.inner.b(); }\n  public int c() { return this.inner.c(); }\n}\n";
        assert!(run("remove-middle-man-java", &[("Outer.java", java)]).is_empty());
    }

    const PY_SINGLE: &str = "def target(x):\n    return x + 1\n\ndef _helper(x):\n    return target(x)\n\ndef run():\n    return _helper(1)\n";

    #[test]
    fn single_call_site_should_StaySilent_When_HelperIsNotAPlainPrivateSingleUse() {
        let py = |extra: &str| format!("{PY_SINGLE}{extra}");
        for (why, src) in [
            (
                "two call sites",
                py("def again():\n    return _helper(2)\n"),
            ),
            (
                "used as a value",
                py("def values():\n    return map(_helper, [1])\n"),
            ),
            ("public", PY_SINGLE.replace("_helper", "helper")),
            ("dunder", PY_SINGLE.replace("_helper", "__helper__")),
            (
                "decorated",
                PY_SINGLE.replace("def _helper", "@cache\ndef _helper"),
            ),
            (
                "multi-line decorator",
                PY_SINGLE.replace("def _helper", "@register(\n    name=1,\n)\ndef _helper"),
            ),
            (
                "not a delegation",
                PY_SINGLE.replace("    return target(x)", "    y = target(x)\n    return y"),
            ),
        ] {
            assert!(
                run("single-call-site-delegation-python", &[("a.py", &src)]).is_empty(),
                "{why}"
            );
        }
        // The decorator check stops at a blank line: an unrelated `@` earlier does not veto.
        let apart = PY_SINGLE.replace("def _helper", "@cache\ndef other(): pass\n\ndef _helper");
        assert_eq!(
            run("single-call-site-delegation-python", &[("a.py", &apart)]).len(),
            1
        );
    }

    #[test]
    fn single_call_site_should_RequireAnExplicitPrivateModifier_When_JavaOrKotlin() {
        let java = |mods: &str| {
            format!(
                "class A {{\n  int t(int x) {{ return x; }}\n  {mods} int h(int x) {{ return t(x); }}\n  int run() {{ return h(1); }}\n}}\n"
            )
        };
        assert_eq!(
            run(
                "single-call-site-delegation-java",
                &[("A.java", &java("private"))]
            )
            .len(),
            1
        );
        for mods in [
            "",
            "protected",
            "public",
            "@Deprecated private",
            "private static",
        ] {
            let found = run(
                "single-call-site-delegation-java",
                &[("A.java", &java(mods))],
            );
            assert_eq!(
                found.len(),
                usize::from(mods == "private static"),
                "{mods}: {found:?}"
            );
        }
        let kt = |mods: &str| {
            format!(
                "class A {{\n    fun t(x: Int): Int {{ return x }}\n    {mods} fun h(x: Int): Int {{ return t(x) }}\n    fun run(): Int {{ return h(1) }}\n}}\n"
            )
        };
        assert_eq!(
            run(
                "single-call-site-delegation-kotlin",
                &[("a.kt", &kt("private"))]
            )
            .len(),
            1
        );
        for mods in ["", "internal", "protected", "@JvmStatic private"] {
            assert!(
                run("single-call-site-delegation-kotlin", &[("a.kt", &kt(mods))]).is_empty(),
                "{mods}"
            );
        }
    }

    #[test]
    fn single_call_site_should_StaySilent_When_ANestedFunctionOrLambdaIsTheBody() {
        let py =
            "def _helper(x):\n    return run(lambda: x)\n\ndef run(f):\n    return _helper(1)\n";
        assert!(run("single-call-site-delegation-python", &[("a.py", py)]).is_empty());
        let nested = "class A:\n    def _helper(self, x):\n        def inner():\n            return 1\n        return self.t(x)\n    def t(self, x):\n        return x\n    def run(self):\n        return self._helper(1)\n";
        assert!(run("single-call-site-delegation-python", &[("a.py", nested)]).is_empty());
    }

    #[test]
    fn unreferenced_should_StaySilent_When_AnythingElseMentionsTheName() {
        let py = "def _unused():\n    return 1\n\ndef f():\n    return 2\n";
        assert_eq!(
            run("unreferenced-private-symbol-python", &[("a.py", py)]).len(),
            1
        );
        let cases = [
            ("called", format!("{py}\ndef g():\n    return _unused()\n")),
            ("value use", format!("{py}\nTABLE = [_unused]\n")),
            ("public", py.replace("_unused", "unused")),
            ("dunder", py.replace("_unused", "__unused__")),
            (
                "constructor",
                "class A:\n    def __init__(self):\n        pass\n".to_string(),
            ),
            (
                "decorated",
                py.replace("def _unused", "@fixture\ndef _unused"),
            ),
        ];
        for (why, src) in cases {
            assert!(
                run("unreferenced-private-symbol-python", &[("a.py", &src)]).is_empty(),
                "{why}"
            );
        }
        // A mention in a sibling file of the same directory counts.
        let found = run(
            "unreferenced-private-symbol-python",
            &[("a.py", py), ("b.py", "x = '_unused'\n")],
        );
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn unreferenced_should_SkipMembersTheLanguageOrJvmInvokesImplicitly() {
        let java = "class S implements java.io.Serializable {\n  private void writeObject(java.io.ObjectOutputStream o) { }\n  private void readObject(java.io.ObjectInputStream i) { }\n  private Object readResolve() { return this; }\n  private Object writeReplace() { return this; }\n  private void readObjectNoData() { }\n  public int f() { return 2; }\n}\n";
        let found = run("unreferenced-private-symbol-java", &[("S.java", java)]);
        assert!(found.is_empty(), "{found:?}");
        let kt_ser = "class K : java.io.Serializable {\n    private fun readResolve(): Any = this\n    private fun writeObject(o: java.io.ObjectOutputStream) { }\n    fun f(): Int { return 2 }\n}\n";
        let found = run("unreferenced-private-symbol-kotlin", &[("k.kt", kt_ser)]);
        assert!(found.is_empty(), "{found:?}");
        let kt = "class V {\n    private operator fun plus(o: V): V = o\n    private operator fun invoke() { }\n    fun f(): Int { return 2 }\n}\n";
        let found = run("unreferenced-private-symbol-kotlin", &[("a.kt", kt)]);
        assert!(found.is_empty(), "{found:?}");
        let plain = kt.replace("operator ", "");
        let found = run("unreferenced-private-symbol-kotlin", &[("a.kt", &plain)]);
        assert_eq!(found.len(), 2, "{found:?}");
    }

    #[test]
    fn single_call_site_should_ReadModifiersAcrossHeaderLines() {
        let java = |head: &str| {
            format!(
                "class A {{\n  int t(int x) {{ return x; }}\n  {head}\n  int h(int x) {{ return t(x); }}\n  int run() {{ return h(1); }}\n}}\n"
            )
        };
        let name = "single-call-site-delegation-java";
        assert_eq!(
            run(name, &[("A.java", &java("static\n  private"))]).len(),
            1
        );
        assert!(run(name, &[("A.java", &java("private\n  @Deprecated"))]).is_empty());
    }

    #[test]
    fn unreferenced_should_SkipJavaAndKotlinConstructorsAndNonPrivateMembers() {
        let java =
            |decl: &str| format!("class A {{\n  {decl}\n  public int f() {{ return 2; }}\n}}\n");
        assert_eq!(
            run(
                "unreferenced-private-symbol-java",
                &[("A.java", &java("private int unused() { return 1; }"))]
            )
            .len(),
            1
        );
        for decl in [
            "private A() { }",
            "int unused() { return 1; }",
            "protected int unused() { return 1; }",
            "@Test private void unused() { }",
        ] {
            let found = run(
                "unreferenced-private-symbol-java",
                &[("A.java", &java(decl))],
            );
            assert!(found.is_empty(), "{decl}: {found:?}");
        }
        let kt =
            |decl: &str| format!("class A {{\n    {decl}\n    fun f(): Int {{ return 2 }}\n}}\n");
        assert_eq!(
            run(
                "unreferenced-private-symbol-kotlin",
                &[("a.kt", &kt("private fun unused(): Int { return 1 }"))]
            )
            .len(),
            1
        );
        for decl in [
            "private constructor(x: Int)",
            "private fun main() { }",
            "internal fun unused(): Int { return 1 }",
            "fun unused(): Int { return 1 }",
            "@Test private fun unused() { }",
        ] {
            let found = run("unreferenced-private-symbol-kotlin", &[("a.kt", &kt(decl))]);
            assert!(found.is_empty(), "{decl}: {found:?}");
        }
    }
}
