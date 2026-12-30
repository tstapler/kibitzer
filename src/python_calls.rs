//! Python call edges for the architecture model (T3.3c): resolver B of
//! `project_plans/non-rust-parity-extraction/implementation/spikes/call-edges.md`. A call
//! resolves only through the type or module it names (`f()`, `mod.f()`, `self.m()`, `Type.m()`);
//! anything else, ambiguity included, stays unresolved. Ids are `<dir>::name`, so same-named
//! functions in sibling files share an id, and a `def` nested in a method is indexed like a module one.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use tree_sitter::Node;

use crate::arch_model::{PackageNode, SymbolKind, SymbolNode, TypeRelationEdge};
use crate::symbol_extract::RawCallSite;

/// What a file's import statement bound a local name to. `name` is `Some` for
/// `from module import name`, `None` for `import module`.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportBinding {
    pub level: usize,
    pub module: String,
    pub name: Option<String>,
}

/// Python-only facts a call site carries into resolution.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PythonCallContext {
    /// Nearest lexically enclosing class, the target of `self.m()`.
    pub class: Option<String>,
    /// The import that bound the callee's first segment, for a one- or two-segment callee.
    pub binding: Option<ImportBinding>,
    /// The callee's first segment is rebound inside an enclosing function (parameter, local
    /// assignment, nested `def`), so neither an import nor a module-level name is what it means.
    pub shadowed: bool,
    /// The callee's first segment is `def`ined at module level in this file (not in a function
    /// or class body), so a same-named closure elsewhere in the file is not what it means.
    pub module_def: bool,
}

fn text<'s>(node: Node, source: &'s str) -> &'s str {
    node.utf8_text(source.as_bytes()).unwrap_or_default()
}

/// Imports in one scope: a module root or a function body. A nested function or class body is
/// its own scope and is skipped, so a lazy import binds only the function that makes it. A
/// later binding of the same name wins. Dotted `import a.b` binds only `a`, which the call
/// forms above never name as a module, so it is skipped.
pub(crate) fn import_bindings(scope: Node, source: &str) -> HashMap<String, ImportBinding> {
    let mut out = HashMap::new();
    collect_imports(scope, source, &mut out);
    out
}

/// What one function binds locally: its names and its own imports.
#[derive(Default)]
struct FunctionScope {
    bound: HashSet<String>,
    imports: HashMap<String, ImportBinding>,
}

/// Per-file facts shared by every call site: the module import map, the module-level `def`
/// names and, per function node, its scope (computed once so a call costs a lookup).
pub(crate) struct PythonFileFacts {
    imports: HashMap<String, ImportBinding>,
    module_defs: HashSet<String>,
    scopes: RefCell<HashMap<usize, FunctionScope>>,
}

impl PythonFileFacts {
    pub(crate) fn new(root: Node, source: &str) -> Self {
        let mut module_defs = HashSet::new();
        collect_module_defs(root, source, &mut module_defs);
        Self {
            imports: import_bindings(root, source),
            module_defs,
            scopes: RefCell::default(),
        }
    }
}

fn collect_module_defs(node: Node, source: &str, out: &mut HashSet<String>) {
    match node.kind() {
        "function_definition" => {
            if let Some(n) = node.child_by_field_name("name") {
                out.insert(text(n, source).to_string());
            }
            return;
        }
        "class_definition" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_module_defs(child, source, out);
    }
}

fn collect_imports(node: Node, source: &str, out: &mut HashMap<String, ImportBinding>) {
    match node.kind() {
        "import_statement" => {
            let mut cursor = node.walk();
            for child in node.children_by_field_name("name", &mut cursor) {
                let (name, alias) = split_alias(child, source);
                if let Some(local) = alias.or_else(|| (!name.contains('.')).then_some(name)) {
                    out.insert(
                        local.to_string(),
                        ImportBinding {
                            level: 0,
                            module: name.to_string(),
                            name: None,
                        },
                    );
                }
            }
        }
        "import_from_statement" => {
            let raw = node
                .child_by_field_name("module_name")
                .map_or("", |m| text(m, source));
            let module = raw.trim_start_matches('.');
            let level = raw.len() - module.len();
            let mut cursor = node.walk();
            for child in node.children_by_field_name("name", &mut cursor) {
                let (name, alias) = split_alias(child, source);
                if !name.contains('.') {
                    out.insert(
                        alias.unwrap_or(name).to_string(),
                        ImportBinding {
                            level,
                            module: module.to_string(),
                            name: Some(name.to_string()),
                        },
                    );
                }
            }
        }
        "function_definition" | "class_definition" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_imports(child, source, out);
    }
}

/// `(name, alias)` of a `dotted_name` or `aliased_import` import target.
fn split_alias<'s>(node: Node, source: &'s str) -> (&'s str, Option<&'s str>) {
    if node.kind() == "aliased_import" {
        let name = node
            .child_by_field_name("name")
            .map_or("", |n| text(n, source));
        let alias = node.child_by_field_name("alias").map(|a| text(a, source));
        (name, alias)
    } else {
        (text(node, source), None)
    }
}

/// Callee text of a `call` node: the whitespace-free text of an identifier or attribute
/// callee, `None` for anything else (`f()()`, `a[0]()`).
pub(crate) fn callee_text(call: Node, source: &str) -> Option<String> {
    let function = call.child_by_field_name("function")?;
    if !matches!(function.kind(), "identifier" | "attribute") {
        return None;
    }
    let compact: String = text(function, source)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    (compact.len() <= 200).then_some(compact)
}

pub(crate) fn call_context(
    call: Node,
    source: &str,
    callee: &str,
    facts: &PythonFileFacts,
) -> PythonCallContext {
    let mut class = None;
    let mut cur = call.parent();
    while let Some(n) = cur {
        if n.kind() == "class_definition" {
            class = n
                .child_by_field_name("name")
                .map(|name| text(name, source).to_string());
            break;
        }
        cur = n.parent();
    }
    let head = callee.split('.').next().unwrap_or_default();
    let mut binding = None;
    let mut shadowed = matches!(head, "self" | "cls").then_some(false);
    let mut local_import = false;
    if shadowed.is_none() {
        match innermost_local(call, source, head, &facts.scopes) {
            Local::Rebound => shadowed = Some(true),
            Local::Import(b) => {
                binding = Some(b);
                local_import = true;
            }
            Local::None => {}
        }
    }
    if binding.is_none() && shadowed != Some(true) {
        binding = facts.imports.get(head).cloned();
    }
    PythonCallContext {
        class,
        binding: binding.filter(|_| callee.split('.').count() <= 2),
        shadowed: shadowed == Some(true),
        module_def: !local_import && facts.module_defs.contains(head),
    }
}

enum Local {
    None,
    Rebound,
    Import(ImportBinding),
}

/// How the nearest enclosing function that mentions `name` binds it.
fn innermost_local(
    call: Node,
    source: &str,
    name: &str,
    scopes: &RefCell<HashMap<usize, FunctionScope>>,
) -> Local {
    let mut child = call;
    let mut cur = call.parent();
    while let Some(n) = cur {
        if n.kind() == "lambda" || is_comprehension(n.kind()) {
            let mut bound = HashSet::new();
            expression_scope_bound(n, source, &mut bound);
            if bound.contains(name) {
                return Local::Rebound;
            }
        }
        // A default or annotation runs in the enclosing scope, not the function's own.
        let in_body = n.child_by_field_name("body") == Some(child);
        if n.kind() == "function_definition" && in_body {
            let mut scopes = scopes.borrow_mut();
            let scope = scopes
                .entry(n.id())
                .or_insert_with(|| function_scope(n, source));
            if scope.bound.contains(name) {
                return Local::Rebound;
            }
            if let Some(b) = scope.imports.get(name) {
                return Local::Import(b.clone());
            }
        }
        child = n;
        cur = n.parent();
    }
    Local::None
}

fn is_comprehension(kind: &str) -> bool {
    matches!(
        kind,
        "list_comprehension"
            | "set_comprehension"
            | "dictionary_comprehension"
            | "generator_expression"
    )
}

/// Names a lambda's parameters or a comprehension's `for` targets bind, which also hold at
/// module level where no `function_definition` scope exists.
fn expression_scope_bound(node: Node, source: &str, out: &mut HashSet<String>) {
    if node.kind() == "lambda" {
        collect_params(node.child_by_field_name("parameters"), source, out);
        return;
    }
    let mut cursor = node.walk();
    for clause in node.named_children(&mut cursor) {
        if clause.kind() == "for_in_clause" {
            collect_target(clause.child_by_field_name("left"), source, out);
        }
    }
}

fn collect_params(params: Option<Node>, source: &str, out: &mut HashSet<String>) {
    let Some(params) = params else { return };
    let mut cursor = params.walk();
    for p in params.named_children(&mut cursor) {
        if let Some(id) = first_identifier(p) {
            out.insert(text(id, source).to_string());
        }
    }
}

/// A function's parameters, assignment targets and imports in its own scope.
fn function_scope(function: Node, source: &str) -> FunctionScope {
    let mut out = HashSet::new();
    collect_params(function.child_by_field_name("parameters"), source, &mut out);
    collect_params(
        function.child_by_field_name("type_parameters"),
        source,
        &mut out,
    );
    let mut imports = HashMap::new();
    if let Some(body) = function.child_by_field_name("body") {
        collect_bound(body, source, &mut out);
        collect_imports(body, source, &mut imports);
    }
    FunctionScope {
        bound: out,
        imports,
    }
}

fn first_identifier(node: Node) -> Option<Node> {
    if node.kind() == "identifier" {
        return Some(node);
    }
    node.named_child(0).and_then(first_identifier)
}

/// Collects names bound in this scope; a nested scope contributes only its own name.
fn collect_bound(node: Node, source: &str, out: &mut HashSet<String>) {
    match node.kind() {
        "function_definition" | "class_definition" => {
            if let Some(n) = node.child_by_field_name("name") {
                out.insert(text(n, source).to_string());
            }
            return;
        }
        "lambda" => return,
        "assignment" | "augmented_assignment" | "for_statement" | "for_in_clause" => {
            collect_target(node.child_by_field_name("left"), source, out);
        }
        "named_expression" => collect_target(node.child_by_field_name("name"), source, out),
        "case_clause" => {
            let mut cursor = node.walk();
            for pattern in node.named_children(&mut cursor) {
                if pattern.kind() == "case_pattern" {
                    collect_capture(pattern, source, out);
                }
            }
        }
        "as_pattern" => {
            let mut cursor = node.walk();
            for alias in node.children_by_field_name("alias", &mut cursor) {
                collect_target(Some(alias), source, out);
            }
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_bound(child, source, out);
    }
}

/// Names a `case` pattern captures: bare names, `as` aliases and `*rest`/`**rest`. A class
/// pattern's own class name and a dotted value pattern bind nothing.
fn collect_capture(node: Node, source: &str, out: &mut HashSet<String>) {
    let mut cursor = node.walk();
    let children: Vec<Node> = node.named_children(&mut cursor).collect();
    match node.kind() {
        "dotted_name" if children.len() == 1 => {
            out.insert(text(children[0], source).to_string());
            return;
        }
        "splat_pattern" => {
            if let Some(id) = first_identifier(node) {
                out.insert(text(id, source).to_string());
            }
            return;
        }
        "as_pattern" => {
            if let Some(alias) = children.last().filter(|c| c.kind() == "identifier") {
                out.insert(text(*alias, source).to_string());
            }
        }
        _ => {}
    }
    let skip = usize::from(node.kind() == "class_pattern");
    for child in children.into_iter().skip(skip) {
        collect_capture(child, source, out);
    }
}

/// Names bound by an assignment-style target (`x`, `a, (b, *c)`).
fn collect_target(target: Option<Node>, source: &str, out: &mut HashSet<String>) {
    let Some(target) = target else { return };
    match target.kind() {
        "identifier" => {
            out.insert(text(target, source).to_string());
        }
        "pattern_list"
        | "tuple_pattern"
        | "list_pattern"
        | "list_splat_pattern"
        | "parenthesized_expression"
        | "tuple"
        | "list"
        | "as_pattern_target" => {
            let mut cursor = target.walk();
            for c in target.named_children(&mut cursor) {
                collect_target(Some(c), source, out);
            }
        }
        _ => {}
    }
}

/// `a/b.py` and `a/b/__init__.py` are both module `a/b`.
fn module_path(file: &Path) -> PathBuf {
    if file.file_name().is_some_and(|n| n == "__init__.py") {
        file.parent().map(Path::to_path_buf).unwrap_or_default()
    } else {
        file.with_extension("")
    }
}

fn module_leaf(file: &Path) -> Option<&OsStr> {
    if file.file_name().is_some_and(|n| n == "__init__.py") {
        file.parent()?.file_name()
    } else {
        file.file_stem()
    }
}

fn is_identifier(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with(|c: char| c.is_ascii_digit())
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// `(level, module, importing file)` to the file it names, so each import is resolved once.
type ModuleCache<'a> = HashMap<(usize, String, PathBuf), Option<&'a Path>>;

/// Result of looking a method up a class's base chain.
enum Probe<'a> {
    /// `direct`: the probed class defines the method itself rather than inheriting it.
    Found {
        id: &'a str,
        direct: bool,
    },
    Absent,
    /// An unresolved or ambiguous base precedes any hit and could define the name.
    Unknown,
}

pub(crate) struct PythonResolver<'a> {
    files: BTreeSet<&'a Path>,
    /// Python files by the last component of their module path, so an absolute import scans
    /// only same-named files instead of the whole repo.
    modules_by_leaf: HashMap<&'a OsStr, Vec<&'a Path>>,
    /// A name defined twice (platform or version branches) shares one id, so first wins.
    functions: HashMap<(&'a Path, &'a str), &'a str>,
    methods: HashMap<(&'a Path, &'a str, &'a str), &'a str>,
    classes: HashMap<(&'a Path, &'a str), Vec<&'a SymbolNode>>,
    class_by_id: HashMap<&'a str, &'a SymbolNode>,
    /// Files defining a class of each name, for following a package's re-export.
    class_files: HashMap<&'a str, Vec<&'a Path>>,
    /// Keyed by file as well as id: same-named classes in sibling files share an id.
    bases: HashMap<(&'a Path, &'a str), Vec<Option<&'a str>>>,
    module_cache: RefCell<ModuleCache<'a>>,
}

impl<'a> PythonResolver<'a> {
    pub(crate) fn new(
        packages: &'a BTreeMap<String, PackageNode>,
        type_edges: &'a [TypeRelationEdge],
    ) -> Self {
        let is_py = |p: &Path| p.extension().is_some_and(|e| e == "py");
        let mut files = BTreeSet::new();
        let mut functions = HashMap::new();
        let mut methods = HashMap::new();
        let mut classes: HashMap<(&Path, &str), Vec<&SymbolNode>> = HashMap::new();
        let mut id_count: HashMap<&str, usize> = HashMap::new();
        for pkg in packages.values() {
            files.extend(pkg.files.iter().map(PathBuf::as_path).filter(|p| is_py(p)));
            for sym in pkg.symbols.iter().filter(|s| is_py(&s.file)) {
                let file = sym.file.as_path();
                match (sym.kind, sym.parent.as_deref()) {
                    (SymbolKind::Function, _) => {
                        functions
                            .entry((file, sym.name.as_str()))
                            .or_insert(sym.id.as_str());
                    }
                    (SymbolKind::Method, Some(class)) => {
                        methods
                            .entry((file, class, sym.name.as_str()))
                            .or_insert(sym.id.as_str());
                    }
                    (SymbolKind::Type, _) => {
                        classes
                            .entry((file, sym.name.as_str()))
                            .or_default()
                            .push(sym);
                        *id_count.entry(sym.id.as_str()).or_default() += 1;
                    }
                    _ => {}
                }
            }
        }
        let class_by_id: HashMap<&str, &SymbolNode> = classes
            .values()
            .flatten()
            .filter(|s| id_count.get(s.id.as_str()) == Some(&1))
            .map(|s| (s.id.as_str(), *s))
            .collect();
        let mut class_files: HashMap<&str, Vec<&Path>> = HashMap::new();
        for (file, name) in classes.keys() {
            class_files.entry(name).or_default().push(file);
        }
        let mut bases: HashMap<(&Path, &str), Vec<Option<&str>>> = HashMap::new();
        for edge in type_edges {
            bases
                .entry((edge.file.as_path(), edge.from.as_str()))
                .or_default()
                .push(edge.resolved.then_some(edge.to.as_str()));
        }
        let mut modules_by_leaf: HashMap<&OsStr, Vec<&Path>> = HashMap::new();
        for file in &files {
            if let Some(leaf) = module_leaf(file) {
                modules_by_leaf.entry(leaf).or_default().push(file);
            }
        }
        Self {
            files,
            modules_by_leaf,
            functions,
            methods,
            classes,
            class_by_id,
            class_files,
            bases,
            module_cache: RefCell::default(),
        }
    }

    /// The `SymbolNode::id` a Python call site targets, or `None` when it is unresolved.
    pub(crate) fn resolve(&self, site: &RawCallSite) -> Option<&'a str> {
        let ctx = site.python.as_ref().filter(|c| !c.shadowed)?;
        let segments: Vec<&str> = site.callee_text.split('.').collect();
        if !segments.iter().all(|s| is_identifier(s)) {
            return None;
        }
        let file = site.file.as_path();
        match segments[..] {
            [name] => self.free_call(file, ctx, name),
            [head, name] => self.qualified_call(file, ctx, head, name),
            _ => None,
        }
    }

    fn free_call(&self, file: &Path, ctx: &PythonCallContext, name: &str) -> Option<&'a str> {
        if ctx.module_def {
            // `try: from m import f / except: def f()`: which one runs is not knowable here.
            if ctx.binding.is_some() {
                return None;
            }
            return self.functions.get(&(file, name)).copied();
        }
        let binding = ctx.binding.as_ref()?;
        let target = binding.name.as_deref()?;
        let module = self.module_file(file, binding.level, &binding.module)?;
        self.function(module, target)
    }

    fn qualified_call(
        &self,
        file: &Path,
        ctx: &PythonCallContext,
        head: &str,
        name: &str,
    ) -> Option<&'a str> {
        if matches!(head, "self" | "cls") {
            let class = self.unique_class(file, ctx.class.as_deref()?)?;
            return self.member(class, name);
        }
        let Some(binding) = &ctx.binding else {
            return self.member(self.unique_class(file, head)?, name);
        };
        let Some(imported) = binding.name.as_deref() else {
            let module = self.module_file(file, binding.level, &binding.module)?;
            return self.function(module, name);
        };
        let dotted = if binding.module.is_empty() {
            imported.to_string()
        } else {
            format!("{}.{imported}", binding.module)
        };
        if let Some(module) = self.module_file(file, binding.level, &dotted) {
            return self.function(module, name);
        }
        let module = self.module_file(file, binding.level, &binding.module)?;
        self.member(self.unique_class(module, imported)?, name)
    }

    /// The repo class a base name bound by `from m import Name [as Alias]` refers to. `None`
    /// when the import leaves the repo. When `m` does not define `Name` it is taken to
    /// re-export it if exactly one class of that name sits in its reach: anywhere under a
    /// package directory, or beside a plain module.
    pub(crate) fn imported_class(&self, file: &Path, binding: &ImportBinding) -> Option<&'a str> {
        let module = self.module_file(file, binding.level, &binding.module)?;
        let name = binding.name.as_deref()?;
        if let Some(class) = self.unique_class(module, name) {
            return Some(class.id.as_str());
        }
        let root = module.parent()?;
        let is_package = module.file_name().is_some_and(|n| n == "__init__.py");
        let mut reach = self.class_files.get(name)?.iter().filter(|f| {
            if is_package {
                f.starts_with(root)
            } else {
                f.parent() == Some(root)
            }
        });
        let only = reach.next()?;
        if reach.next().is_some() {
            return None;
        }
        self.unique_class(only, name).map(|class| class.id.as_str())
    }

    /// Whether `file` defines a class called `name`, which may rebind an import of that name.
    pub(crate) fn defines_class(&self, file: &Path, name: &str) -> bool {
        self.classes.contains_key(&(file, name))
    }

    fn function(&self, file: &Path, name: &str) -> Option<&'a str> {
        self.functions.get(&(file, name)).copied()
    }

    fn unique_class(&self, file: &Path, name: &str) -> Option<&'a SymbolNode> {
        match self.classes.get(&(file, name))?.as_slice() {
            [only] => Some(only),
            _ => None,
        }
    }

    fn member(&self, class: &SymbolNode, name: &str) -> Option<&'a str> {
        match self.probe(class, name, &mut Vec::new()) {
            Probe::Found { id, .. } => Some(id),
            Probe::Absent | Probe::Unknown => None,
        }
    }

    /// Not C3: a hit the class inherits is trusted only if no later base could reach a
    /// different definition (diamonds), otherwise the answer is `Unknown`. A base that itself
    /// defines the name wins outright, since a later base cannot be its subclass.
    fn probe(&self, class: &SymbolNode, name: &str, seen: &mut Vec<String>) -> Probe<'a> {
        if let Some(id) = self
            .methods
            .get(&(class.file.as_path(), class.name.as_str(), name))
        {
            return Probe::Found { id, direct: true };
        }
        if seen.contains(&class.id) {
            return Probe::Absent;
        }
        seen.push(class.id.clone());
        let mut inherited: Option<&'a str> = None;
        let key = (class.file.as_path(), class.id.as_str());
        for base in self.bases.get(&key).into_iter().flatten() {
            let Some(base) = base.and_then(|id| self.class_by_id.get(id)) else {
                return Probe::Unknown;
            };
            match (self.probe(base, name, seen), inherited) {
                (Probe::Absent, _) => {}
                (Probe::Unknown, _) => return Probe::Unknown,
                (Probe::Found { id, direct: true }, None) => {
                    return Probe::Found { id, direct: false };
                }
                (Probe::Found { id, .. }, None) => inherited = Some(id),
                (Probe::Found { id, .. }, Some(first)) if id == first => {}
                (Probe::Found { .. }, Some(_)) => return Probe::Unknown,
            }
        }
        inherited.map_or(Probe::Absent, |id| Probe::Found { id, direct: false })
    }

    /// The repo file a `module` (relative to `from` when `level > 0`) names. An absolute
    /// module must match exactly one file; the directory above its first segment must not be a
    /// package and must be the repo root or hold the importer (a script dir or `src/` layout),
    /// so `import json` binds neither to a `json.py` inside a package nor to one in a directory
    /// the importer's `sys.path` never sees.
    fn module_file(&self, from: &Path, level: usize, module: &str) -> Option<&'a Path> {
        let key = (level, module.to_string(), from.to_path_buf());
        if let Some(hit) = self.module_cache.borrow().get(&key) {
            return *hit;
        }
        let found = if level == 0 {
            self.absolute_module(from, module)
        } else {
            self.relative_module(from, level, module)
        };
        self.module_cache.borrow_mut().insert(key, found);
        found
    }

    fn absolute_module(&self, from: &Path, module: &str) -> Option<&'a Path> {
        let wanted = PathBuf::from(module.replace('.', "/"));
        let depth = wanted.components().count();
        let candidates = wanted
            .file_name()
            .and_then(|leaf| self.modules_by_leaf.get(leaf))
            .map_or(&[][..], Vec::as_slice);
        let mut hits = candidates.iter().copied().filter(|file| {
            let path = module_path(file);
            path.ends_with(&wanted)
                && path.ancestors().nth(depth).is_some_and(|root| {
                    (root.as_os_str().is_empty() || from.starts_with(root))
                        && !self.files.contains(root.join("__init__.py").as_path())
                })
        });
        let first = hits.next()?;
        hits.next().is_none().then_some(first)
    }

    fn relative_module(&self, from: &Path, level: usize, module: &str) -> Option<&'a Path> {
        let mut dir = from.parent()?;
        for _ in 1..level {
            dir = dir.parent()?;
        }
        let base = dir.join(module.replace('.', "/"));
        let candidates = if module.is_empty() {
            vec![base.join("__init__.py")]
        } else {
            // CPython's path finder takes a package over a same-named module.
            vec![base.join("__init__.py"), base.with_extension("py")]
        };
        candidates
            .iter()
            .find_map(|c| self.files.get(c.as_path()).copied())
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use crate::arch_model::{ArchModel, PruneConfig, build_model_from_files};
    use crate::test_support::TempRepo;

    const APP: &str = "\
import os
import json
import pkg.util as u
from pkg.util import helper
from pkg import util
from .base import Base, Unknown
from .base import Base as Renamed

def local():
    return 1

class Child(Base):
    def run(self):
        self.step()
        self.shared()
        self.missing()
        helper(1)
        local()
        util.other()
        u.helper(2)
        Child.step(self)
        Renamed.shared(self)
        os.getcwd()
        json.dumps({})
        self.client.send()
        obj.method()
        print(1)

    def step(self):
        def inner():
            self.step()
        inner()

class Weird(Unknown, Base):
    def go(self):
        self.shared()

class Fine(Base, Unknown):
    def go(self):
        self.shared()

class Dup:
    def a(self): return 1
class Dup:
    def b(self): return 2

def uses_dup():
    Dup.a()
";

    fn repo() -> TempRepo {
        TempRepo::new(
            "python-calls",
            &[
                ("pkg/__init__.py", ""),
                (
                    "pkg/util.py",
                    "def helper(x):\n    return x\n\ndef other():\n    return 1\n",
                ),
                ("pkg/json.py", "def dumps(x):\n    return x\n"),
                (
                    "pkg/base.py",
                    "class Base:\n    def shared(self):\n        return 1\n\nclass Unknown(External):\n    pass\n",
                ),
                ("pkg/app.py", APP),
            ],
        )
    }

    fn model_of(repo: &TempRepo) -> ArchModel {
        build_model_from_files(
            repo.root(),
            repo.files(),
            &PruneConfig {
                include_private: true,
            },
        )
        .expect("model builds")
    }

    /// `(caller, callee text or resolved id)` pairs of the edges whose caller matches.
    fn edges_from(model: &ArchModel, caller: &str) -> Vec<(String, bool, String)> {
        model
            .call_edges
            .iter()
            .filter(|e| e.from.ends_with(caller))
            .map(|e| (e.to.clone(), e.resolved, e.line.to_string()))
            .collect()
    }

    fn target(model: &ArchModel, caller: &str, line: usize) -> (String, bool) {
        let edge = model
            .call_edges
            .iter()
            .find(|e| e.from.ends_with(caller) && e.line == line)
            .unwrap_or_else(|| panic!("no edge from {caller} at line {line}"));
        (edge.to.clone(), edge.resolved)
    }

    /// Id of the symbol in the file ending `file` whose id ends `suffix`.
    fn ids(model: &ArchModel, file: &str, suffix: &str) -> String {
        model
            .packages
            .values()
            .flat_map(|p| &p.symbols)
            .find(|s| s.file.ends_with(file) && s.id.ends_with(suffix))
            .map(|s| s.id.clone())
            .unwrap_or_else(|| panic!("no symbol {suffix} in {file}"))
    }

    #[test]
    fn call_edges_should_ResolveByType_When_CallNamesSelfModuleOrClass() {
        let repo = repo();
        let m = model_of(&repo);
        let run = "Child.run";
        let (step, shared) = (
            ids(&m, "app.py", "Child.step"),
            ids(&m, "base.py", "Base.shared"),
        );
        assert_eq!(target(&m, run, 14), (step.clone(), true), "self.step()");
        assert_eq!(
            target(&m, run, 15),
            (shared.clone(), true),
            "inherited self.shared()"
        );
        assert_eq!(
            target(&m, run, 17),
            (ids(&m, "util.py", "::helper"), true),
            "from-imported function"
        );
        assert_eq!(
            target(&m, run, 18),
            (ids(&m, "app.py", "::local"), true),
            "same-file function"
        );
        assert_eq!(
            target(&m, run, 19),
            (ids(&m, "util.py", "::other"), true),
            "from pkg import module"
        );
        assert_eq!(
            target(&m, run, 20),
            (ids(&m, "util.py", "::helper"), true),
            "import as alias"
        );
        assert_eq!(target(&m, run, 21), (step, true), "Type.m() in file");
        assert_eq!(
            target(&m, run, 22),
            (shared, true),
            "imported class under an alias"
        );
    }

    #[test]
    fn call_edges_should_StayUnresolved_When_TargetIsExternalOrNeedsInference() {
        let repo = repo();
        let m = model_of(&repo);
        let run = "Child.run";
        for (line, text) in [
            (16, "self.missing"),
            (23, "os.getcwd"),
            (24, "json.dumps"),
            (25, "self.client.send"),
            (26, "obj.method"),
            (27, "print"),
        ] {
            assert_eq!(
                target(&m, run, line),
                (text.to_string(), false),
                "line {line}"
            );
        }
    }

    #[test]
    fn call_edges_should_NotGuess_When_BaseOrClassIsAmbiguous() {
        let repo = repo();
        let m = model_of(&repo);
        assert_eq!(
            target(&m, "Weird.go", 36),
            ("self.shared".to_string(), false),
            "unresolved base first"
        );
        assert_eq!(
            target(&m, "Fine.go", 40),
            (ids(&m, "base.py", "Base.shared"), true),
            "unresolved base last"
        );
        assert_eq!(
            target(&m, "uses_dup", 48),
            ("Dup.a".to_string(), false),
            "two classes named Dup"
        );
    }

    #[test]
    fn call_edges_should_UseLexicalClass_When_SelfCallIsInANestedFunction() {
        let repo = repo();
        let m = model_of(&repo);
        let from_inner = edges_from(&m, "Child.inner");
        assert_eq!(from_inner.len(), 1, "{from_inner:?}");
        assert_eq!(from_inner[0].0, ids(&m, "app.py", "Child.step"));
    }

    #[test]
    fn call_edges_should_StayInTheirLanguage_When_NameMatchesAGoSymbol() {
        let repo = TempRepo::new(
            "python-calls-xlang",
            &[
                ("a.py", "def f():\n    helper()\n"),
                ("b.go", "package b\n\nfunc helper() {}\n"),
            ],
        );
        let m = model_of(&repo);
        assert_eq!(target(&m, "::f", 2), ("helper".to_string(), false));
    }

    #[test]
    fn module_file_should_RejectPackagedShadow_When_StdlibNameMatchesARepoFile() {
        let repo = repo();
        let m = model_of(&repo);
        let resolver = PythonResolver::new(&m.packages, &m.type_edges);
        let from = *resolver
            .files
            .iter()
            .find(|f| f.ends_with("pkg/app.py"))
            .expect("app.py indexed");
        assert!(resolver.absolute_module(from, "json").is_none());
        assert!(resolver.absolute_module(from, "pkg.util").is_some());
    }

    fn resolved_to(model: &ArchModel, caller: &str, line: usize, file: &str, suffix: &str) {
        assert_eq!(
            target(model, caller, line),
            (ids(model, file, suffix), true),
            "{caller} line {line}"
        );
    }

    #[test]
    fn call_edges_should_ResolveRelativeAndAliasedImports_When_ModuleSitsAboveOrIsAPackage() {
        let repo = TempRepo::new(
            "python-calls-relative",
            &[
                ("pkg/__init__.py", "def boot():\n    return 1\n"),
                (
                    "lib/__init__.py",
                    "class Cfg:\n    def go(self):\n        return 1\n",
                ),
                (
                    "lib.py",
                    "class Cfg:\n    def other(self):\n        return 1\n",
                ),
                ("pkg/util.py", "def helper():\n    return 1\n"),
                (
                    "pkg/sub/deep.py",
                    "from ..util import helper as h\n\ndef up():\n    h()\n",
                ),
                (
                    "lib/app.py",
                    "from . import Cfg\nfrom pkg import boot\n\ndef run():\n    Cfg.go()\n    boot()\n",
                ),
                (
                    "pkg/cyc.py",
                    "class P(Q):\n    def a(self):\n        self.nope()\nclass Q(P):\n    pass\n",
                ),
            ],
        );
        let m = model_of(&repo);
        resolved_to(&m, "::up", 4, "util.py", "::helper");
        resolved_to(&m, "::run", 5, "lib/__init__.py", "Cfg.go");
        resolved_to(&m, "::run", 6, "pkg/__init__.py", "::boot");
        assert_eq!(target(&m, "P.a", 3), ("self.nope".to_string(), false));
    }

    #[test]
    fn call_edges_should_CapCalleeLength_When_NameIsVeryLong() {
        let at_cap = "a".repeat(200);
        let over_cap = "b".repeat(201);
        let src = format!(
            "def {at_cap}():\n    return 1\n\ndef {over_cap}():\n    return 1\n\ndef run():\n    {at_cap}()\n    {over_cap}()\n"
        );
        let repo = TempRepo::new("python-calls-long", &[("long.py", &src)]);
        let m = model_of(&repo);
        let from_run = edges_from(&m, "::run");
        assert_eq!(from_run.len(), 1, "{from_run:?}");
        assert!(from_run[0].1, "the 200-char callee resolves");
    }

    #[test]
    fn call_edges_should_StayUnresolved_When_NameIsRebound() {
        let src = "\
import json
from pkg import util

def plain():
    json.dumps({})

def param(json):
    json.dumps({})

def assigned():
    json = 1
    json.dumps({})

def unpacked():
    a, (json, c) = 1, (2, 3)
    json.dumps({})

def looped():
    for json in []:
        json.dumps({})

def withed():
    with open('f') as json:
        json.dumps({})

def walrus():
    if (json := 1):
        json.dumps({})

def defaulted(x=json):
    json.dumps({})

def typed(json: int = 1):
    json.dumps({})

def starred(*json):
    json.dumps({})

def outer_binds():
    json = 1
    def inner():
        json.dumps({})
    inner()

def inner_binds_only():
    def inner(json):
        json = 2
        return json
    json.dumps({})

def star_assigned():
    first, *json = [1, 2]
    json.dumps({})

def helper():
    return 0

def nested_def_shadow():
    def helper():
        return 1
    helper()

def lambda_scope():
    f = lambda: (json := 1)
    json.dumps({})

def aug_assigned():
    json += 1
    json.dumps({})

def lambda_param():
    return lambda json: json.dumps({})

def comprehension_in_lambda():
    return lambda: [json.dumps(1) for json in []]
";
        let repo = TempRepo::new(
            "python-calls-shadow",
            &[
                ("json.py", "def dumps(x):\n    return x\n"),
                ("app.py", src),
                (
                    "meth.py",
                    "def helper():\n    return 0\n\nclass K:\n    def m(self):\n        def helper():\n            return 2\n        helper()\n",
                ),
            ],
        );
        let m = model_of(&repo);
        let line_of = |needle: &str, nth: usize| {
            src.lines()
                .enumerate()
                .filter(|(_, l)| l.contains(needle))
                .nth(nth)
                .map(|(i, _)| i + 1)
                .expect("line")
        };
        // The nth `json.dumps` call in source order, by caller.
        let dumps = |caller: &str, nth: usize| target(&m, caller, line_of("json.dumps", nth));
        for (caller, nth) in [
            ("::plain", 0),
            ("::defaulted", 7),
            ("::inner_binds_only", 11),
            ("::lambda_scope", 13),
        ] {
            let (to, resolved) = dumps(caller, nth);
            assert!(resolved, "{caller} {to}: not shadowed, stays resolved");
        }
        for (caller, nth) in [
            ("::param", 1),
            ("::assigned", 2),
            ("::unpacked", 3),
            ("::looped", 4),
            ("::withed", 5),
            ("::walrus", 6),
            ("::typed", 8),
            ("::starred", 9),
            ("::star_assigned", 12),
            ("::aug_assigned", 14),
            ("::lambda_param", 15),
            ("::comprehension_in_lambda", 16),
            ("inner", 10),
        ] {
            let (to, resolved) = dumps(caller, nth);
            assert!(!resolved, "{caller}: {to}");
        }
        let (to, resolved) = target(&m, "::nested_def_shadow", line_of("    helper()", 0));
        assert!(!resolved, "nested def shadows the module function: {to}");
        let (to, resolved) = target(&m, "K.m", 8);
        assert!(!resolved, "nested def in a method: {to}");
    }

    #[test]
    fn call_edges_should_ResolveClsCalls_When_CalledInAClassmethod() {
        let repo = TempRepo::new(
            "python-calls-cls",
            &[(
                "k.py",
                "class K:\n    @classmethod\n    def make(cls):\n        cls.build()\n\n    @classmethod\n    def build(cls):\n        return 1\n",
            )],
        );
        let m = model_of(&repo);
        resolved_to(&m, "K.make", 4, "k.py", "K.build");
    }

    #[test]
    fn call_edges_should_StayUnresolved_When_AbsoluteModuleIsAmbiguous() {
        let repo = TempRepo::new(
            "python-calls-ambiguous-module",
            &[
                ("util.py", "def f():\n    return 1\n"),
                ("a/util.py", "def f():\n    return 2\n"),
                ("a/x.py", "from util import f\n\ndef run_a():\n    f()\n"),
                ("b/util/__init__.py", "def g():\n    return 3\n"),
                ("b/util.py", "def g():\n    return 4\n"),
                ("b/y.py", "from util import g\n\ndef run_b():\n    g()\n"),
            ],
        );
        let m = model_of(&repo);
        assert_eq!(target(&m, "::run_a", 4), ("f".to_string(), false));
        assert_eq!(target(&m, "::run_b", 4), ("g".to_string(), false));
    }

    #[test]
    fn call_edges_should_IgnoreWhitespaceInCallee_And_ClassBodyImports() {
        let repo = TempRepo::new(
            "python-calls-spacing",
            &[
                ("pkg/__init__.py", ""),
                ("pkg/util.py", "def helper():\n    return 1\n"),
                (
                    "app.py",
                    "from pkg import util\n\nclass K:\n    from pkg.util import helper\n\ndef spaced():\n    util . helper ()\n\ndef scoped():\n    helper()\n",
                ),
            ],
        );
        let m = model_of(&repo);
        resolved_to(&m, "::spaced", 7, "util.py", "::helper");
        assert_eq!(target(&m, "::scoped", 10), ("helper".to_string(), false));
    }

    /// Line of the first source line containing `needle`.
    fn line_of(src: &str, needle: &str) -> usize {
        src.lines()
            .position(|l| l.contains(needle))
            .map(|i| i + 1)
            .expect("needle in source")
    }

    #[test]
    fn call_edges_should_FollowTheImport_When_BaseNameMatchesARepoClass() {
        let app = "\
from external import Base
from models.base import Base as Mine
from models.base import Renamed

class Bar(Base):
    def g(self):
        self.run()

class Baz(Mine):
    def g(self):
        self.run()

class Qux(Renamed):
    def g(self):
        self.run()
";
        let local = "\
from external import Base

class Base:
    def run(self):
        return 1

class Q(Base):
    def h(self):
        self.run()
";
        let repo = TempRepo::new(
            "python-calls-base-import",
            &[
                (
                    "models/base.py",
                    "class Base:\n    def run(self):\n        return 1\n\nclass Renamed:\n    pass\n",
                ),
                ("other/app.py", app),
                ("loc/shadow.py", local),
            ],
        );
        let m = model_of(&repo);
        let run = (ids(&m, "models/base.py", "Base.run"), true);
        let unresolved = ("self.run".to_string(), false);
        let at = |needle, nth| {
            let first = line_of(app, needle);
            first + nth
        };
        assert_eq!(
            target(&m, "Bar.g", at("class Bar", 2)),
            unresolved,
            "external Base"
        );
        assert_eq!(
            target(&m, "Baz.g", at("class Baz", 2)),
            run,
            "aliased repo Base"
        );
        assert_eq!(
            target(&m, "Qux.g", at("class Qux", 2)),
            unresolved,
            "imported class lacks the method"
        );
        assert_eq!(
            target(&m, "Q.h", line_of(local, "self.run")),
            (ids(&m, "loc/shadow.py", "Base.run"), true),
            "a local class of the same name wins over the import"
        );
    }

    #[test]
    fn call_edges_should_FollowReExport_When_ExactlyOneClassOfThatNameIsInReach() {
        let app = "\
from pkg import Thing, Twin, Gone
from pkg.mod import Sibling, Deep

class A(Thing):
    def g(self):
        self.run()

class B(Twin):
    def g(self):
        self.run()

class C(Gone):
    def g(self):
        self.run()

class D(Sibling):
    def g(self):
        self.run()

class E(Deep):
    def g(self):
        self.run()
";
        let run = "class {}:\n    def run(self):\n        return 1\n";
        let repo = TempRepo::new(
            "python-calls-reexport",
            &[
                ("pkg/__init__.py", "from .impl import Thing\n"),
                ("pkg/impl.py", &run.replace("{}", "Thing")),
                ("pkg/a/twin.py", &run.replace("{}", "Twin")),
                ("pkg/b/twin.py", &run.replace("{}", "Twin")),
                ("pkg/mod.py", "x = 1\n"),
                ("pkg/sibling.py", &run.replace("{}", "Sibling")),
                ("pkg/sub/deep.py", &run.replace("{}", "Deep")),
                ("elsewhere/gone.py", &run.replace("{}", "Gone")),
                ("app.py", app),
            ],
        );
        let m = model_of(&repo);
        let call = |class: &str| line_of(app, &format!("class {class}")) + 2;
        resolved_to(&m, "A.g", call("A"), "impl.py", "Thing.run");
        assert!(!target(&m, "B.g", call("B")).1, "two classes named Twin");
        assert!(!target(&m, "C.g", call("C")).1, "Gone lives outside pkg");
        resolved_to(&m, "D.g", call("D"), "sibling.py", "Sibling.run");
        assert!(
            !target(&m, "E.g", call("E")).1,
            "a module reaches only its siblings"
        );
    }

    #[test]
    fn call_edges_should_PreferThePackage_When_ModuleAndPackageShareAName() {
        let repo = TempRepo::new(
            "python-calls-pkg-vs-module",
            &[
                ("pkg/__init__.py", ""),
                ("pkg/x.py", "def f():\n    return 1\n"),
                ("pkg/x/__init__.py", "def f():\n    return 2\n"),
                ("pkg/app.py", "from .x import f\n\ndef run():\n    f()\n"),
            ],
        );
        let m = model_of(&repo);
        resolved_to(&m, "::run", 4, "x/__init__.py", "::f");
    }

    #[test]
    fn call_edges_should_ResolveImportedFunction_When_AMethodHasTheSameName() {
        let repo = TempRepo::new(
            "python-calls-method-name",
            &[
                ("util.py", "def helper():\n    return 1\n"),
                (
                    "app.py",
                    "from util import helper\n\nclass K:\n    def helper(self):\n        return 2\n\ndef run():\n    helper()\n",
                ),
            ],
        );
        let m = model_of(&repo);
        resolved_to(&m, "::run", 8, "util.py", "::helper");
    }

    #[test]
    fn call_edges_should_StayUnresolved_When_TwoFilesShareAClassId() {
        let repo = TempRepo::new(
            "python-calls-same-class-id",
            &[
                (
                    "pkg/a.py",
                    "class Config:\n    def m(self):\n        return 1\n",
                ),
                (
                    "pkg/b.py",
                    "class Config:\n    def n(self):\n        return 2\n",
                ),
                (
                    "pkg/c.py",
                    "from .a import Config\n\nclass Sub(Config):\n    def g(self):\n        self.m()\n        self.n()\n",
                ),
            ],
        );
        let m = model_of(&repo);
        for line in [5, 6] {
            assert!(!target(&m, "Sub.g", line).1, "line {line}");
        }
    }

    #[test]
    fn call_edges_should_UseNearestClass_When_ClassesAreNested() {
        let repo = TempRepo::new(
            "python-calls-nested-class",
            &[(
                "n.py",
                "class Outer:\n    def out(self):\n        return 1\n\n    class Inner:\n        def a(self):\n            self.b()\n            self.out()\n\n        def b(self):\n            return 2\n",
            )],
        );
        let m = model_of(&repo);
        resolved_to(&m, "Inner.a", 7, "n.py", "Inner.b");
        assert!(
            !target(&m, "Inner.a", 8).1,
            "Outer.out is not an Inner method"
        );
    }

    #[test]
    fn call_edges_should_StayUnresolved_When_AnyComprehensionKindRebindsTheName() {
        // Inside a lambda: a plain function body already counts every `for` target as bound.
        let src = "\
import json

def plain():
    return lambda: json.dumps(1)

def in_set():
    return lambda: {json.dumps(1) for json in []}

def in_dict():
    return lambda: {k: json.dumps(1) for json in []}

def in_generator():
    return lambda: sum(json.dumps(1) for json in [])

def in_list():
    return lambda: [json.dumps(1) for json in []]
";
        let repo = TempRepo::new(
            "python-calls-comprehensions",
            &[
                ("json.py", "def dumps(x):\n    return x\n"),
                ("app.py", src),
            ],
        );
        let m = model_of(&repo);
        // `sum(...)` shares the line, so pick the `json.dumps` edge itself.
        let dumps_resolved = |caller: &str| {
            m.call_edges
                .iter()
                .find(|e| {
                    e.from.ends_with(caller) && (e.to == "json.dumps" || e.to.ends_with("::dumps"))
                })
                .unwrap_or_else(|| panic!("no dumps edge from {caller}"))
                .resolved
        };
        assert!(dumps_resolved("::plain"), "an unbound name stays resolved");
        for caller in ["::in_set", "::in_dict", "::in_generator", "::in_list"] {
            assert!(!dumps_resolved(caller), "{caller}");
        }
    }

    #[test]
    fn call_edges_should_Resolve_When_FunctionIsDefinedInTwoBranches() {
        let repo = TempRepo::new(
            "python-calls-dupfn",
            &[(
                "a.py",
                "import os\n\nif os.name == 'nt':\n    def f():\n        return 1\nelse:\n    def f():\n        return 2\n\ndef run():\n    f()\n",
            )],
        );
        let m = model_of(&repo);
        resolved_to(&m, "::run", 11, "a.py", "::f");
    }

    /// Go-shaped positives for every call-graph consumer, in Python. The model must hold
    /// resolved Python edges (so the silence is not an empty-input artifact) and none of the
    /// consumers may report anything for a `.py` file until T3.6 lifts the exclusion.
    #[test]
    fn call_graph_consumers_should_StaySilent_When_RepoIsPython() {
        let repo = TempRepo::new(
            "python-calls-silent",
            &[
                ("__init__.py", ""),
                (
                    "inner.py",
                    "class Inner:\n    def a(self): return 1\n    def b(self): return 2\n    def c(self): return 3\n",
                ),
                (
                    "outer.py",
                    "from inner import Inner\n\nclass Outer:\n    def __init__(self):\n        self.inner = Inner()\n    def a(self):\n        return self.inner.a()\n    def b(self):\n        return self.inner.b()\n    def c(self):\n        return self.inner.c()\n\ndef _unused():\n    return 1\n\ndef _once():\n    return 2\n\ndef caller():\n    return _once()\n\nclass Base:\n    def k(self):\n        return 1\n\nclass Sub(Base):\n    def k(self):\n        return 2\n",
                ),
            ],
        );
        let model = model_of(&repo);
        assert!(
            model
                .call_edges
                .iter()
                .any(|e| e.resolved && e.to.ends_with("::_once")),
            "{:?}",
            model.call_edges
        );
        let defaults = crate::config::default_checks();
        for name in [
            "remove-middle-man",
            "single-call-site-delegation",
            "unreferenced-private-symbol",
            "push-down-method",
            "remove-subclass",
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
            assert!(kept.is_empty(), "{name} fired on Python: {kept:?}");
        }
    }

    #[test]
    fn call_edges_should_NotGuess_When_DiamondCouldReachADifferentDefinition() {
        let src = "\
class D:
    def m(self): return 0
class B(D):
    pass
class C(D):
    def m(self): return 1
class A(B, C):
    def go(self):
        self.m()
class E(D):
    pass
class F(D):
    pass
class G(E, F):
    def go(self):
        self.m()
class H:
    def m(self): return 2
class I(H):
    pass
class J(D):
    def m(self): return 3
class K(I, J):
    def go(self):
        self.m()
class L(H, J):
    def go(self):
        self.m()
";
        let repo = TempRepo::new("python-calls-diamond", &[("mro.py", src)]);
        let m = model_of(&repo);
        let line = |caller: &str| {
            m.call_edges
                .iter()
                .find(|e| e.from.ends_with(caller))
                .map(|e| (e.to.clone(), e.resolved))
                .unwrap_or_else(|| panic!("no edge from {caller}"))
        };
        assert_eq!(
            line("A.go"),
            ("self.m".to_string(), false),
            "C.m overrides D.m"
        );
        assert_eq!(
            line("G.go"),
            (ids(&m, "mro.py", "D.m"), true),
            "diamond with one definition"
        );
        assert_eq!(
            line("K.go"),
            ("self.m".to_string(), false),
            "inherited from I, defined in J"
        );
        assert_eq!(
            line("L.go"),
            (ids(&m, "mro.py", "H.m"), true),
            "the first base defines it itself"
        );
    }

    #[test]
    fn call_edges_should_PreferTheImport_When_ClosureOfTheSameNameLivesInAnotherFunction() {
        let repo = TempRepo::new(
            "python-calls-closure",
            &[
                ("y/__init__.py", ""),
                ("y/o.py", "def helper():\n    return 1\n"),
                (
                    "x/n.py",
                    "from y.o import helper\n\ndef outer():\n    def helper():\n        return 2\n    return helper()\n\ndef user():\n    helper()\n",
                ),
            ],
        );
        let m = model_of(&repo);
        resolved_to(&m, "x::user", 9, "o.py", "::helper");
        assert!(
            !target(&m, "x::outer", 6).1,
            "the closure shadows inside outer"
        );
    }

    #[test]
    fn call_edges_should_BindStdlibName_Only_When_ImporterSeesTheDirectory() {
        let repo = TempRepo::new(
            "python-calls-namespace",
            &[
                ("scripts/json.py", "def dumps(x):\n    return x\n"),
                (
                    "scripts/run.py",
                    "import json\n\ndef a():\n    json.dumps(1)\n",
                ),
                (
                    "other/app.py",
                    "import json\n\ndef b():\n    json.dumps(1)\n",
                ),
            ],
        );
        let m = model_of(&repo);
        assert!(target(&m, "scripts::a", 4).1, "script dir is on sys.path");
        assert_eq!(
            target(&m, "other::b", 4),
            ("json.dumps".to_string(), false),
            "stdlib json, not a namespace-dir file"
        );
    }

    #[test]
    fn call_edges_should_ScopeImports_When_ImportIsLazyOrConditional() {
        let repo = TempRepo::new(
            "python-calls-lazy",
            &[
                (
                    "other.py",
                    "def thing():\n    return 1\n\ndef helper():\n    return 2\n",
                ),
                (
                    "lazy.py",
                    "def lazy_a():\n    from other import thing\n    thing()\n\ndef lazy_b():\n    thing()\n",
                ),
                (
                    "cond.py",
                    "try:\n    from other import helper\nexcept ImportError:\n    def helper():\n        return 3\n\ndef g():\n    helper()\n",
                ),
                (
                    "shadow.py",
                    "from other import thing\n\ndef thing():\n    return 4\n\ndef h():\n    from other import thing\n    thing()\n",
                ),
            ],
        );
        let m = model_of(&repo);
        resolved_to(&m, "::lazy_a", 3, "other.py", "::thing");
        assert_eq!(target(&m, "::lazy_b", 6), ("thing".to_string(), false));
        assert_eq!(target(&m, "::g", 8), ("helper".to_string(), false));
        resolved_to(&m, "::h", 8, "other.py", "::thing");
    }

    #[test]
    fn python_call_edge_should_BeHeuristicAndInternal_When_Resolved() {
        let repo = TempRepo::new(
            "python-calls-edge",
            &[("a.py", "def f():\n    return 1\n\ndef g():\n    f()\n")],
        );
        let m = model_of(&repo);
        let edge = m
            .call_edges
            .iter()
            .find(|e| e.from.ends_with("::g"))
            .unwrap();
        assert!(edge.resolved);
        assert_eq!(edge.source, crate::arch_model::EdgeSource::Heuristic);
        assert!(!edge.external);
    }

    #[test]
    fn call_edges_should_UseOwnBases_When_SiblingClassesShareAnIdAndAName() {
        let handle = |base: &str| {
            format!(
                "from .base import {base}\n\nclass Command({base}):\n    def handle(self):\n        self.run()\n"
            )
        };
        let repo = TempRepo::new(
            "python-calls-shared-id-bases",
            &[
                ("cmds/__init__.py", ""),
                (
                    "cmds/base.py",
                    "class BaseA:\n    def run(self):\n        return 1\n\nclass BaseB:\n    def run(self):\n        return 2\n",
                ),
                ("cmds/a.py", &handle("BaseA")),
                ("cmds/b.py", &handle("BaseB")),
            ],
        );
        let m = model_of(&repo);
        let on = |file: &str| {
            let e = m
                .call_edges
                .iter()
                .find(|e| e.file.ends_with(file) && e.line == 5)
                .expect("edge");
            (e.to.clone(), e.resolved)
        };
        let (a, b) = (on("a.py"), on("b.py"));
        assert_eq!(a, (ids(&m, "base.py", "BaseA.run"), true));
        assert_eq!(b, (ids(&m, "base.py", "BaseB.run"), true));
    }

    #[test]
    fn call_edges_should_StayResolved_When_GoCallerSitsNextToAPythonCallSite() {
        let repo = TempRepo::new(
            "python-calls-go-neighbour",
            &[
                (
                    "a.go",
                    "package a\n\nfunc Run() int {\n\treturn helper()\n}\n\nfunc helper() int { return 1 }\n",
                ),
                ("b.py", "def f():\n    return g()\n"),
            ],
        );
        let m = model_of(&repo);
        let (to, resolved) = target(&m, "::Run", 4);
        assert!(resolved, "Go call lost its edge: {to}");
        assert!(to.ends_with("::helper"), "{to}");
    }

    #[test]
    fn call_edges_should_StayUnresolved_When_AnyOtherBindingFormRebindsTheName() {
        let src = "\
import json

def with_tuple():
    with open('f') as (a, json):
        json.dumps(1)

def with_list():
    with open('f') as [a, json]:
        json.dumps(2)

def match_capture(x):
    match x:
        case json:
            json.dumps(3)

def match_as(x):
    match x:
        case [1, 2] as json:
            json.dumps(4)

def match_seq(x):
    match x:
        case [a, json]:
            json.dumps(5)

def match_class_kw(x):
    match x:
        case P(k=json):
            json.dumps(6)

def match_rest(x):
    match x:
        case [1, *json]:
            json.dumps(7)

def match_map_rest(x):
    match x:
        case {**json}:
            json.dumps(8)

def type_param[json](x):
    json.dumps(9)

def match_value(x):
    match x:
        case json.FOO:
            json.dumps(10)

def match_class_name(x):
    match x:
        case json():
            json.dumps(11)

def for_tuple_paren():
    for (json) in []:
        json.dumps(12)

def for_list():
    for [a, json] in []:
        json.dumps(13)

def with_paren():
    with open('f') as (json):
        json.dumps(14)
";
        let repo = TempRepo::new(
            "python-calls-shadow-forms",
            &[
                ("json.py", "def dumps(x):\n    return x\n"),
                ("app.py", src),
            ],
        );
        let m = model_of(&repo);
        let call = |n: usize| {
            let needle = format!("json.dumps({n})");
            let line = src.lines().position(|l| l.contains(&needle)).expect("call") + 1;
            let edge = m
                .call_edges
                .iter()
                .find(|e| e.file.ends_with("app.py") && e.line == line)
                .expect("edge");
            edge.resolved
        };
        // 10 and 11 only read `json` (a dotted value pattern, a class pattern's class).
        for n in [1, 2, 3, 4, 5, 6, 7, 8, 9, 12, 13, 14] {
            assert!(!call(n), "json.dumps({n}) is rebound");
        }
        for n in [10, 11] {
            assert!(call(n), "json.dumps({n}) is not rebound");
        }
    }

    #[test]
    fn call_edges_should_ResolveDefaultArgument_When_ParameterReusesTheImportedName() {
        let repo = TempRepo::new(
            "python-calls-default-arg",
            &[
                ("util.py", "def helper():\n    return 1\n"),
                (
                    "app.py",
                    "from util import helper as h\n\ndef f(h=h()):\n    return h\n",
                ),
            ],
        );
        let m = model_of(&repo);
        resolved_to(&m, "::f", 3, "util.py", "::helper");
    }

    #[test]
    fn call_edges_should_ResolveDirectly_When_PackageAndSubmoduleDefineTheSameClass() {
        let class = |n: u8| format!("class Base:\n    def run(self):\n        return {n}\n");
        let repo = TempRepo::new(
            "python-calls-direct-class",
            &[
                ("p/__init__.py", &class(1)),
                ("p/sub/x.py", &class(2)),
                (
                    "p/app.py",
                    "from . import Base\n\nclass K(Base):\n    def g(self):\n        self.run()\n",
                ),
            ],
        );
        let m = model_of(&repo);
        let (to, resolved) = target(&m, "K.g", 5);
        assert!(resolved, "{to}");
        assert_eq!(to, ids(&m, "p/__init__.py", "Base.run"));
    }
}
