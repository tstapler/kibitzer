//! Language-neutral engine for Fowler's Split Loop checks. A `SplitLoopSpec` supplies the
//! grammar-specific parts (loop shapes, header variables, the statement walker); this module
//! owns accumulator grouping, guard/branch bookkeeping and the finding format.

use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::Node;

use crate::checker::Finding;
use crate::union_find;

/// The recursive walkers would overflow the stack on pathologically nested input.
pub(crate) const MAX_TREE_DEPTH: usize = 256;
/// Bounds the quadratic `accounted` scan; larger loops are skipped, not flagged.
const MAX_LOOP_BODY_NODES: usize = 5000;

pub(crate) const TUPLE_PREFIX: &str = "#tuple@";

/// Grammar-specific hooks for one language.
pub(crate) trait SplitLoopSpec {
    /// Check name, used in finding messages.
    fn name(&self) -> &'static str;
    fn is_loop(&self, node: Node) -> bool;
    /// The loop's body node. Grammars without a `body` field (Kotlin) override this.
    fn loop_body<'a>(&self, loop_node: Node<'a>) -> Option<Node<'a>> {
        loop_node.child_by_field_name("body")
    }
    /// Go selector fields (`item.sum`) are `field_identifier`s and must not count, or a field
    /// named like an accumulator would link or suppress it.
    fn is_identifier(&self, node: Node) -> bool;
    /// Reads a grammar hides inside a leaf (Kotlin's `"$name"` template text), as
    /// `(name, start_byte)`.
    fn hidden_identifiers(&self, _node: Node, _src: &[u8], _out: &mut Vec<(String, usize)>) {}
    /// Variables introduced or steered by the loop header.
    fn header_variables(&self, for_node: Node, src: &[u8]) -> BTreeSet<String>;
    /// Walks one loop-body node, recording updates into `scan` (see `scan_children`,
    /// `scan_guarded`, `commit_update`).
    fn scan_statements(&self, node: Node, src: &[u8], guards: &mut Vec<Guard>, scan: &mut BodyScan);
    /// Which arm of a branching `parent` the `child` is, so exclusive arms can be told apart.
    fn arm_index(&self, parent: Node, child: Node, index: usize) -> Option<usize>;
    /// Loops the spec still wants scanned but not reported (Rust test code).
    fn is_reportable(&self, _loop_node: Node, _src: &[u8]) -> bool {
        true
    }
    /// When true, every accumulator fed by any per-iteration input forms one group; when false
    /// (Go) only accumulators sharing an input do.
    fn links_all_item_fed(&self) -> bool {
        false
    }
}

/// True when `root`'s subtree is deeper than `limit`. Iterative, so safe on any input.
pub(crate) fn exceeds_depth(root: Node, limit: usize) -> bool {
    let mut cursor = root.walk();
    let mut depth = 0usize;
    loop {
        if cursor.goto_first_child() {
            depth += 1;
            if depth > limit {
                return true;
            }
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return false;
            }
            depth -= 1;
        }
    }
}

/// True when `root`'s subtree has more than `limit` nodes. Iterative.
fn exceeds_node_count(root: Node, limit: usize) -> bool {
    let mut cursor = root.walk();
    let mut count = 1usize;
    loop {
        if cursor.goto_first_child() {
            count += 1;
        } else {
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    return false;
                }
            }
            count += 1;
        }
        if count > limit {
            return true;
        }
    }
}

/// Every flagged loop under `node`, in source order.
pub(crate) fn visit<S: SplitLoopSpec>(spec: &S, node: Node, src: &[u8], out: &mut Vec<Finding>) {
    if spec.is_loop(node)
        && spec.is_reportable(node, src)
        && let Some(names) = independent_accumulators(spec, node, src)
    {
        out.push(Finding {
            line: node.start_position().row + 1,
            message: format!(
                "[{}] loop advances independent accumulators ({}) — \
                 Fowler's Split Loop: consider one loop per accumulator group",
                spec.name(),
                names.join(", ")
            ),
        });
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        visit(spec, child, src, out);
    }
}

/// One accumulator update: the accumulator name and the identifiers its update depends on.
struct Update {
    name: String,
    deps: BTreeSet<String>,
    /// `(branching node id, branch index)` for each enclosing `if`/`switch` arm.
    branches: Vec<(usize, usize)>,
    /// `x++` / `x += 1`: a tally that rides along with some other loop job (sum+count).
    counter: bool,
}

/// An enclosing `if`/`switch` guard: the identifiers it mentions and where they sit.
#[derive(Default)]
pub(crate) struct Guard {
    pub(crate) idents: BTreeSet<String>,
    pub(crate) spans: Vec<(usize, usize)>,
    pub(crate) branch: Option<(usize, usize)>,
}

#[derive(Default)]
pub(crate) struct BodyScan {
    updates: Vec<Update>,
    /// Per-iteration locals (`:=`/`var` in the body) → identifiers of their definitions.
    pub(crate) locals: BTreeMap<String, BTreeSet<String>>,
    /// Byte spans of statements/guards whose identifier occurrences are accounted for.
    pub(crate) accounted: Vec<(usize, usize)>,
    /// Plain `=` to a name, remembered to treat it as a local-style derived value.
    pub(crate) plain_assigns: BTreeMap<String, BTreeSet<String>>,
    /// The body has a `break`/`continue`/`return`/`goto` (outside nested loops/closures):
    /// every accumulator shares that early exit, so a split would have to duplicate it.
    pub(crate) has_early_exit: bool,
}

/// Names of every accumulator in the loop when `for_node` has 2+ independent groups
/// (and so should be flagged), else `None`.
fn independent_accumulators<S: SplitLoopSpec>(
    spec: &S,
    for_node: Node,
    src: &[u8],
) -> Option<Vec<String>> {
    let body = spec.loop_body(for_node)?;
    if exceeds_node_count(body, MAX_LOOP_BODY_NODES) {
        return None;
    }
    let header_vars = spec.header_variables(for_node, src);

    let mut scan = BodyScan::default();
    spec.scan_statements(body, src, &mut Vec::new(), &mut scan);

    if scan.has_early_exit {
        return None;
    }
    let locals: BTreeSet<&String> = scan.locals.keys().collect();
    let mut by_name: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let tallies_only = |name: &str| {
        scan.updates
            .iter()
            .filter(|u| u.name == name)
            .all(|u| u.counter)
    };
    for u in &scan.updates {
        if header_vars.contains(&u.name) || locals.contains(&u.name) || tallies_only(&u.name) {
            continue;
        }
        by_name
            .entry(u.name.clone())
            .or_default()
            .extend(u.deps.iter().cloned());
    }
    if by_name.len() < 2 {
        return None;
    }
    let names: Vec<String> = by_name.keys().cloned().collect();

    // Any use of an accumulator outside its own update statements is ambiguous.
    let mut idents = Vec::new();
    collect_identifiers(spec, body, src, &mut idents);
    let unaccounted = idents.iter().any(|(name, start)| {
        by_name.contains_key(name)
            && !scan
                .accounted
                .iter()
                .any(|(s, e)| *s <= *start && *start < *e)
    });
    if unaccounted {
        return None;
    }

    let mut parent: Vec<usize> = (0..names.len()).collect();
    for (i, name) in names.iter().enumerate() {
        for dep in expand_deps(&by_name[name], &scan) {
            if dep == *name {
                continue;
            }
            if let Some(j) = names.iter().position(|n| *n == dep) {
                union_find::union(&mut parent, i, j);
            }
        }
    }
    link_partitioned_accumulators(&scan.updates, &names, &mut parent);
    let shared_inputs: BTreeSet<&String> = header_vars.iter().chain(scan.locals.keys()).collect();
    link_shared_inputs(spec, &names, &by_name, &scan, &shared_inputs, &mut parent);
    let mut roots = BTreeSet::new();
    for i in 0..names.len() {
        roots.insert(union_find::root(&mut parent, i));
    }
    (roots.len() >= 2).then_some(names)
}

/// Accumulators updated in different arms of the same `if`/`switch` partition the input
/// (`if ok { good++ } else { bad++ }`), and ones updated under the very same arms share a
/// gating predicate; either way splitting would duplicate the predicate, so they count as
/// one group.
fn link_partitioned_accumulators(updates: &[Update], names: &[String], parent: &mut [usize]) {
    let index_of = |n: &str| names.iter().position(|x| x == n);
    for (i, a) in updates.iter().enumerate() {
        for b in &updates[i + 1..] {
            let same_guard = !a.branches.is_empty() && a.branches == b.branches;
            let exclusive = same_guard
                || a.branches.iter().any(|(id, arm)| {
                    b.branches
                        .iter()
                        .any(|(id2, arm2)| id == id2 && arm != arm2)
                });
            if let (true, Some(x), Some(y)) = (exclusive, index_of(&a.name), index_of(&b.name)) {
                union_find::union(parent, x, y);
            }
        }
    }
}

/// Accumulators fed from the same per-iteration value (the range element, the index, or a
/// local derived in the body) are parallel projections of one record, not separate jobs —
/// e.g. `env = append(env, ..port..); ports = append(ports, ..port..)` — so they count as
/// one group. Only loop-scoped names count; shared package names like `fmt` do not.
fn link_shared_inputs<S: SplitLoopSpec>(
    spec: &S,
    names: &[String],
    by_name: &BTreeMap<String, BTreeSet<String>>,
    scan: &BodyScan,
    shared_inputs: &BTreeSet<&String>,
    parent: &mut [usize],
) {
    let inputs: Vec<BTreeSet<String>> = names
        .iter()
        .map(|n| {
            expand_deps(&by_name[n], scan)
                .into_iter()
                .filter(|d| d != "_" && (shared_inputs.contains(d) || d.starts_with(TUPLE_PREFIX)))
                .collect()
        })
        .collect();
    if spec.links_all_item_fed() {
        let item_fed: Vec<usize> = (0..names.len())
            .filter(|&i| !inputs[i].is_empty())
            .collect();
        for pair in item_fed.windows(2) {
            union_find::union(parent, pair[0], pair[1]);
        }
        return;
    }
    for i in 0..names.len() {
        for j in i + 1..names.len() {
            if !inputs[i].is_disjoint(&inputs[j]) {
                union_find::union(parent, i, j);
            }
        }
    }
}

/// Follows body-local definitions transitively so `t := sum * 2; count += t` links
/// `count` to `sum`.
fn expand_deps(direct: &BTreeSet<String>, scan: &BodyScan) -> BTreeSet<String> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut stack: Vec<String> = direct.iter().cloned().collect();
    while let Some(name) = stack.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        for map in [&scan.locals, &scan.plain_assigns] {
            if let Some(defs) = map.get(&name) {
                stack.extend(defs.iter().cloned());
            }
        }
    }
    seen
}

pub(crate) fn collect_names<S: SplitLoopSpec>(
    spec: &S,
    node: Node,
    src: &[u8],
    out: &mut BTreeSet<String>,
) {
    let mut idents = Vec::new();
    collect_identifiers(spec, node, src, &mut idents);
    out.extend(idents.into_iter().map(|(n, _)| n));
}

/// Every identifier node under `node` as `(name, start_byte)`.
fn collect_identifiers<S: SplitLoopSpec>(
    spec: &S,
    node: Node,
    src: &[u8],
    out: &mut Vec<(String, usize)>,
) {
    if spec.is_identifier(node) {
        out.push((
            node.utf8_text(src).unwrap_or("").to_string(),
            node.start_byte(),
        ));
    }
    spec.hidden_identifiers(node, src, out);
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_identifiers(spec, child, src, out);
    }
}

pub(crate) fn identifier_set<S: SplitLoopSpec>(
    spec: &S,
    node: Node,
    src: &[u8],
) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    collect_names(spec, node, src, &mut set);
    set
}

pub(crate) fn scan_children<S: SplitLoopSpec>(
    spec: &S,
    node: Node,
    src: &[u8],
    guards: &mut Vec<Guard>,
    scan: &mut BodyScan,
) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        spec.scan_statements(child, src, guards, scan);
    }
}

/// Scans a branching node's children with its guard expressions pushed. Guard spans only
/// become "accounted" if an accumulator update inside the branch commits them, so a guard
/// that merely reads an accumulator (e.g. `if a > n { break }`) stays ambiguous.
pub(crate) fn scan_guarded<S: SplitLoopSpec>(
    spec: &S,
    node: Node,
    guard_fields: &[&str],
    src: &[u8],
    guards: &mut Vec<Guard>,
    scan: &mut BodyScan,
) {
    let mut guard = Guard::default();
    for field in guard_fields {
        if let Some(g) = node.child_by_field_name(field) {
            guard.idents.extend(identifier_set(spec, g, src));
            guard.spans.push((g.start_byte(), g.end_byte()));
        }
    }
    guards.push(guard);
    let mut cursor = node.walk();
    for (index, child) in node.children(&mut cursor).enumerate() {
        let branch = spec.arm_index(node, child, index).map(|i| (node.id(), i));
        guards.push(Guard {
            branch,
            ..Guard::default()
        });
        spec.scan_statements(child, src, guards, scan);
        guards.pop();
    }
    guards.pop();
}

/// Records a body-local declaration: each bound name depends on `defs`, and a multi-name
/// binding shares one tuple marker because a single value feeds all of them.
pub(crate) fn record_local_binding(
    scan: &mut BodyScan,
    node: Node,
    bound: BTreeSet<String>,
    mut defs: BTreeSet<String>,
) {
    if bound.len() > 1 {
        defs.insert(format!("{TUPLE_PREFIX}{}", node.start_byte()));
    }
    for name in bound {
        scan.locals
            .entry(name)
            .or_default()
            .extend(defs.iter().cloned());
    }
    scan.accounted.push((node.start_byte(), node.end_byte()));
}

/// Records an accumulator update, folding in the identifiers and spans of every
/// enclosing guard.
pub(crate) fn commit_update(
    scan: &mut BodyScan,
    guards: &[Guard],
    node: Node,
    name: String,
    mut deps: BTreeSet<String>,
    counter: bool,
) {
    for g in guards {
        deps.extend(g.idents.iter().cloned());
        scan.accounted.extend(g.spans.iter().copied());
    }
    scan.accounted.push((node.start_byte(), node.end_byte()));
    let branches = guards.iter().filter_map(|g| g.branch).collect();
    scan.updates.push(Update {
        name,
        deps,
        branches,
        counter,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::parse_go;

    struct FakeSpec;

    impl SplitLoopSpec for FakeSpec {
        fn name(&self) -> &'static str {
            "fake-spec"
        }
        fn is_loop(&self, node: Node) -> bool {
            node.kind() == "for_statement"
        }
        fn is_identifier(&self, node: Node) -> bool {
            node.kind() == "identifier"
        }
        fn header_variables(&self, _: Node, _: &[u8]) -> BTreeSet<String> {
            BTreeSet::new()
        }
        fn scan_statements(
            &self,
            node: Node,
            src: &[u8],
            guards: &mut Vec<Guard>,
            scan: &mut BodyScan,
        ) {
            if node.kind() == "assignment_statement" {
                let name = node
                    .child_by_field_name("left")
                    .unwrap()
                    .utf8_text(src)
                    .unwrap();
                let deps = identifier_set(self, node.child_by_field_name("right").unwrap(), src);
                commit_update(scan, guards, node, name.to_string(), deps, false);
            } else {
                scan_children(self, node, src, guards, scan);
            }
        }
        fn arm_index(&self, _: Node, _: Node, _: usize) -> Option<usize> {
            None
        }
    }

    fn max_depth(node: Node) -> usize {
        let mut cursor = node.walk();
        node.children(&mut cursor)
            .map(|c| 1 + max_depth(c))
            .max()
            .unwrap_or(0)
    }

    fn node_count(node: Node) -> usize {
        let mut cursor = node.walk();
        1 + node.children(&mut cursor).map(node_count).sum::<usize>()
    }

    #[test]
    fn findings_carry_the_spec_name_and_accumulators() {
        let src = "package p\nfunc F() {\n\tfor {\n\t\ta += x()\n\t\tb += y()\n\t}\n}\n";
        let tree = parse_go(src).unwrap();
        let mut out = Vec::new();
        visit(&FakeSpec, tree.root_node(), src.as_bytes(), &mut out);
        assert_eq!(out.len(), 1, "got: {out:?}");
        assert_eq!(out[0].line, 3);
        assert!(
            out[0].message.starts_with("[fake-spec] "),
            "got: {:?}",
            out[0]
        );
        assert!(out[0].message.contains("(a, b)"), "got: {:?}", out[0]);
    }

    #[test]
    fn size_limits_are_exclusive_upper_bounds() {
        let tree = parse_go("package p\nfunc F() { f(g(h(1)), 2) }\n").unwrap();
        let root = tree.root_node();
        let (depth, count) = (max_depth(root), node_count(root));
        assert!(!exceeds_depth(root, depth) && exceeds_depth(root, depth - 1));
        assert!(!exceeds_node_count(root, count) && exceeds_node_count(root, count - 1));
    }
}
