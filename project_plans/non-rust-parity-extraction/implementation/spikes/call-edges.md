# T3.3a/b report: call-edge spike for Python, Java and Kotlin

**Verdict: GO for all three languages** at the plan's bar (70% correct resolution on a 50-call manual sample,
unresolved reported as unresolved), for a resolver that uses the type named at the call site. The bar is met only
for the in-scope call forms (listed under Method), which are 36% to 44% of all call nodes. T3.3f (the `Planned`
rows) is not triggered. The owner may veto, as for Rust (ADR-004).

| Language | Corpus | Sample (in-repo calls) | Type-aware resolver (B) | Held-out redraw (B) | Resolver A: `arch_model` algorithm ported (see Method) | Verdict |
|---|---|---|---|---|---|---|
| Python | flask, requests, httpx | 50 | **50/50 (100%)**, 0 wrong | 17/17 | 40/50 (80%), 1 wrong | GO |
| Java | gson | 50 | **50/50 (100%)**, 0 wrong | 20/20 | 17/50 (34%), 3 wrong | GO |
| Kotlin | okio | 50 | **47/50 (94%)**, 0 wrong, 3 left unresolved | 22/24 (92%), 1 wrong | 5/50 (10%), 0 wrong | GO |

Lower 95% Wilson bounds on B: Python 93%, Java 93%, Kotlin 84% (primary sample only; computed from the counts above).
These are single-labeller numbers on three corpora and resolver B was tuned while looking at the first sample, so read
them as "clears 70% with room" and not as a measured production rate. See Limits.

## Method

Same shape as the Rust spike ([`adr004-report.md`](../../../rust-check-parity/spike/adr004-report.md), ADR-004), with the
ground truth supplied by a human reader because there is no SCIP-style index for these three languages in this repo.

- **Script:** [`call_edge_sample.py`](call_edge_sample.py) parses the corpus with tree-sitter (python 0.23.6, java 0.23.5,
  kotlin 1.2.0 from PyPI; kibitzer pins `tree-sitter-kotlin-ng` 1.1.0, same grammar family, not the same release),
  records every call inside a function body, classifies its form, draws a seeded sample (seed 200) and scores two resolvers
  against the labels in [`call-edge-verdicts/`](call-edge-verdicts/).
- **Corpora** (shallow clones, sources only; test directories, docs and examples excluded):
  flask `49943b5`, requests `c184a0a`, httpx `e347fb5` (Python, one project key each so a name never resolves across
  them); gson `e44a74a` (every module's `src/main`); okio `0ad572b` (every source set that is not a test).
- **Call forms in scope** (as in ADR-004: free function, `Type::method`, `self.method`; a receiver that is a local
  variable or a chain is out of scope):

  | | free / bare | `self` / `this` | `Type.m()` |
  |---|---|---|---|
  | Python | `f()` and `module.f()` for an imported repo module | `self.m()`, `cls.m()` | `Type.m()` |
  | Java | `m()` (implicit this or outer class) | `this.m()`, `super.m()` | `Type.m()` |
  | Kotlin | `f()` and `m()` (implicit this, extension, top-level) | `this.m()`, `this@T.m()`, `super.m()` | `Type.m()` |

- **Sample:** a call whose callee name has no definition anywhere in the project is external by construction and is not
  drawn. The rest are shuffled per form and judged in draw order until the form's quota of calls whose true target is
  in the repo is reached. Quotas follow ADR-004's 17/17/16 except where a form barely exists: Python 24/24/2 (only 8
  `Type.m()` calls have a same-named def, 2 in repo), Java 24/6/20 (only 7 `this.m()` calls), Kotlin 24/10/16
  (`--cap 3` per `Type.name` pair, because `SegmentPool.recycle(...)` is otherwise most of the `Type.m()` calls).
- **Labels:** for each drawn call I read the source line and the candidate definitions and recorded the target
  (`file::Class.name`) or `ext` (stdlib, JDK, third party, or not a call to repo code). An overload set is one target
  (the plan's symbol ids are name-based); a Kotlin `expect`/`actual` pair is one target.
- **Resolver A** is a Python port (`resolve_A`) of the per-call algorithm in [`resolve_one_call_edge`](https://github.com/tstapler/kibitzer/blob/4219650fbb264ee728f6b58f78fd404d1115d4cd/src/arch_model.rs#L629),
  called from [`resolve_call_edges`](https://github.com/tstapler/kibitzer/blob/4219650fbb264ee728f6b58f78fd404d1115d4cd/src/arch_model.rs#L679).
  Nothing here runs the Rust code, and `call_graph`/`call_edges` are false for these languages, so A is what a plain
  port would produce, not today's output: last name segment, methods first for a qualified call, same package first, else globally unique, else unresolved.
- **Resolver B** resolves by the type at the call site: enclosing class then base classes then outer classes for
  `self`/`this`/implicit this; the named class for `Type.m()` (an explicit import must match, otherwise the call stays
  unresolved); module-level function in the same file or through the import for Python; plus, for Kotlin, extension
  functions by receiver type (including `S : Bound` receivers and member extensions), top-level functions by package or
  import, `this@Label`, and `expect`/`actual` halves treated as one class, nearest source set first. Ambiguity ends in
  "unresolved", never a guess.
- **Held-out redraw:** after resolver B was frozen I drew again with seed 201 and judged the in-repo calls that were not
  in the first sample (17 Python, 20 Java, 24 Kotlin).
- **Tests that bite:** scoring uses frozen explicit targets, so changing the resolver changes the score. Mutants run
  against the primary sample: `resolve_B` returning nothing gives Python 0/50; disabling the `self`/`this` branch gives
  Python 26/50 and Java 20/50; disabling the `Type.m()` branch gives Java 30/50 and Kotlin 34/50; removing the `super`
  skip gives Kotlin 44/50 with 3 wrong. Reproduce with the commands under Reproduce.
  Two behaviours that the list above does not exercise (the corpora have no same-named classes) are pinned by a
  hand-built Java fixture, [`call-edge-fixtures/java`](call-edge-fixtures/java) with
  [`fixture-java.txt`](call-edge-verdicts/fixture-java.txt): `Util.helper()` in a file that imports `b.Util` while `a.Util`
  also exists must resolve to `b.Util` (good: 1/1; dropping the import match: 0/1; dropping the `pkg` pin below: 1 wrong),
  and `Util.helper()` with two candidate `Util` classes and no import must stay unresolved (good: 0 wrongly resolved;
  accepting the first candidate: 1 wrongly resolved). Building the fixture found a resolver defect that no corpus
  number showed: after the import chose `b.Util`, `member_in_chain` looked the class up by simple name and returned
  `a.Util.helper`. `resolve_B` now passes the chosen class's package to `member_in_chain`; the six corpus scores are
  unchanged (re-run after the fix).

## Results

Population (call nodes inside function bodies; commands under Reproduce):

| | call nodes | in-scope forms | share | no same-named def (external) | name-matched, drawn from |
|---|---|---|---|---|---|
| Python | 3,551 | 1,563 (1,204 free, 344 self, 15 type) | 44% | 938 | 625 |
| Java | 3,620 | 1,308 (856 bare, 7 this, 445 type) | 36% | 226 | 1,082 |
| Kotlin | 4,675 | 1,826 (1,700 bare, 28 this, 98 type) | 39% | 425 | 1,401 |

Primary sample, correct / in-repo calls (A is the ported `arch_model` algorithm, B the type-aware one):

| Form | Python A | Python B | Java A | Java B | Kotlin A | Kotlin B |
|---|---|---|---|---|---|---|
| free / bare | 23/24 | 24/24 | 0/24 | 24/24 | 5/24 | 24/24 |
| self / this | 16/24 | 24/24 | 2/6 | 6/6 | 0/10 | 10/10 |
| `Type.m()` | 1/2 | 2/2 | 15/20 | 20/20 | 0/16 | 13/16 |
| **total** | **40/50** | **50/50** | **17/50** | **50/50** | **5/50** | **47/50** |

Wrong (resolved to a different in-repo target): A 1, 3, 0 and B 0, 0, 0 for Python, Java, Kotlin.

Name-matched calls whose true target is external (the "never guess" half of the bar), judged during the draw:

| | judged | A resolved to an unrelated repo symbol | B did |
|---|---|---|---|
| Python | 8 | 4 | 0 |
| Java | 9 | 2 | 0 |
| Kotlin | 10 | 5 | 0 |

Examples of A guessing: Python `DEFAULT_PORTS.get(...)` resolved to `requests/api.py::get`; Java `Arrays.sort(...)`
resolved to `NonNullElementWrapperList.sort`; Kotlin `FileChannel.open(...)` resolved to `FakeFileSystem.open`.

Held-out redraw (seed 201, B frozen): Python 17/17 (A 13), Java 20/20 (A 5), Kotlin 22/24 (A 4). Kotlin pooled with the
primary sample: 69/74 (93%). Kotlin's extra draws past the quota (judged while looking for the quota) plus the held-out set
give 95/103 (92%). On the held-out externals B wrongly resolved 1 of 2 in Kotlin (id 804, below), 0 in Java (7), none drawn in Python.

### Where resolver B fails (Kotlin; none in Python or Java)

| Class | ids | What happens |
|---|---|---|
| Uppercase `val` receiver treated as a type | 2288, 2932, 72, 2271 | `ROOT.resolve(...)` where `ROOT` is a `Path` value: left unresolved, true target `Path.resolve` (a miss, not a guess) |
| Lambda with receiver | 1969 (wrong), 2174 and 2171 (anonymous `object : ForwardingSink`, unresolved) | `delegate?.forward { close() }` binds `close()` to `Sink`, B picks `Pipe.close` |
| Member shadowed by a different-arity extension, or by stdlib | 867 (wrong), 804 (wrong, external) | `readUtf8Line(newline)` is the `Buffer.readUtf8Line(Long)` extension but B picks the no-arg member; `require(cond) { msg }` is `kotlin.require` but B picks the `Long` member `Buffer.require` |

Python and Java misses did not occur in 67 and 70 judged in-repo calls. One shape I expected to fail did not
matter in this sample: overloads (`iter_slices`, `Gson.toJsonTree`, `minOf`) are one name-level target by definition,
so arity and static type are never checked.

## Limits

- **One labeller, one tuned resolver.** I wrote the resolver and the labels, and adjusted B (extension receivers,
  `expect`/`actual` grouping, source-set order, import-aware `Type.m()`, `super`) after seeing the first sample's failures.
  The held-out redraw is the only untuned evidence; it agrees (17/17, 20/20, 22/24) but reuses the same corpora.
  A second labeller on a different repo would be the next check, as for ADR-004.
- **Three repositories, one per language mix** (three small Python libraries, one Java library, one multiplatform
  Kotlin library). Spring-style annotation wiring, Python metaclasses and dynamic attributes, and Kotlin DSL builders are
  not represented. Okio's `actual override fun x() = commonX()` idiom is 9 of its 24 primary bare samples, so Kotlin
  is probably easier here than on typical Android or server code.
- **Forms in scope are 36% to 44% of call nodes.** `obj.m()` on a local variable or chain (about 60% of call nodes)
  needs type inference and was not measured, as in ADR-004. Any consumer that needs those edges stays excluded:
  `remove-middle-man` (31), `single-call-site-delegation` (32) and `unreferenced-private-symbol` (43) in T3.6f need
  local-variable receivers, so this GO does not cover them.
- **Thin cells in the held-out sets.** Held-out Kotlin has no `this` calls and held-out Python has no `Type.m()` calls,
  and the primary Python sample has two `Type.m()` calls; those forms are supported by the primary sample (and, for
  Java, the fixture) only.
- **Static dispatch only.** `self.m()` resolves to the enclosing class chain's definition, not to a subclass
  override; the count treats that as correct, the same as the Rust spike's `self.method`.
- **Expect/actual and overload sets are scored as one target;** a consumer that needs the platform half or the overload
  signature gets less than this measures.
- **Grammar release differs** from the one kibitzer pins (see Method); node shapes used here (`call_expression`,
  `navigation_expression`, `function_declaration` with a receiver `user_type`) match `tree-sitter-kotlin-ng` 1.1.0 on
  the sources I read, which I did not diff against the Rust build.

## Findings for T3.3c-e (corrections to the plan)

Verified against `origin/master` `4219650`:

- `call_graph_supports` is no longer a language match in `symbol_extract.rs`; it reads `LanguageCapabilities::call_graph`
  ([`symbol_extract.rs:1397`](https://github.com/tstapler/kibitzer/blob/4219650fbb264ee728f6b58f78fd404d1115d4cd/src/symbol_extract.rs#L1397),
  flags in [`language_caps.rs`](https://github.com/tstapler/kibitzer/blob/4219650fbb264ee728f6b58f78fd404d1115d4cd/src/language_caps.rs#L91):
  Python, Java and Kotlin have `call_graph` and `call_edges` false). T3.3c-e flip those flags, not a match arm.
- Extraction needs more than a flag. `walk_calls` accepts only `node.kind() == "call_expression"`
  ([`symbol_extract.rs:1514`](https://github.com/tstapler/kibitzer/blob/4219650fbb264ee728f6b58f78fd404d1115d4cd/src/symbol_extract.rs#L1514)),
  which is the Python node `call`, the Java node `method_invocation`, and a Kotlin `call_expression` whose callee is its
  first child, not a `function` field that `callee_text_for` reads
  ([`symbol_extract.rs:1417`](https://github.com/tstapler/kibitzer/blob/4219650fbb264ee728f6b58f78fd404d1115d4cd/src/symbol_extract.rs#L1417)).
  The test `python_call_sites_are_unsupported_in_v1` (line 3293) pins the current behaviour.
- `arch_model::resolve_call_edges` (the algorithm resolver A ports) would, once extraction exists, clear the bar only for Python (80%),
  and it resolves external names to unrelated repo symbols (11 of 27 name-matched externals here), so a port that only
  adds extraction would break the "unresolved stays unresolved" rule. Each T3.3 port needs a type-aware resolution
  step and must carry the class and receiver of the call (`RawCallSite` has only `callee_text`; B used the enclosing
  class, the extension receiver type, the call's qualifier, and the file's imports).
- Kotlin additionally needs the pieces listed under resolver B; skip lambda-with-receiver bodies and anonymous-object
  `super` calls (leave unresolved) and do not treat an uppercase identifier as a type unless the repo defines one.
- Ship the exclusion the plan already specifies (rows 31, 32, 39, 43 stay off for these languages) until T3.6 lifts it.

## Reproduce

```sh
# corpora under $C at the commits above; uv resolves the parsers
R="uv run --with tree-sitter --with tree-sitter-python==0.23.6 --with tree-sitter-java==0.23.5 --with tree-sitter-kotlin python -I call_edge_sample.py"
$R dump python $C/pycorp --per 40                       # pycorp = dir holding flask/flask, requests/requests, httpx/httpx (the package dirs: flask and requests are under their src/)
$R score python $C/pycorp call-edge-verdicts/python.txt
$R score java   $C/gson   call-edge-verdicts/java.txt
$R score kotlin $C/okio   call-edge-verdicts/kotlin.txt --cap 3
$R score java   call-edge-fixtures/java call-edge-verdicts/fixture-java.txt   # fixture: expects B correct 1, wrong 0, externals wrongly resolved 0
$R score kotlin $C/okio   call-edge-verdicts/kotlin-heldout.txt --seed 201 --cap 3 --all   # held-out
```

Add `--table` to `score` to regenerate the tables below.

## Samples

Columns: sample id, form, site, the call line, resolver B's target, the label, then B and A graded against the label
(`ok`; `wrong` = a different repo target; `missed` = left unresolved though the target is in the repo; for an
external label `ok` means left unresolved and `wrong` means resolved to a repo symbol).
Targets are shown as `Class.name` or `name` (full keys are in the verdict files).

### Python (50, then held-out)

| # | form | site | call | resolver B | truth | B | A |
|---|---|---|---|---|---|---|---|
| 1894 | free | requests/adapters.py:595 | `url = urldefragauth(request.url)` | urldefragauth | urldefragauth | ok | ok |
| 2303 | free | requests/sessions.py:366 | `headers["Proxy-Authorization"] = _basic_auth_str(username, password)` | _basic_auth_str | _basic_auth_str | ok | ok |
| 1508 | free | httpx/_multipart.py:149 | `content_type = _guess_content_type(filename)` | _guess_content_type | _guess_content_type | ok | ok |
| 1593 | free | httpx/_transports/default.py:270 | `with map_httpcore_exceptions():` | map_httpcore_exceptions | map_httpcore_exceptions | ok | ok |
| 22 | free | flask/app.py:306 | `setattr(Flask, method.__name__, add_ctx(base_method))` | add_ctx | add_ctx | ok | ok |
| 588 | free | flask/sansio/blueprints.py:105 | `endpoint = _endpoint_from_view_func(view_func)  # type: ignore` | _endpoint_from_view_func | _endpoint_from_view_func | ok | ok |
| 2291 | free | requests/sessions.py:303 | `extract_cookies_to_jar(self.cookies, prepared_request, resp.raw)` | extract_cookies_to_jar | extract_cookies_to_jar | ok | ok |
| 858 | free | httpx/_client.py:71 | `and _port_or_default(url) == 80` | _port_or_default | _port_or_default | ok | ok |
| 1643 | free | httpx/_urlparse.py:246 | `username = quote(kwargs.pop("username", "") or "", safe=USERNAME_SAFE)` | quote | quote | ok | ok |
| 2279 | free | requests/sessions.py:243 | `url = requote_uri(url)` | requote_uri | requote_uri | ok | ok |
| 1674 | free | httpx/_urlparse.py:319 | `parsed_userinfo: str = quote(userinfo, safe=USERINFO_SAFE)` | quote | quote | ok | ok |
| 1557 | free | httpx/_transports/asgi.py:130 | `response_complete = create_event()` | create_event | create_event | ok | ok |
| 1919 | free | requests/api.py:134 | `return request("post", url, data=data, json=json, **kwargs)` | request | request | ok | ok |
| 1572 | free | httpx/_transports/default.py:99 | `HTTPCORE_EXC_MAP = _load_httpcore_exceptions()` | _load_httpcore_exceptions | _load_httpcore_exceptions | ok | ok |
| 2111 | free | requests/models.py:163 | `elif _t.has_read(data):` | has_read | has_read | ok | ok |
| 842 | free | httpx/_auth.py:268 | `HA2 = digest(A2)` | digest | digest | ok | ok |
| 1444 | free | httpx/_models.py:1030 | `with request_context(request=self._request):` | request_context | request_context | ok | ok |
| 1761 | free | httpx/_urls.py:459 | `str(k): [primitive_value_to_str(item) for item in v]` | primitive_value_to_str | primitive_value_to_str | ok | ok |
| 181 | free | flask/cli.py:180 | `if not _called_with_wrong_args(attr):` | _called_with_wrong_args | _called_with_wrong_args | ok | ok |
| 1676 | free | httpx/_urlparse.py:321 | `parsed_port: int \| None = normalize_port(port, scheme)` | normalize_port | normalize_port | ok | ok |
| 2229 | free | requests/models.py:971 | `chunks = iter_slices(content, chunk_size)` | iter_slices | iter_slices | ok | missed |
| 1687 | free | httpx/_urlparse.py:386 | `return quote(host.lower(), safe=SUB_DELIMS + WHATWG_SAFE)` | quote | quote | ok | ok |
| 1872 | free | requests/adapters.py:453 | `return _urllib3_request_context(request, verify, cert, self.poolmanage` | _urllib3_request_context | _urllib3_request_context | ok | ok |
| 1074 | free | httpx/_content.py:142 | `plain_data.extend([(key, primitive_value_to_str(item)) for item in val` | primitive_value_to_str | primitive_value_to_str | ok | ok |
| 1727 | free | httpx/_urls.py:255 | `return unquote(path)` | ext | ext | ok | wrong |
| 281 | free | flask/cli.py:1021 | `with open(startup) as f:` | ext | ext | ok | ok |
| 135 | self | flask/app.py:1535 | `self.ensure_sync(func)(exc)` | Flask.ensure_sync | Flask.ensure_sync | ok | ok |
| 1501 | self | httpx/_multipart.py:111 | `yield self.render_headers()` | DataField.render_headers | DataField.render_headers | ok | missed |
| 2156 | self | requests/models.py:443 | `self.prepare_headers(headers)` | PreparedRequest.prepare_headers | PreparedRequest.prepare_headers | ok | ok |
| 658 | self | flask/sansio/scaffold.py:309 | `return self._method_route("QUERY", rule, options)` | Scaffold._method_route | Scaffold._method_route | ok | ok |
| 2001 | self | requests/cookies.py:111 | `return self.get_host()` | MockRequest.get_host | MockRequest.get_host | ok | ok |
| 689 | self | flask/sessions.py:324 | `s = self.get_signing_serializer(app)` | SecureCookieSessionInterface.get_signing_serializer | SecureCookieSessionInterface.get_signing_serializer | ok | ok |
| 937 | self | httpx/_client.py:942 | `response = self._send_handling_redirects(` | Client._send_handling_redirects | Client._send_handling_redirects | ok | missed |
| 1536 | self | httpx/_multipart.py:242 | `self.fields = list(self._iter_fields(data, files))` | MultipartStream._iter_fields | MultipartStream._iter_fields | ok | ok |
| 887 | self | httpx/_client.py:369 | `params = self._merge_queryparams(params)` | BaseClient._merge_queryparams | BaseClient._merge_queryparams | ok | ok |
| 1513 | self | httpx/_multipart.py:172 | `headers = self.render_headers()` | FileField.render_headers | FileField.render_headers | ok | missed |
| 1862 | self | requests/adapters.py:295 | `proxy_headers = self.proxy_headers(proxy)` | HTTPAdapter.proxy_headers | HTTPAdapter.proxy_headers | ok | ok |
| 1007 | self | httpx/_client.py:1721 | `transport = self._transport_for_url(request.url)` | AsyncClient._transport_for_url | AsyncClient._transport_for_url | ok | missed |
| 572 | self | flask/sansio/app.py:877 | `exc_class, code = self._get_exc_class_and_code(type(e))` | Scaffold._get_exc_class_and_code | Scaffold._get_exc_class_and_code | ok | ok |
| 959 | self | httpx/_client.py:1053 | `return self.request(` | Client.request | Client.request | ok | wrong |
| 45 | self | flask/app.py:625 | `context.update(self.ensure_sync(func)())` | Flask.ensure_sync | Flask.ensure_sync | ok | ok |
| 26 | self | flask/app.py:356 | `self.add_url_rule(` | App.add_url_rule | App.add_url_rule | ok | missed |
| 94 | self | flask/app.py:1118 | `return self.async_to_sync(func)` | Flask.async_to_sync | Flask.async_to_sync | ok | ok |
| 540 | self | flask/sansio/app.py:325 | `self.aborter = self.make_aborter()` | App.make_aborter | App.make_aborter | ok | ok |
| 1461 | self | httpx/_models.py:1093 | `self.set(key, value)` | Cookies.set | Cookies.set | ok | missed |
| 144 | self | flask/app.py:1658 | `response = self.full_dispatch_request(ctx)` | Flask.full_dispatch_request | Flask.full_dispatch_request | ok | ok |
| 2158 | self | requests/models.py:445 | `self.prepare_body(data, files, json)` | PreparedRequest.prepare_body | PreparedRequest.prepare_body | ok | ok |
| 714 | self | flask/templating.py:71 | `for srcobj, loader in self._iter_loaders(template):` | DispatchingJinjaLoader._iter_loaders | DispatchingJinjaLoader._iter_loaders | ok | ok |
| 1899 | self | requests/adapters.py:668 | `self.cert_verify(conn, request.url, verify, cert)` | HTTPAdapter.cert_verify | HTTPAdapter.cert_verify | ok | ok |
| 916 | self | httpx/_client.py:688 | `self._transport = self._init_transport(` | Client._init_transport | Client._init_transport | ok | missed |
| 138 | type | flask/app.py:1576 | `return AppContext.from_environ(self, environ)` | AppContext.from_environ | AppContext.from_environ | ok | ok |
| 2088 | type | requests/exceptions.py:53 | `InvalidJSONError.__init__(self, *self.args, **kwargs)` | RequestException.__init__ | RequestException.__init__ | ok | missed |
| 2264 | type | requests/sessions.py:175 | `default_port = (DEFAULT_PORTS.get(old_parsed.scheme, None), None)` | ext | ext | ok | wrong |
| 765 | type | flask/testing.py:219 | `request = EnvironBuilder.from_environ(` | ext | ext | ok | wrong |
| 711 | type | flask/templating.py:45 | `BaseEnvironment.__init__(self, **options)` | ext | ext | ok | ok |
| 2089 | type | requests/exceptions.py:63 | `return CompatJSONDecodeError.__reduce__(self)` | ext | ext | ok | wrong |
| 1573 | type | httpx/_transports/default.py:105 | `for from_exc, to_exc in HTTPCORE_EXC_MAP.items():` | ext | ext | ok | ok |
| 2087 | type | requests/exceptions.py:52 | `CompatJSONDecodeError.__init__(self, *args)` | ext | ext | ok | ok |

Held-out:

| # | form | site | call | resolver B | truth | B | A |
|---|---|---|---|---|---|---|---|
| 2213 | free | requests/models.py:799 | `self.cookies = cookiejar_from_dict({})` | cookiejar_from_dict | cookiejar_from_dict | ok | missed |
| 845 | free | httpx/_auth.py:276 | `HA1 = digest(b":".join((HA1, challenge.nonce, cnonce)))` | digest | digest | ok | ok |
| 1678 | free | httpx/_urlparse.py:329 | `path = normalize_path(path)` | normalize_path | normalize_path | ok | ok |
| 187 | free | flask/cli.py:262 | `return find_best_app(module)` | find_best_app | find_best_app | ok | ok |
| 1222 | free | httpx/_main.py:234 | `console.print(format_certificate(server_cert))` | format_certificate | format_certificate | ok | ok |
| 2244 | free | requests/models.py:1136 | `links = parse_header_links(header)` | parse_header_links | parse_header_links | ok | ok |
| 1677 | free | httpx/_urlparse.py:327 | `validate_path(path, has_scheme=has_scheme, has_authority=has_authority` | validate_path | validate_path | ok | ok |
| 698 | self | flask/sessions.py:342 | `path = self.get_cookie_path(app)` | SessionInterface.get_cookie_path | SessionInterface.get_cookie_path | ok | ok |
| 2295 | self | requests/sessions.py:324 | `if "Authorization" in headers and self.should_strip_auth(original_url,` | SessionRedirectMixin.should_strip_auth | SessionRedirectMixin.should_strip_auth | ok | ok |
| 141 | self | flask/app.py:1625 | `return self.request_context(environ)` | Flask.request_context | Flask.request_context | ok | ok |
| 879 | self | httpx/_client.py:285 | `self._auth = self._build_auth(auth)` | BaseClient._build_auth | BaseClient._build_auth | ok | ok |
| 1788 | self | httpx/_urls.py:624 | `return urlencode(self.multi_items())` | QueryParams.multi_items | QueryParams.multi_items | ok | missed |
| 2357 | self | requests/sessions.py:804 | `gen = self.resolve_redirects(r, request, **kwargs)` | SessionRedirectMixin.resolve_redirects | SessionRedirectMixin.resolve_redirects | ok | ok |
| 1569 | self | httpx/_transports/base.py:24 | `self.close()` | BaseTransport.close | BaseTransport.close | ok | missed |
| 932 | self | httpx/_client.py:914 | `response = self._send_handling_auth(` | Client._send_handling_auth | Client._send_handling_auth | ok | missed |
| 706 | self | flask/sessions.py:373 | `val = self.get_signing_serializer(app).dumps(dict(session))  # type: i` | SecureCookieSessionInterface.get_signing_serializer | SecureCookieSessionInterface.get_signing_serializer | ok | ok |
| 900 | self | httpx/_client.py:481 | `url = self._redirect_url(request, response)` | BaseClient._redirect_url | BaseClient._redirect_url | ok | ok |

### Java (50, then held-out)

| # | form | site | call | resolver B | truth | B | A |
|---|---|---|---|---|---|---|---|
| 3171 | bare | src/main/java/com/example/Main.java:59 | `testGenericClasses(outputConsumer);` | Main.testGenericClasses | Main.testGenericClasses | ok | missed |
| 3030 | bare | src/main/java/com/google/gson/protobuf/ProtoTypeAdapter.java:103 | `setFieldNameSerializationFormat(fromFieldNameFormat, toFieldNameFormat` | Builder.setFieldNameSerializationFormat | Builder.setFieldNameSerializationFormat | ok | missed |
| 2528 | bare | src/main/java/com/google/gson/stream/JsonReader.java:1549 | `skipQuotedValue('\'');` | JsonReader.skipQuotedValue | JsonReader.skipQuotedValue | ok | missed |
| 549 | bare | src/main/java/com/google/gson/JsonPrimitive.java:250 | `return isNumber() ? getAsNumber().floatValue() : Float.parseFloat(getA` | JsonPrimitive.isNumber | JsonPrimitive.isNumber | ok | missed |
| 1360 | bare | src/main/java/com/google/gson/internal/bind/JsonAdapterAnnotationTypeAdapterFactory.java:84 | `getTypeAdapter(constructorConstructor, gson, targetType, annotation, t` | JsonAdapterAnnotationTypeAdapterFactory.getTypeAdapter | JsonAdapterAnnotationTypeAdapterFactory.getTypeAdapter | ok | missed |
| 2256 | bare | src/main/java/com/google/gson/internal/reflect/ReflectionHelper.java:177 | `+ getInaccessibleTroubleshootingSuffix(exception);` | ReflectionHelper.getInaccessibleTroubleshootingSuffix | ReflectionHelper.getInaccessibleTroubleshootingSuffix | ok | missed |
| 2477 | bare | src/main/java/com/google/gson/stream/JsonReader.java:1181 | `throw unexpectedTokenError("a long");` | JsonReader.unexpectedTokenError | JsonReader.unexpectedTokenError | ok | missed |
| 1719 | bare | src/main/java/com/google/gson/internal/bind/ReflectiveTypeAdapterFactory.java:165 | `constructor, getBoundFields(gson, type, raw, blockInaccessible, false)` | ReflectiveTypeAdapterFactory.getBoundFields | ReflectiveTypeAdapterFactory.getBoundFields | ok | missed |
| 2902 | bare | src/main/java/com/google/gson/protobuf/LegacyProtoTypeAdapterFactory.java:315 | `return readMessageField(in, nestedMessageClass, fieldDescriptor);` | Adapter.readMessageField | Adapter.readMessageField | ok | missed |
| 221 | bare | src/main/java/com/google/gson/Gson.java:523 | `return toJsonTree(src, src.getClass());` | Gson.toJsonTree | Gson.toJsonTree | ok | missed |
| 2226 | bare | src/main/java/com/google/gson/internal/reflect/ReflectionHelper.java:76 | `+ getInaccessibleTroubleshootingSuffix(exception),` | ReflectionHelper.getInaccessibleTroubleshootingSuffix | ReflectionHelper.getInaccessibleTroubleshootingSuffix | ok | missed |
| 832 | bare | src/main/java/com/google/gson/internal/GsonTypes.java:532 | `this.typeArguments[t] = canonicalize(this.typeArguments[t]);` | GsonTypes.canonicalize | GsonTypes.canonicalize | ok | missed |
| 1734 | bare | src/main/java/com/google/gson/internal/bind/ReflectiveTypeAdapterFactory.java:245 | `checkAccessible(source, accessor);` | ReflectiveTypeAdapterFactory.checkAccessible | ReflectiveTypeAdapterFactory.checkAccessible | ok | missed |
| 2614 | bare | src/main/java/com/google/gson/stream/JsonWriter.java:444 | `push(empty);` | JsonWriter.push | JsonWriter.push | ok | missed |
| 2595 | bare | src/main/java/com/google/gson/stream/JsonReader.java:2022 | `throw syntaxError("String contains non-ASCII characters: " + s);` | JsonReader.syntaxError | JsonReader.syntaxError | ok | missed |
| 1485 | bare | src/main/java/com/google/gson/internal/bind/JsonTreeReader.java:270 | `JsonPrimitive primitive = (JsonPrimitive) peekStack();` | JsonTreeReader.peekStack | JsonTreeReader.peekStack | ok | missed |
| 465 | bare | src/main/java/com/google/gson/JsonArray.java:375 | `return getAsSingleElement().getAsCharacter();` | JsonArray.getAsSingleElement | JsonArray.getAsSingleElement | ok | missed |
| 940 | bare | src/main/java/com/google/gson/internal/LinkedTreeMap.java:654 | `return removeInternalByKey(key) != null;` | LinkedTreeMap.removeInternalByKey | LinkedTreeMap.removeInternalByKey | ok | missed |
| 915 | bare | src/main/java/com/google/gson/internal/LinkedTreeMap.java:362 | `rotateRight(node); // AVL left left` | LinkedTreeMap.rotateRight | LinkedTreeMap.rotateRight | ok | missed |
| 3222 | bare | src/main/java/com/example/Main.java:229 | `fromJson(gson, "{\"myField\": 3}", ClassWithNoArgsConstructor.class);` | Main.fromJson | Main.fromJson | ok | missed |
| 847 | bare | src/main/java/com/google/gson/internal/GsonTypes.java:590 | `this.componentType = canonicalize(componentType);` | GsonTypes.canonicalize | GsonTypes.canonicalize | ok | missed |
| 1512 | bare | src/main/java/com/google/gson/internal/bind/JsonTreeReader.java:370 | `Iterator<?> i = (Iterator<?>) peekStack();` | JsonTreeReader.peekStack | JsonTreeReader.peekStack | ok | missed |
| 311 | bare | src/main/java/com/google/gson/Gson.java:1264 | `return delegate();` | FutureTypeAdapter.delegate | FutureTypeAdapter.delegate | ok | wrong |
| 2327 | bare | src/main/java/com/google/gson/reflect/TypeToken.java:137 | `verifyNoTypeVariable(ownerType);` | TypeToken.verifyNoTypeVariable | TypeToken.verifyNoTypeVariable | ok | missed |
| 584 | this | src/main/java/com/google/gson/JsonPrimitive.java:366 | `? this.getAsBigInteger().equals(other.getAsBigInteger())` | JsonPrimitive.getAsBigInteger | JsonPrimitive.getAsBigInteger | ok | missed |
| 592 | this | src/main/java/com/google/gson/JsonPrimitive.java:379 | `double thisAsDouble = this.getAsDouble();` | JsonPrimitive.getAsDouble | JsonPrimitive.getAsDouble | ok | missed |
| 582 | this | src/main/java/com/google/gson/JsonPrimitive.java:364 | `if (this.isIntegral() && other.isIntegral()) {` | JsonPrimitive.isIntegral | JsonPrimitive.isIntegral | ok | ok |
| 590 | this | src/main/java/com/google/gson/JsonPrimitive.java:373 | `return this.getAsBigDecimal().compareTo(other.getAsBigDecimal()) == 0;` | JsonPrimitive.getAsBigDecimal | JsonPrimitive.getAsBigDecimal | ok | missed |
| 586 | this | src/main/java/com/google/gson/JsonPrimitive.java:367 | `: this.getAsNumber().longValue() == other.getAsNumber().longValue();` | JsonPrimitive.getAsNumber | JsonPrimitive.getAsNumber | ok | missed |
| 588 | this | src/main/java/com/google/gson/JsonPrimitive.java:370 | `if (this.isDecimal() && other.isDecimal()) {` | JsonPrimitive.isDecimal | JsonPrimitive.isDecimal | ok | ok |
| 687 | this | src/main/java/com/google/gson/internal/Excluder.java:63 | `return (Excluder) super.clone();` | ext | ext | ok | wrong |
| 673 | type | src/main/java/com/google/gson/internal/ConstructorConstructor.java:282 | `throw ReflectionHelper.createExceptionForUnexpectedIllegalAccess(e);` | ReflectionHelper.createExceptionForUnexpectedIllegalAccess | ReflectionHelper.createExceptionForUnexpectedIllegalAccess | ok | ok |
| 1856 | type | src/main/java/com/google/gson/internal/bind/TypeAdapterRuntimeTypeWrapper.java:61 | `(TypeAdapter<T>) context.getAdapter(TypeToken.get(runtimeType));` | TypeToken.get | TypeToken.get | ok | wrong |
| 2823 | type | src/main/java/com/google/gson/metrics/SerializationBenchmark.java:37 | `NonUploadingCaliperRunner.run(SerializationBenchmark.class, args);` | NonUploadingCaliperRunner.run | NonUploadingCaliperRunner.run | ok | ok |
| 488 | type | src/main/java/com/google/gson/JsonElement.java:430 | `Streams.write(this, jsonWriter);` | Streams.write | Streams.write | ok | missed |
| 3204 | type | src/main/java/com/example/Main.java:158 | `TestExecutor.run(` | TestExecutor.run | TestExecutor.run | ok | ok |
| 1759 | type | src/main/java/com/google/gson/internal/bind/ReflectiveTypeAdapterFactory.java:393 | `ReflectionHelper.makeAccessible(accessor);` | ReflectionHelper.makeAccessible | ReflectionHelper.makeAccessible | ok | ok |
| 3244 | type | src/main/java/com/example/Main.java:293 | `TestExecutor.run(` | TestExecutor.run | TestExecutor.run | ok | ok |
| 499 | type | src/main/java/com/google/gson/JsonObject.java:116 | `add(property, value == null ? JsonNull.INSTANCE : JsonPrimitive.of(val` | JsonPrimitive.of | JsonPrimitive.of | ok | ok |
| 2587 | type | src/main/java/com/google/gson/stream/JsonReader.java:1979 | `message + locationString() + "\nSee " + TroubleshootingGuide.createUrl` | TroubleshootingGuide.createUrl | TroubleshootingGuide.createUrl | ok | ok |
| 2321 | type | src/main/java/com/google/gson/reflect/TypeToken.java:114 | `+ TroubleshootingGuide.createUrl("type-token-raw"));` | TroubleshootingGuide.createUrl | TroubleshootingGuide.createUrl | ok | ok |
| 3240 | type | src/main/java/com/example/Main.java:285 | `TestExecutor.run(` | TestExecutor.run | TestExecutor.run | ok | ok |
| 1770 | type | src/main/java/com/google/gson/internal/bind/ReflectiveTypeAdapterFactory.java:425 | `TypeToken.get(fieldType),` | TypeToken.get | TypeToken.get | ok | wrong |
| 343 | type | src/main/java/com/google/gson/GsonBuilder.java:761 | `TypeToken<?> typeToken = TypeToken.get(type);` | TypeToken.get | TypeToken.get | ok | missed |
| 298 | type | src/main/java/com/google/gson/Gson.java:1104 | `Class<?> expectedTypeWrapped = Primitives.wrap(typeOfT.getRawType());` | Primitives.wrap | Primitives.wrap | ok | ok |
| 486 | type | src/main/java/com/google/gson/JsonElement.java:426 | `JsonWriter jsonWriter = new JsonWriter(Streams.writerForAppendable(str` | Streams.writerForAppendable | Streams.writerForAppendable | ok | ok |
| 385 | type | src/main/java/com/google/gson/GsonBuilder.java:958 | `TypeAdapters.newFactory(AtomicLong.class, TypeAdapters.atomicLongAdapt` | TypeAdapters.newFactory | TypeAdapters.newFactory | ok | missed |
| 2391 | type | src/main/java/com/google/gson/reflect/TypeToken.java:450 | `return new TypeToken<>(GsonTypes.arrayOf(componentType));` | GsonTypes.arrayOf | GsonTypes.arrayOf | ok | ok |
| 1753 | type | src/main/java/com/google/gson/internal/bind/ReflectiveTypeAdapterFactory.java:359 | `ReflectionAccessFilterHelper.getFilterResult(reflectionFilters, raw);` | ReflectionAccessFilterHelper.getFilterResult | ReflectionAccessFilterHelper.getFilterResult | ok | ok |
| 3234 | type | src/main/java/com/example/Main.java:263 | `TestExecutor.run(` | TestExecutor.run | TestExecutor.run | ok | ok |
| 2223 | type | src/main/java/com/google/gson/internal/reflect/ReflectionHelper.java:54 | `return "\nSee " + TroubleshootingGuide.createUrl(troubleshootingId);` | TroubleshootingGuide.createUrl | TroubleshootingGuide.createUrl | ok | ok |
| 2711 | type | src/main/java/com/google/gson/metrics/BagOfPrimitives.java:87 | `&& Objects.equal(stringValue, that.stringValue);` | ext | ext | ok | ok |
| 2832 | type | src/main/java/com/google/gson/protobuf/LegacyProtoTypeAdapterFactory.java:162 | `Descriptor descriptor = DEFAULT_INSTANCE_CACHE.get(messageClass).getDe` | ext | ext | ok | ok |
| 1190 | type | src/main/java/com/google/gson/internal/bind/JavaTimeTypeAdapterFactory.java:238 | `return OffsetDateTime.of(` | ext | ext | ok | ok |
| 1140 | type | src/main/java/com/google/gson/internal/bind/JavaTimeTypeAdapterFactory.java:129 | `return LocalDate.of(` | ext | ext | ok | ok |
| 30 | type | src/main/java/com/google/gson/typeadapters/PriorityQueueTypeAdapterFactory.java:108 | `Arrays.sort(elements);` | ext | ext | ok | wrong |
| 1221 | type | src/main/java/com/google/gson/internal/bind/JavaTimeTypeAdapterFactory.java:300 | `return Period.of(toIntExact(values[0]), toIntExact(values[1]), toIntEx` | ext | ext | ok | ok |
| 1231 | type | src/main/java/com/google/gson/internal/bind/JavaTimeTypeAdapterFactory.java:326 | `return YearMonth.of(toIntExact(values[0]), toIntExact(values[1]));` | ext | ext | ok | ok |
| 3076 | type | src/main/java/com/google/gson/protobuf/ProtoTypeAdapter.java:339 | `(TypeToken<? extends List<?>>) TypeToken.of(protoArrayField.getGeneric` | ext | ext | ok | ok |

Held-out:

| # | form | site | call | resolver B | truth | B | A |
|---|---|---|---|---|---|---|---|
| 234 | bare | src/main/java/com/google/gson/Gson.java:642 | `JsonWriter jsonWriter = newJsonWriter(Streams.writerForAppendable(writ` | Gson.newJsonWriter | Gson.newJsonWriter | ok | missed |
| 2334 | bare | src/main/java/com/google/gson/reflect/TypeToken.java:177 | `return isAssignableFrom((Type) cls);` | TypeToken.isAssignableFrom | TypeToken.isAssignableFrom | ok | missed |
| 1469 | bare | src/main/java/com/google/gson/internal/bind/JsonTreeReader.java:222 | `expect(JsonToken.BOOLEAN);` | JsonTreeReader.expect | JsonTreeReader.expect | ok | missed |
| 2600 | bare | src/main/java/com/google/gson/stream/JsonWriter.java:229 | `setFormattingStyle(FormattingStyle.COMPACT);` | JsonWriter.setFormattingStyle | JsonWriter.setFormattingStyle | ok | missed |
| 2410 | bare | src/main/java/com/google/gson/stream/JsonReader.java:624 | `int c = nextNonWhitespace(true);` | JsonReader.nextNonWhitespace | JsonReader.nextNonWhitespace | ok | missed |
| 2992 | bare | src/main/java/com/google/gson/protobuf/LegacyProtoTypeAdapterFactory.java:575 | `writeFieldName(out, entry.getField(keyFieldDescriptor).toString());` | Adapter.writeFieldName | Adapter.writeFieldName | ok | missed |
| 2452 | bare | src/main/java/com/google/gson/stream/JsonReader.java:1014 | `result = nextQuotedValue('"');` | JsonReader.nextQuotedValue | JsonReader.nextQuotedValue | ok | missed |
| 3192 | bare | src/main/java/com/example/Main.java:121 | `() -> toJson(gson, new ClassWithSerializedName(2)));` | Main.toJson | Main.toJson | ok | missed |
| 214 | bare | src/main/java/com/google/gson/Gson.java:408 | `return getAdapter(TypeToken.get(type));` | Gson.getAdapter | Gson.getAdapter | ok | missed |
| 3189 | bare | src/main/java/com/example/Main.java:111 | `fromJson(gson, "{\"myField\": 3}", ClassWithNamedFields.class);` | Main.fromJson | Main.fromJson | ok | missed |
| 2406 | bare | src/main/java/com/google/gson/stream/JsonReader.java:558 | `p = doPeek();` | JsonReader.doPeek | JsonReader.doPeek | ok | missed |
| 2331 | bare | src/main/java/com/google/gson/reflect/TypeToken.java:146 | `verifyNoTypeVariable(bound);` | TypeToken.verifyNoTypeVariable | TypeToken.verifyNoTypeVariable | ok | missed |
| 2425 | bare | src/main/java/com/google/gson/stream/JsonReader.java:696 | `checkLenient();` | JsonReader.checkLenient | JsonReader.checkLenient | ok | missed |
| 1457 | bare | src/main/java/com/google/gson/internal/bind/JsonTreeReader.java:187 | `"Expected " + expected + " but was " + peek() + locationString());` | JsonTreeReader.peek | JsonTreeReader.peek | ok | missed |
| 3246 | type | src/main/java/com/example/Main.java:304 | `TestExecutor.run(` | TestExecutor.run | TestExecutor.run | ok | ok |
| 375 | type | src/main/java/com/google/gson/GsonBuilder.java:952 | `factories.add(TypeAdapters.newFactory(double.class, Double.class, doub` | TypeAdapters.newFactory | TypeAdapters.newFactory | ok | missed |
| 2383 | type | src/main/java/com/google/gson/reflect/TypeToken.java:415 | `if (GsonTypes.requiresOwnerType(rawType)) {` | GsonTypes.requiresOwnerType | GsonTypes.requiresOwnerType | ok | ok |
| 721 | type | src/main/java/com/google/gson/internal/Excluder.java:223 | `&& ReflectionHelper.isAnonymousOrNonStaticLocal(clazz)) {` | ReflectionHelper.isAnonymousOrNonStaticLocal | ReflectionHelper.isAnonymousOrNonStaticLocal | ok | ok |
| 3242 | type | src/main/java/com/example/Main.java:289 | `TestExecutor.run(` | TestExecutor.run | TestExecutor.run | ok | ok |
| 1083 | type | src/main/java/com/google/gson/internal/bind/DefaultDateTypeAdapter.java:133 | `if (JavaVersion.isJava9OrLater()) {` | JavaVersion.isJava9OrLater | JavaVersion.isJava9OrLater | ok | ok |
| 110 | type | src/main/java/com/google/gson/typeadapters/UtcDateTypeAdapter.java:124 | `String strValue = Integer.toString(value);` | ext | ext | ok | ok |
| 2829 | type | src/main/java/com/google/gson/protobuf/LegacyProtoTypeAdapterFactory.java:146 | `if (!SUPPORTED_FIELD_NAMING_POLICIES.contains(fieldNamingPolicy)) {` | ext | ext | ok | ok |
| 1046 | type | src/main/java/com/google/gson/internal/bind/ArrayTypeAdapter.java:160 | `writeElement(out, Array.get(array, i));` | ext | ext | ok | wrong |
| 1029 | type | src/main/java/com/google/gson/internal/bind/ArrayTypeAdapter.java:97 | `E[] array = (E[]) Array.newInstance(componentType, size);` | ext | ext | ok | wrong |
| 3265 | type | src/main/java/com/example/TestExecutor.java:32 | `return Optional.of(t)` | ext | ext | ok | ok |
| 2855 | type | src/main/java/com/google/gson/protobuf/LegacyProtoTypeAdapterFactory.java:210 | `Message defaultInstance = DEFAULT_INSTANCE_CACHE.get(messageClass);` | ext | ext | ok | ok |
| 1210 | type | src/main/java/com/google/gson/internal/bind/JavaTimeTypeAdapterFactory.java:279 | `return OffsetTime.of(` | ext | ext | ok | ok |

### Kotlin (50, then held-out)

| # | form | site | call | resolver B | truth | B | A |
|---|---|---|---|---|---|---|---|
| 2472 | bare | src/nativeMain/kotlin/okio/FileSink.kt:51 | `variantFwrite(pinned.addressOf(cursor.start), attemptCount.toUInt(), f` | variantFwrite | variantFwrite | ok | ok |
| 2736 | bare | src/nonJvmMain/kotlin/okio/RealBufferedSource.kt:55 | `actual override fun read(sink: Buffer, byteCount: Long): Long = common` | commonRead | commonRead | ok | missed |
| 2621 | bare | src/nonJvmMain/kotlin/okio/Buffer.kt:191 | `actual override fun writeByte(b: Int): Buffer = commonWriteByte(b)` | commonWriteByte | commonWriteByte | ok | missed |
| 3002 | bare | src/zlibMain/kotlin/okio/internal/ZipFiles.kt:308 | `val diskWithCentralDir = readShortLe().toInt() and 0xffff` | BufferedSource.readShortLe | BufferedSource.readShortLe | ok | missed |
| 448 | bare | src/appleMain/kotlin/okio/SegmentedByteString.kt:69 | `): Boolean = commonRangeEquals(offset, other, otherOffset, byteCount)` | commonRangeEquals | commonRangeEquals | ok | missed |
| 1149 | bare | src/commonMain/kotlin/okio/internal/RealBufferedSink.kt:110 | `emitCompleteSegments()` | RealBufferedSink.emitCompleteSegments | RealBufferedSink.emitCompleteSegments | ok | missed |
| 411 | bare | src/wasmWasiMain/kotlin/okio/WasiFileSystem.kt:471 | `val (preopen, relativePath) = preopenForPath(path)` | WasiFileSystem.preopenForPath | WasiFileSystem.preopenForPath | ok | missed |
| 1608 | bare | src/jvmMain/kotlin/okio/Buffer.kt:510 | `commonWrite(source, byteCount)` | commonWrite | commonWrite | ok | missed |
| 2716 | bare | src/nonJvmMain/kotlin/okio/RealBufferedSink.kt:53 | `actual override fun writeUtf8CodePoint(codePoint: Int) = commonWriteUt` | commonWriteUtf8CodePoint | commonWriteUtf8CodePoint | ok | missed |
| 1479 | bare | src/jvmMain/kotlin/okio/AsyncTimeout.kt:210 | `internal fun 'access$newTimeoutException'(cause: IOException?) = newTi` | AsyncTimeout.newTimeoutException | AsyncTimeout.newTimeoutException | ok | missed |
| 1578 | bare | src/jvmMain/kotlin/okio/Buffer.kt:417 | `actual override fun readFully(sink: ByteArray) = commonReadFully(sink)` | commonReadFully | commonReadFully | ok | missed |
| 770 | bare | src/commonMain/kotlin/okio/internal/Buffer.kt:318 | `val s = readByte() and 0xff shl 8 or (readByte() and 0xff)` | Buffer.readByte | Buffer.readByte | ok | missed |
| 2394 | bare | src/mingwX64Main/kotlin/okio/WindowsPosixVariant.kt:176 | `throw lastErrorToIOException()` | lastErrorToIOException | lastErrorToIOException | ok | ok |
| 1158 | bare | src/commonMain/kotlin/okio/internal/RealBufferedSink.kt:130 | `return emitCompleteSegments()` | RealBufferedSink.emitCompleteSegments | RealBufferedSink.emitCompleteSegments | ok | missed |
| 1518 | bare | src/jvmMain/kotlin/okio/Buffer.kt:167 | `writeUtf8CodePoint(c)` | Buffer.writeUtf8CodePoint | Buffer.writeUtf8CodePoint | ok | missed |
| 1769 | bare | src/jvmMain/kotlin/okio/InflaterSource.kt:42 | `val bytesInflated = readOrInflate(sink, byteCount)` | InflaterSource.readOrInflate | InflaterSource.readOrInflate | ok | missed |
| 1604 | bare | src/jvmMain/kotlin/okio/Buffer.kt:494 | `val toCopy = minOf(remaining, Segment.SIZE - tail.limit)` | minOf | minOf | ok | missed |
| 1661 | bare | src/jvmMain/kotlin/okio/Buffer.kt:670 | `commonReadAndWriteUnsafe(unsafeCursor)` | commonReadAndWriteUnsafe | commonReadAndWriteUnsafe | ok | ok |
| 3009 | bare | src/zlibMain/kotlin/okio/internal/ZipFiles.kt:328 | `val diskNumber = readIntLe()` | BufferedSource.readIntLe | BufferedSource.readIntLe | ok | missed |
| 2871 | bare | src/wasmMain/kotlin/okio/FileSystem.kt:86 | `actual fun createDirectories(dir: Path, mustCreate: Boolean): Unit = c` | commonCreateDirectories | commonCreateDirectories | ok | ok |
| 1022 | bare | src/commonMain/kotlin/okio/internal/FileSystem.kt:59 | `createDirectory(toCreate)` | FileSystem.createDirectory | FileSystem.createDirectory | ok | missed |
| 2615 | bare | src/nonJvmMain/kotlin/okio/Buffer.kt:176 | `commonWriteUtf8(string, beginIndex, endIndex)` | commonWriteUtf8 | commonWriteUtf8 | ok | missed |
| 519 | bare | src/commonMain/kotlin/okio/FileHandle.kt:341 | `val readByteCount = protectedRead(` | FileHandle.protectedRead | FileHandle.protectedRead | ok | missed |
| 316 | bare | src/wasmWasiMain/kotlin/okio/FileSource.kt:90 | `fdClose(fd)` | fdClose | fdClose | ok | ok |
| 741 | bare | src/commonMain/kotlin/okio/Util.kt:78 | `internal inline infix fun Byte.and(other: Long): Long = toLong() and o` | ext | ext | ok | ok |
| 496 | bare | src/commonMain/kotlin/okio/FileHandle.kt:173 | `require(source is FileHandleSource && source.fileHandle === this) {` | ext | ext | ok | ok |
| 1903 | bare | src/jvmMain/kotlin/okio/NioFileSystemWrappingFileSystem.kt:135 | `if (!mustExist) add(StandardOpenOption.CREATE)` | ext | ext | ok | ok |
| 1767 | this | src/jvmMain/kotlin/okio/HashingSource.kt:71 | `val result = super.read(sink, byteCount)` | ForwardingSource.read | ForwardingSource.read | ok | missed |
| 1826 | this | src/jvmMain/kotlin/okio/JvmOkio.kt:204 | `fun Sink.cipherSink(cipher: Cipher): CipherSink = CipherSink(this.buff` | buffer | buffer | ok | missed |
| 1451 | this | src/jvmMain/kotlin/okio/AsyncTimeout.kt:85 | `super.cancel()` | Timeout.cancel | Timeout.cancel | ok | missed |
| 2207 | this | src/jvmMain/kotlin/okio/Timeout.kt:303 | `this.timeout(minTimeout(other.timeoutNanos(), this.timeoutNanos()), Ti` | Timeout.timeoutNanos | Timeout.timeoutNanos | ok | missed |
| 2211 | this | src/jvmMain/kotlin/okio/Timeout.kt:308 | `this.deadlineNanoTime(Math.min(this.deadlineNanoTime(), other.deadline` | Timeout.deadlineNanoTime | Timeout.deadlineNanoTime | ok | missed |
| 1504 | this | src/jvmMain/kotlin/okio/Buffer.kt:97 | `this@Buffer.write(data, offset, byteCount)` | Buffer.write | Buffer.write | ok | missed |
| 2223 | this | src/jvmMain/kotlin/okio/Timeout.kt:325 | `this.timeout(originalTimeout, TimeUnit.NANOSECONDS)` | Timeout.timeout | Timeout.timeout | ok | missed |
| 1987 | this | src/jvmMain/kotlin/okio/Pipe.kt:222 | `this.timeout().intersectWith(this@Pipe.sink.timeout()) { this.block() ` | Sink.timeout | Sink.timeout | ok | missed |
| 1520 | this | src/jvmMain/kotlin/okio/Buffer.kt:200 | `return this@Buffer.read(sink, offset, byteCount)` | Buffer.read | Buffer.read | ok | missed |
| 592 | this | src/commonMain/kotlin/okio/Okio.kt:129 | `val result = super.read(sink, toRead)` | ForwardingSource.read | ForwardingSource.read | ok | missed |
| 588 | this | src/commonMain/kotlin/okio/Okio.kt:68 | `this?.close()` | ext | ext | ok | ok |
| 2683 | type | src/nonJvmMain/kotlin/okio/HashingSink.kt:80 | `actual fun hmacSha1(sink: Sink, key: ByteString) = HashingSink(sink, H` | Hmac.sha1 | Hmac.sha1 | ok | missed |
| 638 | type | src/commonMain/kotlin/okio/Segment.kt:132 | `prefix = SegmentPool.take()` | SegmentPool.take | SegmentPool.take | ok | missed |
| 2660 | type | src/nonJvmMain/kotlin/okio/Buffer.kt:281 | `actual fun hmacSha512(key: ByteString) = digest(Hmac.sha512(key))` | Hmac.sha512 | Hmac.sha512 | ok | missed |
| 1706 | type | src/jvmMain/kotlin/okio/DeflaterSink.kt:50 | `SegmentPool.recycle(head)` | SegmentPool.recycle | SegmentPool.recycle | ok | missed |
| 2288 | type | src/jvmMain/kotlin/okio/internal/ResourceFileSystem.kt:129 | `val relativePath = ROOT.resolve(file).relativeTo(ROOT)` | ext | Path.resolve | missed | missed |
| 1806 | type | src/jvmMain/kotlin/okio/JvmOkio.kt:65 | `SegmentPool.recycle(head)` | SegmentPool.recycle | SegmentPool.recycle | ok | missed |
| 1694 | type | src/jvmMain/kotlin/okio/CipherSink.kt:142 | `SegmentPool.recycle(s)` | SegmentPool.recycle | SegmentPool.recycle | ok | missed |
| 2690 | type | src/nonJvmMain/kotlin/okio/HashingSource.kt:84 | `actual fun hmacSha1(source: Source, key: ByteString) = HashingSource(s` | Hmac.sha1 | Hmac.sha1 | ok | missed |
| 2658 | type | src/nonJvmMain/kotlin/okio/Buffer.kt:278 | `actual fun hmacSha256(key: ByteString) = digest(Hmac.sha256(key))` | Hmac.sha256 | Hmac.sha256 | ok | missed |
| 647 | type | src/commonMain/kotlin/okio/TypedOptions.kt:47 | `val options = Options.of(*Array(list.size) { encode(list[it]) })` | Options.of | Options.of | ok | missed |
| 2932 | type | src/zlibMain/kotlin/okio/ZipFileSystem.kt:45 | `return ROOT.resolve(path, normalize = true)` | ext | Path.resolve | missed | missed |
| 807 | type | src/commonMain/kotlin/okio/internal/Buffer.kt:567 | `tail = tail.push(SegmentPool.take()) // Append a new empty segment to ` | SegmentPool.take | SegmentPool.take | ok | missed |
| 805 | type | src/commonMain/kotlin/okio/internal/Buffer.kt:558 | `val result = SegmentPool.take() // Acquire a first segment.` | SegmentPool.take | SegmentPool.take | ok | missed |
| 2684 | type | src/nonJvmMain/kotlin/okio/HashingSink.kt:83 | `actual fun hmacSha256(sink: Sink, key: ByteString) = HashingSink(sink,` | Hmac.sha256 | Hmac.sha256 | ok | missed |
| 2692 | type | src/nonJvmMain/kotlin/okio/HashingSource.kt:90 | `actual fun hmacSha512(source: Source, key: ByteString) = HashingSource` | Hmac.sha512 | Hmac.sha512 | ok | missed |
| 72 | type | src/main/kotlin/okio/assetfilesystem/AssetFileSystem.kt:50 | `private fun canonicalizeInternal(path: Path) = ROOT.resolve(path, norm` | ext | Path.resolve | missed | missed |
| 1885 | type | src/jvmMain/kotlin/okio/NioFileSystemWrappingFileSystem.kt:84 | `FileChannel.open(file.resolve(), StandardOpenOption.READ)` | ext | ext | ok | wrong |
| 1893 | type | src/jvmMain/kotlin/okio/NioFileSystemWrappingFileSystem.kt:104 | `FileChannel.open(file.resolve(), *openOptions.toTypedArray())` | ext | ext | ok | wrong |
| 1942 | type | src/jvmMain/kotlin/okio/Path.kt:102 | `fun toNioPath(): NioPath = Paths.get(toString())` | ext | ext | ok | ok |
| 2364 | type | src/mingwX64Main/kotlin/okio/WindowsFileHandle.kt:167 | `return (HighPart.toLong() shl 32) + (LowPart.toLong() and 0xffffffffL)` | ext | ext | ok | wrong |
| 2302 | type | src/jvmMain/kotlin/okio/internal/ResourceFileSystem.kt:195 | `val path = File(URI.create(urlString.substring("jar:".length, suffixSt` | ext | ext | ok | wrong |
| 2365 | type | src/mingwX64Main/kotlin/okio/WindowsFileHandle.kt:167 | `return (HighPart.toLong() shl 32) + (LowPart.toLong() and 0xffffffffL)` | ext | ext | ok | wrong |

Held-out:

| # | form | site | call | resolver B | truth | B | A |
|---|---|---|---|---|---|---|---|
| 1321 | bare | src/commonMain/kotlin/okio/internal/SegmentedByteString.kt:200 | `forEachSegment(offset, offset + byteCount) { data, offset, byteCount -` | forEachSegment | forEachSegment | ok | missed |
| 41 | bare | src/main/kotlin/platforms.kt:25 | `configureOrCreateWasmPlatform()` | configureOrCreateWasmPlatform | configureOrCreateWasmPlatform | ok | ok |
| 2655 | bare | src/nonJvmMain/kotlin/okio/Buffer.kt:275 | `actual fun hmacSha1(key: ByteString) = digest(Hmac.sha1(key))` | Buffer.digest | Buffer.digest | ok | missed |
| 1575 | bare | src/jvmMain/kotlin/okio/Buffer.kt:409 | `actual override fun readByteArray() = commonReadByteArray()` | commonReadByteArray | commonReadByteArray | ok | missed |
| 1944 | bare | src/jvmMain/kotlin/okio/Path.kt:104 | `actual override fun compareTo(other: Path): Int = commonCompareTo(othe` | commonCompareTo | commonCompareTo | ok | missed |
| 1145 | bare | src/commonMain/kotlin/okio/internal/RealBufferedSink.kt:90 | `return emitCompleteSegments()` | RealBufferedSink.emitCompleteSegments | RealBufferedSink.emitCompleteSegments | ok | missed |
| 2195 | bare | src/jvmMain/kotlin/okio/Timeout.kt:255 | `val hasDeadline = hasDeadline()` | Timeout.hasDeadline | Timeout.hasDeadline | ok | missed |
| 2880 | bare | src/zlibMain/kotlin/okio/GzipSink.kt:98 | `writeFooter()` | GzipSink.writeFooter | GzipSink.writeFooter | ok | missed |
| 904 | bare | src/commonMain/kotlin/okio/internal/Buffer.kt:1113 | `val tail = writableSegment(2)` | Buffer.writableSegment | Buffer.writableSegment | ok | missed |
| 364 | bare | src/wasmWasiMain/kotlin/okio/WasiFileSystem.kt:209 | `val fd = pathOpen(` | WasiFileSystem.pathOpen | WasiFileSystem.pathOpen | ok | missed |
| 2724 | bare | src/nonJvmMain/kotlin/okio/RealBufferedSink.kt:63 | `actual override fun writeInt(i: Int) = commonWriteInt(i)` | commonWriteInt | commonWriteInt | ok | missed |
| 399 | bare | src/wasmWasiMain/kotlin/okio/WasiFileSystem.kt:410 | `var errno = path_unlink_file(` | path_unlink_file | path_unlink_file | ok | ok |
| 1791 | bare | src/jvmMain/kotlin/okio/JvmFileHandle.kt:30 | `protectedWrite(currentSize, ByteArray(delta.toInt()), 0, delta.toInt()` | JvmFileHandle.protectedWrite | JvmFileHandle.protectedWrite | ok | missed |
| 335 | bare | src/wasmWasiMain/kotlin/okio/WasiFileHandle.kt:92 | `val errno = fd_pwrite(` | fd_pwrite | fd_pwrite | ok | ok |
| 1350 | bare | src/hashFunctions/kotlin/okio/internal/Md5.kt:53 | `processChunk(unprocessed, 0)` | Md5.processChunk | Md5.processChunk | ok | missed |
| 1455 | bare | src/jvmMain/kotlin/okio/AsyncTimeout.kt:105 | `val timeoutNanos = timeoutNanos()` | Timeout.timeoutNanos | Timeout.timeoutNanos | ok | missed |
| 220 | bare | src/commonMain/kotlin/okio/NodeJsFileHandle.kt:52 | `val writtenByteCount = writeSync(` | writeSync | writeSync | ok | missed |
| 1969 | bare | src/jvmMain/kotlin/okio/Pipe.kt:124 | `delegate?.forward { close() }` | Pipe.close | Sink.close | wrong | missed |
| 1031 | bare | src/commonMain/kotlin/okio/internal/FileSystem.kt:86 | `delete(toDelete, mustExist = mustExist && !iterator.hasNext())` | FileSystem.delete | FileSystem.delete | ok | missed |
| 387 | bare | src/wasmWasiMain/kotlin/okio/WasiFileSystem.kt:365 | `val errno = path_create_directory(` | path_create_directory | path_create_directory | ok | ok |
| 2988 | bare | src/zlibMain/kotlin/okio/internal/ZipFiles.kt:220 | `val requiredZip64ExtraSize = run {` | ext | ext | ok | ok |
| 804 | bare | src/commonMain/kotlin/okio/internal/Buffer.kt:555 | `require(minimumCapacity >= 1 && minimumCapacity <= Segment.SIZE) { "un` | Buffer.require | ext | wrong | ok |
| 781 | type | src/commonMain/kotlin/okio/internal/Buffer.kt:364 | `SegmentPool.recycle(segment)` | SegmentPool.recycle | SegmentPool.recycle | ok | missed |
| 793 | type | src/commonMain/kotlin/okio/internal/Buffer.kt:431 | `SegmentPool.recycle(head)` | SegmentPool.recycle | SegmentPool.recycle | ok | missed |
| 785 | type | src/commonMain/kotlin/okio/internal/Buffer.kt:402 | `SegmentPool.recycle(segment)` | SegmentPool.recycle | SegmentPool.recycle | ok | missed |
| 2271 | type | src/jvmMain/kotlin/okio/internal/ResourceFileSystem.kt:65 | `return ROOT.resolve(path, normalize = true)` | ext | Path.resolve | missed | missed |
