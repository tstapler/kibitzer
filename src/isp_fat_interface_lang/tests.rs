#![allow(non_snake_case)]

use super::*;
use crate::test_support::TempRepo;

fn findings(name: &str, files: &[(&str, &str)]) -> Vec<ArchFinding> {
    let repo = TempRepo::new("isp-lang", files);
    repo.run_registry_entry(name, &Default::default())
        .expect("checker runs")
}

const TS_IFACE: &str =
    "export interface Big { a(): void; b(): void; c(): void; d(): void; e(): void; f(): void; }\n";

#[test]
fn typescript_should_Flag_When_EveryConsumerUsesASmallSlice() {
    let src = format!(
        "{TS_IFACE}export function u1(x: Big) {{ x.a(); }}\nexport function u2(x: Big) {{ x.b(); }}\nexport function u3(x: Big) {{ x.c(); }}\n"
    );
    let got = findings("isp-fat-interface-typescript", &[("a.ts", &src)]);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].message.starts_with("[isp-fat-interface-typescript]"));
    assert!(got[0].message.contains("declares 6 methods"), "{got:?}");
}

#[test]
fn typescript_should_BeSilent_When_OneConsumerUsesMostOfTheInterface() {
    let src = format!(
        "{TS_IFACE}export function u1(x: Big) {{ x.a(); x.b(); x.c(); x.d(); }}\nexport function u2(x: Big) {{ x.b(); }}\nexport function u3(x: Big) {{ x.c(); }}\n"
    );
    assert!(findings("isp-fat-interface-typescript", &[("a.ts", &src)]).is_empty());
}

#[test]
fn typescript_should_BeSilent_When_FewerThanThreeConsumers() {
    let src = format!(
        "{TS_IFACE}export function u1(x: Big) {{ x.a(); }}\nexport function u2(x: Big) {{ x.b(); }}\n"
    );
    assert!(findings("isp-fat-interface-typescript", &[("a.ts", &src)]).is_empty());
}

#[test]
fn typescript_should_BeSilent_When_InterfaceIsSmall() {
    let src = "export interface S { a(): void; b(): void; c(): void; d(): void; }\n\
               export function u1(x: S) { x.a(); }\nexport function u2(x: S) { x.b(); }\nexport function u3(x: S) { x.c(); }\n";
    assert!(findings("isp-fat-interface-typescript", &[("a.ts", src)]).is_empty());
}

#[test]
fn typescript_should_CountFunctionTypedPropertiesAndSkipPlainOnes() {
    let src = "export interface P { a: () => void; b: () => void; c: () => void; d: () => void; e: number; f: string; g: string; }\n\
               export function u1(x: P) { x.a(); }\nexport function u2(x: P) { x.b(); }\nexport function u3(x: P) { x.c(); }\n";
    // Four function-typed members: below the five-method floor.
    assert!(findings("isp-fat-interface-typescript", &[("a.ts", src)]).is_empty());
    let five = src.replace("e: number;", "e: () => void;");
    assert_eq!(
        findings("isp-fat-interface-typescript", &[("a.ts", &five)]).len(),
        1
    );
}

#[test]
fn typescript_should_KeepClassMethodConsumersAndSeeTsxFiles() {
    let src = format!(
        "{TS_IFACE}export class C {{ m1(x: Big) {{ x.a(); }} m2(x: Big) {{ x.b(); }} m3(x: Big) {{ x.c(); }} }}\n"
    );
    assert_eq!(
        findings("isp-fat-interface-typescript", &[("a.tsx", &src)]).len(),
        1
    );
}

#[test]
fn typescript_should_NotCountThisReceiversOrChainedCalls() {
    let src = format!(
        "{TS_IFACE}export class C {{ big: Big; m1(x: Big) {{ this.big.a(); }} m2(x: Big) {{ x.get().b(); }} m3(x: Big) {{ x.c(); }} }}\n"
    );
    assert!(findings("isp-fat-interface-typescript", &[("a.ts", &src)]).is_empty());
}

#[test]
fn typescript_should_BeSilentForOtherLanguages() {
    let java = "interface Big { void a(); void b(); void c(); void d(); void e(); void f(); }\nclass U { void u1(Big x) { x.a(); } void u2(Big x) { x.b(); } void u3(Big x) { x.c(); } }\n";
    assert!(findings("isp-fat-interface-typescript", &[("a.java", java)]).is_empty());
}

const JAVA_IFACE: &str =
    "interface Big { void a(); void b(); void c(); void d(); void e(); void f(); }\n";

#[test]
fn java_should_Flag_When_EveryConsumerUsesASmallSlice() {
    let src = format!(
        "{JAVA_IFACE}class U {{ void u1(Big x) {{ x.a(); }} void u2(Big x) {{ x.b(); }} void u3(Big x) {{ x.c(); }} }}\n"
    );
    let got = findings("isp-fat-interface-java", &[("a.java", &src)]);
    assert_eq!(got.len(), 1, "{got:?}");
}

#[test]
fn java_should_FlagAnAnnotatedPublicInterface() {
    let src = "@FunctionalInterface\npublic interface Big { void a(); void b(); void c(); void d(); void e(); void f(); }\n\
               class U { void u1(Big x) { x.a(); } void u2(Big x) { x.b(); } void u3(Big x) { x.c(); } }\n";
    assert_eq!(
        findings("isp-fat-interface-java", &[("a.java", src)]).len(),
        1
    );
}

#[test]
fn java_should_CountDefaultMethodsButNotStaticOnes() {
    let base = "interface Big { void a(); void b(); void c(); void d(); static void e() {} static void f() {} }\n\
                class U { void u1(Big x) { x.a(); } void u2(Big x) { x.b(); } void u3(Big x) { x.c(); } }\n";
    assert!(findings("isp-fat-interface-java", &[("a.java", base)]).is_empty());
    let with_default = base.replace("static void e() {}", "default void e() {}");
    assert_eq!(
        findings("isp-fat-interface-java", &[("a.java", &with_default)]).len(),
        1
    );
}

#[test]
fn java_should_BeSilent_When_ConsumerUsesMostOrReceiverIsAField() {
    let heavy = format!(
        "{JAVA_IFACE}class U {{ void u1(Big x) {{ x.a(); x.b(); x.c(); x.d(); }} void u2(Big x) {{ x.b(); }} void u3(Big x) {{ x.c(); }} }}\n"
    );
    assert!(findings("isp-fat-interface-java", &[("a.java", &heavy)]).is_empty());
    let field = format!(
        "{JAVA_IFACE}class U {{ Big f; void u1() {{ f.a(); }} void u2() {{ f.b(); }} void u3() {{ this.f.c(); }} }}\n"
    );
    assert!(findings("isp-fat-interface-java", &[("a.java", &field)]).is_empty());
}

#[test]
fn java_should_ResolveOnlyWithinTheConsumersOwnPackage() {
    let iface = format!("package p;\n{JAVA_IFACE}");
    let same = "package p;\nclass U { void u1(Big x) { x.a(); } void u2(Big x) { x.b(); } void u3(Big x) { x.c(); } }\n";
    let other = same.replace("package p;", "package q;");
    let hit = findings(
        "isp-fat-interface-java",
        &[("p/Big.java", &iface), ("p/U.java", same)],
    );
    assert_eq!(hit.len(), 1, "{hit:?}");
    let miss = findings(
        "isp-fat-interface-java",
        &[("p/Big.java", &iface), ("q/U.java", &other)],
    );
    assert!(miss.is_empty(), "{miss:?}");
}

const KT_IFACE: &str =
    "interface Big {\n fun a()\n fun b()\n fun c()\n fun d()\n fun e()\n fun f()\n}\n";

#[test]
fn kotlin_should_Flag_When_EveryConsumerUsesASmallSlice() {
    let src = format!(
        "{KT_IFACE}fun u1(x: Big) {{ x.a() }}\nfun u2(x: Big) {{ x.b() }}\nfun u3(x: Big?) {{ x?.c() }}\n"
    );
    let got = findings("isp-fat-interface-kotlin", &[("a.kt", &src)]);
    assert_eq!(got.len(), 1, "{got:?}");
}

#[test]
fn kotlin_should_NotTreatAClassAsAnInterface() {
    let src = KT_IFACE
        .replacen("interface", "open class", 1)
        .replace("fun ", "open fun ")
        + "fun u1(x: Big) { x.a() }\nfun u2(x: Big) { x.b() }\nfun u3(x: Big) { x.c() }\n";
    assert!(findings("isp-fat-interface-kotlin", &[("a.kt", &src)]).is_empty());
}

#[test]
fn kotlin_should_BeSilent_When_OneConsumerUsesMost() {
    let src = format!(
        "{KT_IFACE}fun u1(x: Big) {{ x.a(); x.b(); x.c(); x.d() }}\nfun u2(x: Big) {{ x.b() }}\nfun u3(x: Big) {{ x.c() }}\n"
    );
    assert!(findings("isp-fat-interface-kotlin", &[("a.kt", &src)]).is_empty());
}

#[test]
fn nested_closures_should_ContributeToTheirEnclosingConsumer() {
    // The lambdas inside u1 are not consumers of their own: u1 uses four of six.
    let src = format!(
        "{KT_IFACE}fun u1(x: Big) {{ run {{ x.a(); x.b() }}; listOf(1).forEach {{ x.c(); x.d() }} }}\nfun u2(x: Big) {{ x.b() }}\nfun u3(x: Big) {{ x.c() }}\n"
    );
    assert!(findings("isp-fat-interface-kotlin", &[("a.kt", &src)]).is_empty());
}

fn three_ts_consumers() -> &'static str {
    "export function u1(x: Big) { x.a(); }\nexport function u2(x: Big) { x.b(); }\nexport function u3(x: Big) { x.c(); }\n"
}

#[test]
fn typescript_should_BeSilent_When_SameNamedInterfacesShareADirectory() {
    // Neither interface has three consumers on its own; pooled they would.
    let a = "interface Big { a(): void; b(): void; c(): void; d(): void; e(): void; f(): void; }\nexport function u1(x: Big) { x.a(); }\nexport function u2(x: Big) { x.b(); }\n";
    let b = "interface Big { a(): void; b(): void; c(): void; d(): void; e(): void; }\nexport function u3(x: Big) { x.c(); }\n";
    let got = findings("isp-fat-interface-typescript", &[("a.ts", a), ("b.ts", b)]);
    assert!(got.is_empty(), "{got:?}");
}

#[test]
fn typescript_should_StillFlag_When_SameNamedInterfacesLiveInDifferentDirectories() {
    let a = format!("{TS_IFACE}{}", three_ts_consumers());
    let b = "export interface Big { a(): void; }\n";
    let got = findings(
        "isp-fat-interface-typescript",
        &[("p/a.ts", &a), ("q/b.ts", b)],
    );
    assert_eq!(got.len(), 1, "{got:?}");
}

#[test]
fn typescript_should_NotCountAccessorsTowardsTheMethodFloor() {
    let src = format!(
        "export interface Big {{ get a(): number; set a(v: number); b(): void; c(): void; d(): void; e(): void; }}\n{}",
        three_ts_consumers()
    );
    assert!(findings("isp-fat-interface-typescript", &[("a.ts", &src)]).is_empty());
}

#[test]
fn java_should_NotCountPrivateInterfaceMethods() {
    let src = "interface Big { void a(); void b(); void c(); private void d() {} private void e() {} private void f() {} }\n\
               class U { void u1(Big x) { x.a(); } void u2(Big x) { x.b(); } void u3(Big x) { x.c(); } }\n";
    assert!(findings("isp-fat-interface-java", &[("a.java", src)]).is_empty());
}

#[test]
fn kotlin_should_NotCountPrivateInterfaceFunctions() {
    let src = "interface Big {\n fun a()\n fun b()\n fun c()\n private fun d() {}\n private fun e() {}\n private fun f() {}\n}\nfun u1(x: Big) { x.a() }\nfun u2(x: Big) { x.b() }\nfun u3(x: Big) { x.c() }\n";
    assert!(findings("isp-fat-interface-kotlin", &[("a.kt", src)]).is_empty());
}

#[test]
fn each_checker_should_BeSilentForTheOtherLanguagesAndNameItself() {
    let java = format!(
        "{JAVA_IFACE}class U {{ void u1(Big x) {{ x.a(); }} void u2(Big x) {{ x.b(); }} void u3(Big x) {{ x.c(); }} }}\n"
    );
    let kt = format!(
        "{KT_IFACE}fun u1(x: Big) {{ x.a() }}\nfun u2(x: Big) {{ x.b() }}\nfun u3(x: Big) {{ x.c() }}\n"
    );
    assert!(findings("isp-fat-interface-java", &[("a.kt", &kt)]).is_empty());
    assert!(findings("isp-fat-interface-kotlin", &[("a.java", &java)]).is_empty());
    let j = findings("isp-fat-interface-java", &[("a.java", &java)]);
    assert!(
        j[0].message.starts_with("[isp-fat-interface-java]"),
        "{j:?}"
    );
    let k = findings("isp-fat-interface-kotlin", &[("a.kt", &kt)]);
    assert!(
        k[0].message.starts_with("[isp-fat-interface-kotlin]"),
        "{k:?}"
    );
}

#[test]
fn typescript_should_NotCountANamedNestedFunctionAsASecondConsumer() {
    let src = format!(
        "{TS_IFACE}export function u1(x: Big) {{ function inner(y: Big) {{ y.a(); }} x.b(); }}\nexport function u2(x: Big) {{ x.c(); }}\n"
    );
    assert!(findings("isp-fat-interface-typescript", &[("a.ts", &src)]).is_empty());
}

#[test]
fn typescript_should_StillCountASiblingFunctionAfterANestedOne() {
    let src = format!(
        "{TS_IFACE}export function u1(x: Big) {{ function inner(y: Big) {{ y.a(); }} x.b(); }}\nexport function u2(x: Big) {{ x.c(); }}\nexport function u3(x: Big) {{ x.d(); }}\n"
    );
    assert_eq!(
        findings("isp-fat-interface-typescript", &[("a.ts", &src)]).len(),
        1
    );
}

#[test]
fn kotlin_should_NotCountANamedNestedFunctionAsASecondConsumer() {
    let src = format!(
        "{KT_IFACE}fun u1(x: Big) {{ fun inner(y: Big) {{ y.a() }}\n x.b() }}\nfun u2(x: Big) {{ x.c() }}\n"
    );
    assert!(findings("isp-fat-interface-kotlin", &[("a.kt", &src)]).is_empty());
}

#[test]
fn java_should_NotCountALocalClassMethodAsASecondConsumer() {
    let src = format!(
        "{JAVA_IFACE}class U {{ void u1(Big x) {{ class L {{ void m(Big y) {{ y.a(); }} }} x.b(); }} void u2(Big x) {{ x.c(); }} }}\n"
    );
    assert!(findings("isp-fat-interface-java", &[("a.java", &src)]).is_empty());
}

#[test]
fn kotlin_should_IgnoreModifierWordsInsideAnnotationArguments() {
    let src = "interface Big {\n @Suppress(\"is private now\") fun a()\n fun b()\n fun c()\n fun d()\n fun e()\n}\nfun u1(x: Big) { x.a() }\nfun u2(x: Big) { x.b() }\nfun u3(x: Big) { x.c() }\n";
    assert_eq!(
        findings("isp-fat-interface-kotlin", &[("a.kt", src)]).len(),
        1
    );
}

#[test]
fn java_should_IgnoreModifierWordsInsideAnnotationArguments() {
    let src = "interface Big { @SuppressWarnings(\"is static now\") void a(); void b(); void c(); void d(); void e(); }\n\
               class U { void u1(Big x) { x.a(); } void u2(Big x) { x.b(); } void u3(Big x) { x.c(); } }\n";
    assert_eq!(
        findings("isp-fat-interface-java", &[("a.java", src)]).len(),
        1
    );
}

#[test]
fn typescript_should_BeSilent_When_ConsumersUseAQualifiedTypeName() {
    let src = format!(
        "{TS_IFACE}export function u1(x: N.Big) {{ x.a(); }}\nexport function u2(x: N.Big) {{ x.b(); }}\nexport function u3(x: N.Big) {{ x.c(); }}\n"
    );
    assert!(findings("isp-fat-interface-typescript", &[("a.ts", &src)]).is_empty());
}

#[test]
fn visitor_interfaces_and_jvm_vendored_trees_are_skipped_but_plain_ones_are_flagged() {
    let ts = |name: &str| {
        TS_IFACE.replace("Big", name)
            + &format!(
                "export function u1(x: {name}) {{ x.a(); }}\nexport function u2(x: {name}) {{ x.b(); }}\nexport function u3(x: {name}) {{ x.c(); }}\n"
            )
    };
    let count = |file: &str, src: &str, check: &str| findings(check, &[(file, src)]).len();
    assert_eq!(count("a.ts", &ts("Big"), "isp-fat-interface-typescript"), 1);
    assert_eq!(
        count("a.ts", &ts("AstVisitor"), "isp-fat-interface-typescript"),
        0
    );
    assert_eq!(
        count("a.ts", &ts("Visitor"), "isp-fat-interface-typescript"),
        0
    );
    assert_eq!(
        count(
            "a.ts",
            &ts("VisitorFactory"),
            "isp-fat-interface-typescript"
        ),
        1
    );

    let java = |name: &str| {
        let calls: String = ["a", "b", "c"]
            .iter()
            .enumerate()
            .map(|(i, m)| format!("  void u{i}({name} x) {{ x.{m}(); }}\n"))
            .collect();
        format!(
            "interface {name} {{ void a(); void b(); void c(); void d(); void e(); void f(); }}\nclass C {{\n{calls}}}\n"
        )
    };
    let plain = "src/main/java/p/A.java";
    assert_eq!(count(plain, &java("Big"), "isp-fat-interface-java"), 1);
    assert_eq!(
        count(plain, &java("ClassVisitor"), "isp-fat-interface-java"),
        0
    );
    let asm = "spring-core/src/main/java/org/springframework/asm/A.java";
    assert_eq!(count(asm, &java("Big"), "isp-fat-interface-java"), 0);
    let ts_asm = count("asm/a.ts", &ts("Big"), "isp-fat-interface-typescript");
    assert_eq!(ts_asm, 1, "vendored-path skip is JVM only");
}

#[test]
fn kotlin_interfaces_in_an_asm_or_cglib_tree_are_skipped_but_plain_ones_are_flagged() {
    let src = format!(
        "{KT_IFACE}fun u1(x: Big) {{ x.a() }}\nfun u2(x: Big) {{ x.b() }}\nfun u3(x: Big) {{ x.c() }}\n"
    );
    let count = |file: &str| findings("isp-fat-interface-kotlin", &[(file, &src)]).len();
    assert_eq!(count("p/a.kt"), 1);
    assert_eq!(count("c/x/asm/a.kt"), 0);
    assert_eq!(count("c/cglib/core/a.kt"), 0);
    assert_eq!(count("c/asmx/a.kt"), 1);
}

#[test]
fn a_checkout_under_an_asm_directory_keeps_its_java_findings() {
    let java = "interface Big { void a(); void b(); void c(); void d(); void e(); void f(); }\nclass C {\n  void u0(Big x) { x.a(); }\n  void u1(Big x) { x.b(); }\n  void u2(Big x) { x.c(); }\n}\n";
    let outer = TempRepo::new("isp-asm-root", &[("asm/repo/p/A.java", java)]);
    let root = outer.root().join("asm/repo");
    let model = crate::check::build_arch_model_for_check(&root, outer.files(), true).unwrap();
    let checker = crate::check::lookup_any_architecture_checker("isp-fat-interface-java").unwrap();
    let crate::check::AnyArchitectureChecker::Model(c) = checker else {
        panic!("model checker expected")
    };
    assert_eq!(c.check(&model, &Default::default()).len(), 1);
}
