import sys, pathlib
sys.path.insert(0, str(pathlib.Path(__file__).parent))
from pull_up_compile_check import Fx, SIG, STD

FIXTURES = []


def add(*a, **k):
    FIXTURES.append(Fx(*a, **k))


# ---------------------------------------------------------------- A: trait-module scope hazards
RESULT_BODY = 'let r: Result<u8, std::num::ParseIntError> = "1".parse::<u8>();\n        format!("{:?}", r)'
BORROW_BODY = 'let c = std::rc::Rc::new(std::cell::RefCell::new(n));\n        let v = *c.borrow();\n        v.to_string()'
add("A01_borrow", "A", BORROW_BODY, "silent", top="use std::borrow::Borrow;")
add("A02_borrow_glob", "A", BORROW_BODY, "silent", top="use std::borrow::*;")
add("A03_local_to_string", "A", STD, "silent",
    top="pub trait Dbl { fn to_string(&self) -> String; }\nimpl Dbl for u32 { fn to_string(&self) -> String { String::new() } }")
add("A04_type_result", "A", RESULT_BODY, "silent",
    top="pub type Result<T> = std::result::Result<T, std::num::ParseIntError>;")
add("A05_fmt_result", "A", RESULT_BODY, "silent", top="use std::fmt::Result;")
add("A06_io_glob", "A", RESULT_BODY, "silent", top="use std::io::*;")
add("A07_fmt_glob", "A", RESULT_BODY, "silent", top="use std::fmt::*;")
add("A08_opt_glob", "A", 'let o: Option<u8> = Some(1);\n        format!("{:?}", o.is_some())', "silent",
    top="pub enum Opt { None, Some(u8) }\nuse Opt::*;")
add("A09_struct_vec", "A", 'let v: Vec<u8> = Vec::new();\n        v.len().to_string()', "silent", top="pub struct Vec;")
add("A10_fn_drop", "A", 'let s = String::new();\n        drop(s);\n        n.to_string()', "silent", top="pub fn drop() {}")
SWAP = 'let mut x = n;\n        let mut y = 2;\n        {R}::mem::swap(&mut x, &mut y);\n        format!("{x}{y}")'
add("A11_mod_core", "A", SWAP.replace("{R}", "core"), "silent", top="pub mod core {}")
add("A12_mod_alloc", "A", 'let s = alloc::string::String::from("x");\n        format!("{s}{n}")', "silent",
    top="pub mod alloc {}", a="    extern crate alloc;", b="    extern crate alloc;")
add("A13_mod_std", "A", SWAP.replace("{R}", "std"), "silent", top="pub mod std {}")
add("A14_macro_vec", "A", 'let v = vec![1u32, 2];\n        v.len().to_string()', "silent",
    mid="macro_rules! vec { ($($x:tt)*) => { Vec::<u32>::new() }; }", probe=True)
add("A15_macro_format", "A", 'let s = format!("{}", n + 1);\n        s', "silent",
    mid='macro_rules! format { ($($x:tt)*) => { String::from("shadow") }; }', probe=True)
add("A16_type_u8", "A", 'let x: u8 = 200;\n        x.wrapping_add(100).to_string()', "silent",
    top="#[allow(non_camel_case_types)]\npub type u8 = u16;", probe=True)
add("A17_fn_size_of", "A", 'let s = size_of::<u32>();\n        s.to_string()', "silent",
    top="pub fn size_of<T>() -> usize { 99 }", probe=True)
add("A18_macro_vec_before_trait_other", "A", 'let v = vec![1u32, 2];\n        v.len().to_string()', "silent",
    post="macro_rules! vec { ($($x:tt)*) => { Vec::<u32>::new() }; }", probe=True)
add("A19_macro_println_top", "A", 'let s = format!("{}", n + 1);\n        s', "fire",
    top='macro_rules! unrelated { () => { 1 }; }', probe=True)
add("A20_glob_enum_variant_mod", "A", 'let r: Result<u8, std::num::ParseIntError> = "1".parse::<u8>();\n        format!("{:?}", r)',
    "silent", top="pub mod e { pub type Result<T> = std::result::Result<T, ()>; }\nuse e::*;")
# controls: must keep firing
add("Ac01_unrelated_items", "A", STD, "fire", top="use std::collections::HashMap;\npub struct Foo;\npub fn unrelated() {}")
add("Ac02_unrelated_macro_mid", "A", STD, "fire", mid="macro_rules! other { () => { 1 }; }")
add("Ac03_alias_other_name", "A", 'let v: Vec<u8> = Vec::new();\n        v.len().to_string()', "fire", top="pub type Wrapper = Vec<u8>;")
add("Ac04_result_alias_import", "A", RESULT_BODY, "fire", top="use std::fmt::Result as FmtResult;")
add("Ac05_borrow_unused", "A", STD, "fire", top="use std::borrow::Borrow;")
add("Ac06_fmt_glob_unmentioned", "A", STD, "fire", top="use std::fmt::*;")
add("Ac07_trait_import_leaf_unrelated", "A", STD, "fire", top="use std::io::Read;")
add("Ac08_local_trait_other_method", "A", STD, "fire",
    top="pub trait Dbl { fn dbl(&self) -> u32; }\nimpl Dbl for u32 { fn dbl(&self) -> u32 { 1 } }")
add("Ac09_mod_named_other", "A", STD, "fire", top="pub mod util {}")
add("Ac10_same_import_everywhere", "A", 'let r: Result = Ok(());\n        format!("{:?}", r)', "fire", top="use std::fmt::Result;",
    a="    use std::fmt::Result;", b="    use std::fmt::Result;")

# ---------------------------------------------------------------- B: edition-dependent prelude
TRYFROM = "let v = u8::try_from(n);\n        format!(\"{}\", v.is_ok())"
TRYINTO = 'let r: Result<u8, _> = n.try_into();\n        format!("{}", r.is_ok())'
FROMITER = "let s = String::from_iter(vec!['a', 'b']);\n        format!(\"{s}{n}\")"
imp = lambda p: f"    use std::{p.rstrip(';')};"
add("B01_tryfrom_2018", "B", TRYFROM, "silent", edition="2018", a=imp("convert::TryFrom;"), b=imp("convert::TryFrom;"))
add("B02_tryinto_2018", "B", TRYINTO, "silent", edition="2018", a=imp("convert::TryInto;"), b=imp("convert::TryInto;"))
add("B03_fromiter_2018", "B", FROMITER, "silent", edition="2018", a=imp("iter::FromIterator;"), b=imp("iter::FromIterator;"))
add("B04_tryfrom_2021", "B", TRYFROM, "fire", edition="2021")
add("B05_tryfrom_2021_redundant_import", "B", TRYFROM, "fire", edition="2021", a=imp("convert::TryFrom;"), b=imp("convert::TryFrom;"))
add("B06_std_body_2018", "B", STD, "fire?", edition="2018")
add("B07_tryfrom_ws_inherited_2018", "B", TRYFROM, "silent", files={
    "Cargo.toml": '[workspace]\nmembers = ["."]\n\n[workspace.package]\nedition = "2018"\n\n[package]\nname = "app"\nversion = "0.1.0"\nedition.workspace = true\n\n[lib]\npath = "src/lib.rs"\n',
    "src/lib.rs": "pub mod a {\n    use super::Tr;\n    use std::convert::TryFrom;\n    pub struct A;\n    impl Tr for A {\n    @@M@@\n    }\n}\npub mod b {\n    use super::Tr;\n    use std::convert::TryFrom;\n    pub struct B;\n    impl Tr for B {\n    @@M@@\n    }\n}\npub trait Tr {\n    @@TSIG@@@@TB@@\n}\n"})
add("B08_tryfrom_2015", "B", TRYFROM, "silent", edition="", a=imp("convert::TryFrom;"), b=imp("convert::TryFrom;"))
add("B09_tryfrom_2018_trait_imports_too", "B", TRYFROM, "fire", edition="2018", top="use std::convert::TryFrom;",
    a=imp("convert::TryFrom;"), b=imp("convert::TryFrom;"))
add("B10_tryinto_2018_method_only", "B", TRYINTO, "silent", edition="2018", a=imp("convert::TryInto;"), b=imp("convert::TryInto;"))
add("B11_fromiter_2021", "B", FROMITER, "fire", edition="2021")
add("B12_tryfrom_ws_inherited_2021", "B", TRYFROM, "fire", files={
    "Cargo.toml": '[workspace]\nmembers = ["."]\n\n[workspace.package]\nedition = "2021"\n\n[package]\nname = "app"\nversion = "0.1.0"\nedition.workspace = true\n\n[lib]\npath = "src/lib.rs"\n',
    "src/lib.rs": "pub mod a {\n    use super::Tr;\n    pub struct A;\n    impl Tr for A {\n    @@M@@\n    }\n}\npub mod b {\n    use super::Tr;\n    pub struct B;\n    impl Tr for B {\n    @@M@@\n    }\n}\npub trait Tr {\n    @@TSIG@@@@TB@@\n}\n"})
add("B13_tryfrom_2018_no_import_in_impls_but_path", "B", 'let v: Result<u8, _> = std::convert::TryFrom::try_from(n);\n        format!("{}", v.is_ok())', "fire?", edition="2018")

# ---------------------------------------------------------------- C: cross-crate / targets
U32 = "fn run(&self, n: u32) -> u32"


def ws(base_lib, app_lib, base_ed="2021", app_ed="2021", app_extra=None, base_toml_extra=""):
    f = {
        "Cargo.toml": '[workspace]\nmembers = ["base", "app"]\nresolver = "2"\n',
        "base/Cargo.toml": f'[package]\nname = "base"\nversion = "0.1.0"\nedition = "{base_ed}"\n{base_toml_extra}',
        "base/src/lib.rs": base_lib,
        "app/Cargo.toml": f'[package]\nname = "app"\nversion = "0.1.0"\nedition = "{app_ed}"\n\n[dependencies]\nbase = {{ path = "../base" }}\n',
        "app/src/lib.rs": app_lib,
    }
    if app_extra:
        f.update(app_extra)
    return f


APP_MODS = "pub mod a {\n    use base::Tr;\n    pub struct A;\n    impl Tr for A {\n    @@M@@\n    }\n}\npub mod b {\n    use base::Tr;\n    pub struct B;\n    impl Tr for B {\n    @@M@@\n    }\n}\n"
BASE_TR = "pub trait Tr {\n    @@TSIG@@@@TB@@\n}\n"
add("C01_crate_path_util", "C", "let v = crate::util::h(n);\n        v.to_string()", "silent",
    files=ws(BASE_TR, "pub mod util { pub fn h(n: u32) -> u32 { n + 1 } }\n" + APP_MODS))
add("C02_no_std_vec", "C", "let mut v = Vec::new();\n        v.push(n);\n        v.len() as u32", "silent", sig=U32,
    files=ws("#![no_std]\n" + BASE_TR, APP_MODS))
add("C03_no_std_swap", "C", "let mut x = n;\n        let mut y = 2;\n        std::mem::swap(&mut x, &mut y);\n        x + y", "silent", sig=U32,
    files=ws("#![no_std]\n" + BASE_TR, APP_MODS))
add("C04_edition_tryfrom", "C", "let v = u8::try_from(n).unwrap_or(0);\n        v as u32", "silent", sig=U32,
    files=ws(BASE_TR, APP_MODS, base_ed="2018", app_ed="2021"))
add("C05_edition_array_into_iter", "C", "let s: u32 = [1u32, 2].into_iter().map(|x| *x).sum();\n        s + n", "silent", sig=U32,
    files=ws(BASE_TR, APP_MODS, base_ed="2021", app_ed="2018"))
add("C06_forbid_unsafe", "C", "let p = &n as *const u32;\n        unsafe { *p }", "silent", sig=U32,
    files=ws("#![forbid(unsafe_code)]\n" + BASE_TR, APP_MODS))
add("C07_build_rs_env", "C", 'let k = env!("MYVAR").len() as u32;\n        k + n', "silent", sig=U32,
    files=ws(BASE_TR, APP_MODS, app_extra={"app/build.rs": 'fn main() { println!("cargo:rustc-env=MYVAR=1"); }\n'}))
add("C08_bins_own_helper", "C", "let v = crate::helper(n);\n        v.to_string()", "silent", files={
    "Cargo.toml": None,
    "src/lib.rs": "pub trait Tr {\n    @@TSIG@@@@TB@@\n}\n",
    "src/bin/a.rs": "use app::Tr;\nfn helper(n: u32) -> u32 { n + 1 }\npub struct A;\nimpl Tr for A {\n    @@M@@\n}\nfn main() {}\n",
    "src/bin/b.rs": "use app::Tr;\nfn helper(n: u32) -> u32 { n + 2 }\npub struct B;\nimpl Tr for B {\n    @@M@@\n}\nfn main() {}\n"})
add("C09_same_crate_in_workspace", "C", "let v = crate::util::h(n);\n        v.to_string()", "fire",
    files=ws("pub mod util { pub fn h(n: u32) -> u32 { n + 1 } }\npub mod a {\n    use super::Tr;\n    pub struct A;\n    impl Tr for A {\n    @@M@@\n    }\n}\npub mod b {\n    use super::Tr;\n    pub struct B;\n    impl Tr for B {\n    @@M@@\n    }\n}\n" + BASE_TR, "pub fn x() {}\n"))
add("C10_cross_crate_std_only", "C", STD, "silent-ok", files=ws(BASE_TR, APP_MODS))
add("C11_bin_modules_same_target", "C", STD, "fire", files={
    "Cargo.toml": None, "src/lib.rs": "pub fn x() {}\n",
    "src/main.rs": "mod a;\nmod b;\npub trait Tr {\n    @@TSIG@@@@TB@@\n}\nfn main() {}\n",
    "src/a.rs": "use crate::Tr;\npub struct A;\nimpl Tr for A {\n    @@M@@\n}\n",
    "src/b.rs": "use crate::Tr;\npub struct B;\nimpl Tr for B {\n    @@M@@\n}\n"})
add("C12_edition_tryfrom_both_import", "C", "let v = u8::try_from(n);\n        v.is_ok() as u32", "silent", sig=U32,
    files=ws("use std::convert::TryFrom;\n" + BASE_TR, APP_MODS.replace("use base::Tr;", "use base::Tr;\n    use std::convert::TryFrom;"), base_ed="2018", app_ed="2018"))
add("C13_tests_dir_impls", "C", "let v = crate::helper(n);\n        v.to_string()", "silent", files={
    "Cargo.toml": None, "src/lib.rs": "pub trait Tr {\n    @@TSIG@@@@TB@@\n}\n",
    "tests/t1.rs": "use app::Tr;\nfn helper(n: u32) -> u32 { n + 1 }\npub struct A;\nimpl Tr for A {\n    @@M@@\n}\n#[test]\nfn t() {}\n",
    "tests/t2.rs": "use app::Tr;\nfn helper(n: u32) -> u32 { n + 2 }\npub struct B;\nimpl Tr for B {\n    @@M@@\n}\n#[test]\nfn t() {}\n"})

# ---------------------------------------------------------------- D: privacy
DMODS = lambda extra, ty: (
    f"pub mod a {{\n    use super::Tr;\n{extra}\n    pub struct A;\n    pub struct B;\n    impl Tr for A {{\n    @@M@@\n    }}\n    impl Tr for B {{\n    @@M@@\n    }}\n}}\n"
    "pub trait Tr {\n    @@TSIG@@@@TB@@\n}\n")


def d_fx(name, exp, extra, body, sig=SIG, ed="2021", cls="D"):
    add(name, cls, body, exp, sig=sig, edition=ed, files={"Cargo.toml": None, "src/lib.rs": DMODS(extra, None)})


PSIG = "fn run(&self, p: &crate::a::inner::P) -> String"
d_fx("D01_pub_super_field", "silent",
     "    pub mod inner { pub struct P { pub(super) x: u32 } impl P { pub fn new() -> P { P { x: 1 } } } }",
     "let v = p.x + 1;\n        v.to_string()", PSIG)
d_fx("D02_macro_impl_private_method", "silent",
     "    pub struct P;\n    macro_rules! mk { () => { impl P { fn secret(&self) -> u32 { 7 } } }; }\n    mk!();",
     "let v = p.secret() + 1;\n        v.to_string()", "fn run(&self, p: &crate::a::P) -> String")
d_fx("D03_pub_in_method", "silent",
     "    pub struct P;\n    impl P { pub(in crate::a) fn secret(&self) -> u32 { 7 } }",
     "let v = p.secret() + 1;\n        v.to_string()", "fn run(&self, p: &crate::a::P) -> String")
d_fx("D04a_crate_path_private_fn", "silent", "    fn helper(n: u32) -> u32 { n + 1 }",
     "let v = crate::a::helper(n);\n        v.to_string()")
d_fx("D04b_crate_path_pub_in_fn", "silent", "    pub(in crate::a) fn helper(n: u32) -> u32 { n + 1 }",
     "let v = crate::a::helper(n);\n        v.to_string()")
d_fx("D04c_crate_path_pub_super_fn", "silent", "    pub mod u { pub(super) fn helper(n: u32) -> u32 { n + 1 } }",
     "let v = crate::a::u::helper(n);\n        v.to_string()")
d_fx("D04d_crate_path_private_struct", "silent", "    struct Priv;\n    impl Priv { pub fn new() -> u32 { 1 } }",
     "let v = crate::a::Priv::new();\n        (v + n).to_string()")
d_fx("D04e_crate_path_private_mod", "silent", "    mod u { pub fn helper(n: u32) -> u32 { n + 1 } }",
     "let v = crate::a::u::helper(n);\n        v.to_string()")
d_fx("D05_crate_path_pub_fn", "fire", "    pub fn helper(n: u32) -> u32 { n + 1 }",
     "let v = crate::a::helper(n);\n        v.to_string()")
d_fx("D06_crate_path_pub_crate_fn", "fire", "    pub(crate) fn helper(n: u32) -> u32 { n + 1 }",
     "let v = crate::a::helper(n);\n        v.to_string()")
add("D07_crate_path_private_fn_in_trait_module", "D", "let v = crate::helper(n);\n        v.to_string()", "fire",
    top="fn helper(n: u32) -> u32 { n + 1 }")
d_fx("D08_pub_crate_field", "fire",
     "    pub mod inner { pub struct P { pub(crate) x: u32 } impl P { pub fn new() -> P { P { x: 1 } } } }",
     "let v = p.x + 1;\n        v.to_string()", PSIG)
d_fx("D09_private_field_in_impl_module", "silent",
     "    pub struct P { x: u32 }",
     "let v = p.x + 1;\n        v.to_string()", "fn run(&self, p: &crate::a::P) -> String")
add("D10_pub_super_field_trait_in_parent", "D", "let v = p.x + 1;\n        v.to_string()", "fire", sig="fn run(&self, p: &inner::P) -> String", files={
    "Cargo.toml": None,
    "src/lib.rs": "pub mod m {\n    pub mod inner { pub struct P { pub(super) x: u32 } }\n    use inner::P;\n    pub struct A;\n    pub struct B;\n    impl Tr for A {\n    @@M@@\n    }\n    impl Tr for B {\n    @@M@@\n    }\n    pub trait Tr {\n        @@TSIG@@@@TB@@\n    }\n}\n".replace("&inner::P", "&inner::P")})
d_fx("D11_pub_in_field", "silent",
     "    pub mod inner { pub struct P { pub(in crate::a) x: u32 } impl P { pub fn new() -> P { P { x: 1 } } } }",
     "let v = p.x + 1;\n        v.to_string()", PSIG)
d_fx("D12_crate_path_pub_self_fn", "silent", "    pub(self) fn helper(n: u32) -> u32 { n + 1 }",
     "let v = crate::a::helper(n);\n        v.to_string()")
d_fx("D13_private_method_inherent", "silent",
     "    pub struct P;\n    impl P { fn secret(&self) -> u32 { 7 } }",
     "let v = p.secret() + 1;\n        v.to_string()", "fn run(&self, p: &crate::a::P) -> String")
d_fx("D14_pub_method_inherent", "fire",
     "    pub struct P;\n    impl P { pub fn secret(&self) -> u32 { 7 } }",
     "let v = p.secret() + 1;\n        v.to_string()", "fn run(&self, p: &crate::a::P) -> String")

# ---------------------------------------------------------------- E: same text, different target
EXT = lambda n: f"mod inner {{ pub trait Ext {{ fn tw(&self) -> usize; }} impl Ext for Vec<{n}> {{ fn tw(&self) -> usize {{ 16 }} }} }}\n    use inner::Ext;"
add("E01_same_text_inner_ext", "E", 'let v: Vec<u16> = vec![1, 2];\n        v.tw().to_string()', "silent", edition="2018",
    top="pub mod inner { pub trait Ext { fn tw(&self) -> usize; } impl Ext for Vec<u8> { fn tw(&self) -> usize { 8 } } }\nuse inner::Ext;",
    a="    " + EXT("u16"), b="    " + EXT("u16"))
add("E02_reexported_write_vs_type_write", "E", 'let mut v: Vec<u8> = Vec::new();\n        v.write_all(b"x").unwrap();\n        v.len().to_string()', "silent",
    top="pub mod prelude { pub use std::io::Write; }\npub mod other { pub struct Write; }",
    a="    use crate::prelude::Write;", b="    use crate::prelude::Write;")
add("E03_absolute_ext_everywhere", "E", 'let v: Vec<u8> = vec![1, 2];\n        v.tw().to_string()', "fire",
    top="pub mod ext { pub trait Ext { fn tw(&self) -> usize; } impl Ext for Vec<u8> { fn tw(&self) -> usize { 8 } } }\nuse crate::ext::Ext;",
    a="    use crate::ext::Ext;", b="    use crate::ext::Ext;")
add("E04_2015_bare_path_is_root", "E", 'let v: Vec<u8> = vec![1, 2];\n        v.tw().to_string()', "fire", edition="",
    top="pub mod inner { pub trait Ext { fn tw(&self) -> usize; } impl Ext for Vec<u8> { fn tw(&self) -> usize { 8 } } }\nuse inner::Ext;",
    a="    use inner::Ext;", b="    use inner::Ext;")
add("E05_only_impls_import_ext", "E", 'let v: Vec<u8> = vec![1, 2];\n        v.tw().to_string()', "silent",
    top="pub mod ext { pub trait Ext { fn tw(&self) -> usize; } impl Ext for Vec<u8> { fn tw(&self) -> usize { 8 } } }",
    a="    use crate::ext::Ext;", b="    use crate::ext::Ext;")
add("E06_reexport_chain_trait", "E", 'let v: Vec<u8> = vec![1, 2];\n        v.tw().to_string()', "silent",
    top="pub mod ext { pub trait Ext { fn tw(&self) -> usize; } impl Ext for Vec<u8> { fn tw(&self) -> usize { 8 } } }\npub mod pre { pub use crate::ext::Ext; }",
    a="    use crate::pre::Ext;", b="    use crate::pre::Ext;")
add("E07_super_import_differs_by_module", "E", 'let v: Vec<u16> = vec![1, 2];\n        v.tw().to_string()', "silent", edition="2018",
    top="pub mod inner { pub trait Ext { fn tw(&self) -> usize; } impl Ext for Vec<u8> { fn tw(&self) -> usize { 8 } } }\nuse self::inner::Ext;",
    a="    mod inner { pub trait Ext { fn tw(&self) -> usize; } impl Ext for Vec<u16> { fn tw(&self) -> usize { 16 } } }\n    use self::inner::Ext;",
    b="    mod inner { pub trait Ext { fn tw(&self) -> usize; } impl Ext for Vec<u16> { fn tw(&self) -> usize { 16 } } }\n    use self::inner::Ext;")

# ---------------------------------------------------------------- F: macro-expanded items
SHADOW = "macro_rules! shadow { () => { pub type Result<T> = std::result::Result<T, ()>; }; }"
add("F01_macro_type_result_in_impl_mod", "F", 'let r: Result<u8> = Ok(1);\n        format!("{:?}", r)', "silent",
    top=SHADOW, a="    shadow!();", b="    shadow!();")
add("F02_macro_use_write_in_impl_mod", "F", 'let mut v: Vec<u8> = Vec::new();\n        v.write_all(b"x").unwrap();\n        v.len().to_string()', "silent",
    top="macro_rules! imports { () => { use std::io::Write; }; }", a="    imports!();", b="    imports!();")
add("F03_macro_type_result_in_trait_root", "F", RESULT_BODY, "silent", top=SHADOW + "\nshadow!();")
add("F04_thread_local_in_impl_mods", "F", STD, "fire",
    a="    thread_local! { static X: std::cell::Cell<u32> = std::cell::Cell::new(0); }",
    b="    thread_local! { static X: std::cell::Cell<u32> = std::cell::Cell::new(0); }")
add("F05_macro_helper_fn_in_impl_mod", "F", 'let v = helper(n);\n        v.to_string()', "silent",
    top="macro_rules! gen { () => { fn helper(n: u32) -> u32 { n + 1 } }; }", a="    gen!();", b="    gen!();")
add("F06_macro_use_trait_method_in_impl_mod", "F", 'let w = vec![String::new()];\n        w.jn()', "silent",
    top="pub trait Joiner { fn jn(&self) -> String; }\nimpl Joiner for Vec<String> { fn jn(&self) -> String { self.concat() } }\nmacro_rules! imports { () => { use crate::Joiner; }; }",
    a="    imports!();", b="    imports!();")
add("F07_macro_in_root_unrelated_body", "F", STD, "fire", top=SHADOW.replace("shadow", "mk") + "\nmk!();")

# ---------------------------------------------------------------- G: denied warnings
WUSE = 'let mut s = String::new();\n        write!(s, "{}", n).unwrap();\n        s'
ROOTUSE = "pub fn root_user() -> String {\n    use std::fmt::Write;\n    let mut s = String::new();\n    write!(s, \"x\").unwrap();\n    s\n}"
add("G01_deny_unused_imports", "G", WUSE, "silent", head="#![deny(unused_imports)]\n", top="use std::fmt::Write;",
    a="    use std::fmt::Write;", b="    use std::fmt::Write;", post="pub fn r() { let mut s = String::new(); write!(s, \"x\").unwrap(); }")
add("G02_deny_warnings", "G", WUSE, "silent", head="#![deny(warnings)]\n", top="use std::fmt::Write;",
    a="    use std::fmt::Write;", b="    use std::fmt::Write;", post="pub fn r() { let mut s = String::new(); write!(s, \"x\").unwrap(); }")
add("G03_deny_unused_no_relevant_import", "G", STD, "fire", head="#![deny(unused_imports)]\n")
add("G04_warn_unused_imports_ok", "G", WUSE, "fire", head="#![warn(unused_imports)]\n", top="use std::fmt::Write;",
    a="    use std::fmt::Write;", b="    use std::fmt::Write;", post="pub fn r() { let mut s = String::new(); write!(s, \"x\").unwrap(); }")

# ---------------------------------------------------------------- K: known good (must keep firing) and import guards
K = lambda name, body, exp="fire", **kw: add(name, "K", body, exp, **kw)
WRITE_ALL = 'let mut v: Vec<u8> = Vec::new();\n        v.write_all(b"x").unwrap();\n        v.len().to_string()'
K("K01_io_write_both_import", WRITE_ALL, top="use std::io::Write;\npub fn r() { let mut v: Vec<u8> = Vec::new(); v.write_all(b\"x\").unwrap(); }", a="    use std::io::Write;", b="    use std::io::Write;")
K("K02_io_write_impl_only", WRITE_ALL, "silent", a="    use std::io::Write;", b="    use std::io::Write;")
K("K03_super_glob", STD, a="    use super::*;", b="    use super::*;")
K("K04_by_value_self_sized_where", "let v = n + 1;\n        v.to_string()", sig="fn run(self, n: u32) -> String", tsig="fn run(self, n: u32) -> String where Self: Sized")
K("K05_by_value_self_unguarded", "let v = n + 1;\n        v.to_string()", "silent", sig="fn run(self, n: u32) -> String")
K("K06_fn_body_use", 'use std::fmt::Write;\n        let mut s = String::new();\n        write!(s, "{}", n).unwrap();\n        s')
K("K07_const_generic_method", "let a = [n; N];\n        a.len().to_string()", sig="fn run<const N: usize>(&self, n: u32) -> String")
K("K08_dyn_debug", 'let d: &dyn std::fmt::Debug = &n;\n        format!("{:?}", d)')
K("K09_into", 'let s: String = "x".into();\n        format!("{s}{n}")')
K("K10_collect", 'let v: Vec<u32> = (0..n).collect();\n        v.len().to_string()')
K("K11_parse_question", 'let v: u32 = "1".parse()?;\n        Ok(v + n)', sig="fn run(&self, n: u32) -> Result<u32, std::num::ParseIntError>")
K("K12_default", 'let d: u32 = Default::default();\n        (d + n).to_string()')
K("K13_move_closure", 'let f = move |x: u32| x + n;\n        f(1).to_string()')
K("K14_async", 'let v = n + 1;\n        v * 2', sig="async fn run(&self, n: u32) -> u32")
K("K15_gat_unmentioned", 'let v = n + 1;\n        v.to_string()', files={
    "Cargo.toml": None,
    "src/lib.rs": "pub mod a {\n    use super::Tr;\n    pub struct A;\n    impl Tr for A {\n        type Out<'x> = &'x str where Self: 'x;\n    @@M@@\n    }\n}\npub mod b {\n    use super::Tr;\n    pub struct B;\n    impl Tr for B {\n        type Out<'x> = &'x str where Self: 'x;\n    @@M@@\n    }\n}\npub trait Tr {\n    type Out<'x> where Self: 'x;\n    @@TSIG@@@@TB@@\n}\n"})
K("K16_rpitit", 'let m = n + 1;\n        (0..m).map(|x| x * 2)', sig="fn run(&self, n: u32) -> impl Iterator<Item = u32>")
K("K17_unsafe_trait", 'let v = n + 1;\n        v.to_string()', files={
    "Cargo.toml": None,
    "src/lib.rs": "pub mod a {\n    use super::Tr;\n    pub struct A;\n    unsafe impl Tr for A {\n    @@M@@\n    }\n}\npub mod b {\n    use super::Tr;\n    pub struct B;\n    unsafe impl Tr for B {\n    @@M@@\n    }\n}\npub unsafe trait Tr {\n    @@TSIG@@@@TB@@\n}\n"})
K("K18_generic_method", 'let s = t.to_string();\n        format!("{s}{s}")', sig="fn run<T: ToString>(&self, t: T) -> String")
K("K19_iter_sum", 'let t: u32 = (0..n).map(|x| x * 2).sum();\n        t.to_string()')
K("K20_nested_fn_item", 'fn dbl(x: u32) -> u32 { x * 2 }\n        dbl(n).to_string()')
K("K21_for_loop", 'let mut t = 0;\n        for i in 0..n { t += i; }\n        t.to_string()')
K("K22_match", 'match n { 0 => "z".to_string(), _ => n.to_string() }\n        .to_uppercase()')
K("K23_std_path_cmp", 'let m = std::cmp::max(n, 3);\n        m.to_string()')
K("K24_pre_into_iter_prelude_methods", 'let v = vec![1u32, 2, 3];\n        v.iter().map(|x| x + n).count().to_string()')
K("K25_trait_default_other_method_exists", 'let v = n + 1;\n        v.to_string()', "silent",
  top="", mid="", post="")  # placeholder; replaced below
FIXTURES.pop()
K("K25_hashmap_import_unrelated", 'let mut m = std::collections::HashMap::new();\n        m.insert(n, n);\n        m.len().to_string()', a="    use std::collections::HashMap;", b="    use std::collections::HashMap;")
K("K26_str_methods", 'let s = format!("{n}");\n        s.trim().to_uppercase()')
K("K27_option_chain", 'let o = Some(n);\n        o.map(|x| x + 1).unwrap_or(0).to_string()')
K("K28_while_loop", 'let mut i = n;\n        while i > 0 { i -= 1; }\n        i.to_string()')
K("K29_multi_file_mods", STD, files={
    "Cargo.toml": None,
    "src/lib.rs": "mod a;\nmod b;\npub trait Tr {\n    @@TSIG@@@@TB@@\n}\n",
    "src/a.rs": "use crate::Tr;\npub struct A;\nimpl Tr for A {\n    @@M@@\n}\n",
    "src/b.rs": "use crate::Tr;\npub struct B;\nimpl Tr for B {\n    @@M@@\n}\n"})
K("K30_mod_rs_layout", STD, files={
    "Cargo.toml": None,
    "src/lib.rs": "mod a;\nmod b;\npub trait Tr {\n    @@TSIG@@@@TB@@\n}\n",
    "src/a/mod.rs": "use super::Tr;\npub struct A;\nimpl Tr for A {\n    @@M@@\n}\n",
    "src/b/mod.rs": "use super::Tr;\npub struct B;\nimpl Tr for B {\n    @@M@@\n}\n"})
K("K31_trait_in_own_file", STD, files={
    "Cargo.toml": None,
    "src/lib.rs": "mod t;\nmod a;\nmod b;\npub use t::Tr;\n",
    "src/t.rs": "pub trait Tr {\n    @@TSIG@@@@TB@@\n}\n",
    "src/a.rs": "use crate::Tr;\npub struct A;\nimpl Tr for A {\n    @@M@@\n}\n",
    "src/b.rs": "use crate::Tr;\npub struct B;\nimpl Tr for B {\n    @@M@@\n}\n"})
K("K32_io_bufread_impl_only_lines", 'let c = std::io::Cursor::new("a\\nb");\n        c.lines().count().to_string()', "silent", a="    use std::io::BufRead;", b="    use std::io::BufRead;")
K("K33_io_result_import_impl_only", 'let r: Result<u8> = Ok(1);\n        r.map(|x| x.to_string()).unwrap_or_default()', "silent", a="    use std::io::Result;", b="    use std::io::Result;")
K("K34_macro_after_trait_nonstd", 'let v = 1u32;\n        format!("{}", twice!(v))', "silent", files={
    "Cargo.toml": None,
    "src/lib.rs": "pub trait Tr {\n    @@TSIG@@@@TB@@\n}\nmacro_rules! twice { ($e:expr) => { $e * 2 }; }\npub struct A;\npub struct B;\nimpl Tr for A {\n    @@M@@\n}\nimpl Tr for B {\n    @@M@@\n}\n"})
K("K35_same_module_helper", 'let v = helper(n);\n        v.to_string()', files={
    "Cargo.toml": None,
    "src/lib.rs": "fn helper(n: u32) -> u32 { n + 1 }\npub trait Tr {\n    @@TSIG@@@@TB@@\n}\npub struct A;\npub struct B;\nimpl Tr for A {\n    @@M@@\n}\nimpl Tr for B {\n    @@M@@\n}\n"})
K("K36_trait_decl_in_impl_module", 'let v = n + 1;\n        v.scale().to_string()', "silent",
  a="    trait Scale { fn scale(&self) -> u32; }\n    impl Scale for u32 { fn scale(&self) -> u32 { 2 } }",
  b="    trait Scale { fn scale(&self) -> u32; }\n    impl Scale for u32 { fn scale(&self) -> u32 { 2 } }")
K("K37_try_from_2021_u8_path", 'let v = u8::try_from(n).is_ok();\n        v.to_string()')
K("K38_char_from_u32", 'let c = char::from_u32(65 + n % 26).unwrap_or(\'?\');\n        c.to_string()')
K("K39_impl_lifetime_free_body", 'let s: &str = "xy";\n        s.len().to_string()')
K("K40_cfg_feature_additive", STD, top="", a="    #[cfg(feature = \"x\")]\n    pub fn unused_one() {}", b="")
FIXTURES.pop()
# the K40 slot above was a placeholder; real cfg checks live in unit tests
