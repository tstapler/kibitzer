# Spike T3.2a: field-access recall and precision for TypeScript, JavaScript, Python, Java, Kotlin

Task T3.2a of [`plan.md`](../plan.md) (Story 3.2). Report only; no checker or extractor code changed.

## Verdict

| Language | Methods | Fields read or written (hand-labeled) | Recorded and correct | Recall (bar 80%) | Precision (bar 90%) | Verdict |
|---|---|---|---|---|---|---|
| TypeScript | 30 | 47 | 46 | 98% | 46/46 = 100% | GO |
| JavaScript | 30 | 56 | 54 | 96% | 54/54 = 100% | GO |
| Python | 30 | 35 | 26 | 74% | 26/26 = 100% | NO-GO as measured; conditional GO (below) |
| Java | 30 | 23 | 23 | 100% | 23/23 = 100% | GO |
| Kotlin | 30 | 50 | 44 | 88% | 44/44 = 100% | GO |

T3.2b (TS/JS), T3.2d (Java/Kotlin) may run. Plan row T3.2c runs only "on T3.2a GO for Python", so as measured it does not
run. Recommending that it run anyway with added scope (below) changes that gate; that is an owner decision, not a spike outcome.
All nine Python misses are attributes that the method's own class does not declare, so a Python port needs inherited-attribute
resolution in scope (`resolve_promoted_field_accesses` in `src/arch_model.rs` is the Go precedent) and a re-measurement
before it is scheduled. Without base-class resolution the Python recall bar fails.

Plan row T4.1g (`lcom` per language) depends on T3.2a. It is unblocked for TS, JS, Java and Kotlin; for Python it inherits the
T3.2c outcome and waits for the re-measurement.

## Method

Same gate as [`docs/rust-parity.md`](../../../../docs/rust-parity.md) ("field_accesses consumer audit", Story 7.3 hand check): sample
methods with bodies, list by hand the fields each reads or writes through the receiver, and compare with what the
candidate rule records. Recall = correct recorded / hand-labeled; precision = correct recorded / recorded. Counting is per
(method, field) pair.

- **Sampling**: for each language one repo from [`docs/backtest-repos.md`](../../../../docs/backtest-repos.md), tracked files with the
  language extension, excluding paths matching `test|spec|node_modules|fixtures|generated|.d.ts|/out/|vendor|example|sample`.
  Files shuffled with `random.Random(20261229)`; walking the shuffled list, one method per file (chosen with the same RNG)
  from files that have a class, until 30. A method qualifies at 4 to 30 lines; Python methods must take `self`. Methods include
  constructors and getters and may be inside nested or anonymous classes. The length cap and one-per-file rule bias toward
  small methods.
- **Labeling**: by the spike author reading each method and a class member outline (not the rule output) and, where a field
  could be inherited or shadowed, grepping the repo. Author-read, not independent, same as the Rust check.
- **Truth definition**: an instance data member of the method's class or an ancestor read or written through the receiver
  (`this`, `self`, or an unqualified name in Java and Kotlin). Not counted: method calls, getters and `@property`/`cached_property`
  (not fields), Java `static` and Kotlin `companion` members, captured locals, reflection (`getattr(self, name)`), and
  subscripts on `self`.
- **Candidate rule under test** (what T3.2b-d would implement, applied with tree-sitter on the sampled files, grammar versions
  matching `Cargo.toml` except Kotlin; see Limits). Declared fields:
  TS class fields and constructor parameter properties; JS class fields plus `this.x =` in the constructor; Python class-level assignments
  and `self.x =` in any method of the class; Java non-static `field_declaration`s; Kotlin primary-constructor `val`/`var` and body
  properties. Recorded access: `this.x` / `self.x` that is not a call's callee, and, for Java and Kotlin only, an unqualified
  identifier equal to a declared field and not a parameter or local of the method. Nested classes are not entered; in TS/JS nested
  non-arrow functions are not entered. An access is recorded only if the name is a declared field of the class.
- **Not tested**: aliases (`const self = this`), destructuring of `this`, a field read through another instance
  (`other.x`), writes through `setattr`.

## Findings

- Java and Kotlin need the unqualified-name rule: with `this.x` only, recall was 0/23 (Java) and 1/50 (Kotlin) on the same samples.
  The shadowing guard (parameter and local names) was exercised in `EnableFlag.ensureEnabled` (parameter `featureName` shadows
  a field) and produced no false positive.
- Precision was 100% everywhere, but it rests on 23 to 54 recorded pairs per language and a rule that only records names it
  can match to a declaration; the sample had few shadowing shapes beyond the one above. It clears the 90% bar; it does not bound it tightly.
- Methods with at least one hand-labeled access: TypeScript 23, JavaScript 21, Python 20, Java 14, Kotlin 17 (of 30 each); the rest
  are static, delegating or call-only methods and test precision only.
- All 18 misses (1 + 2 + 9 + 0 + 6):
  - TypeScript (1): `_fileService`, read in a subclass but declared in the base class.
  - JavaScript (2): `this[originalBaseConfig]` (computed symbol key) and `this.emitWarning(...)` (a field holding a function, skipped
    as a call's callee).
  - Python (9): `_meta` (set by the model metaclass) and `title` (declared only in subclasses of a mixin) have no declaration in any
    ancestor; seven are declared in an ancestor (`_cs`, `data`, `name`, `_cull_frequency`, `limit_value`, `query`, `error_messages`;
    each confirmed by grepping the ancestor for `self.x =`). Of the 26 accesses to attributes the class itself declares, all 26 were
    recorded. The sample comes from one inheritance-heavy repo (Django); no second Python repo was sampled.
  - Java (0).
  - Kotlin (6): five properties declared in a base class (`visibility`, `label`, `family`, `port`, `environment`) and one
    string-template shorthand (`"$receiveCapacity"`), which the grammar used here lexes as plain string text.
- Inherited-attribute misses (13 pairs: 1 TS, 7 Python, 5 Kotlin) are the common failure. TypeScript, JavaScript and Kotlin still clear
  80% with them counted as misses; Python does not. This matches the Rust check, which counted fields of foreign types as misses.

## Consequences for the plan

- T3.2b (TS/JS) and T3.2d (Java/Kotlin) are unblocked. Java and Kotlin must include the unqualified-name rule with a
  parameter/local shadowing guard; a `this.x`-only extractor is useless there.
- If the owner chooses to schedule T3.2c (Python), it should add resolution of attributes through resolved `Extends` edges in
  `type_edges` (what `resolve_promoted_field_accesses`, `src/arch_model.rs:959`, walks for Go embedding; not the `resolved_extends`
  helper in `src/hierarchy_checks.rs:25`) as part of the task, then re-measure on a fresh 30-method sample, ideally from a second repo (the backtest list has
  `home-assistant/core`), before it counts as GO.
- Cross-check of plan line references against `origin/master` at `4219650f` (the plan itself is not edited here): `field_access_supports`
  is at `src/symbol_extract.rs:1741` (plan: `:1715`), `extract_struct_field_types_for_file` at `:1691` (plan: `:1676`), and the default
  whole-repo entries `extract-superclass`, `push-down-field` and `pull-up-field` at `src/config.rs:1147`, `:1150` and `:1153` (plan T3.2b-d
  and T3.6c: `:1135`, `:1138`, `:1141`; plan T3.4a: `hierarchy_checks()` at `:1132-1141`, now `:1144-1153`). That is seven stale numbers.

## Limits

- One repo per language, one labeler, 30 methods each; the counts are small and the 100% precision figures are weak evidence.
  The rule records a name only if it matches a declared field, so precision can only fail through mis-attribution (a shadowing name),
  which makes it close to tautological as defined. Untested shapes: a lambda parameter or local shadowing a field in Java and
  Kotlin, the shape most likely to yield a false positive. T3.2b/T3.2d tests must cover it.
- The rule was run through the Python `tree-sitter` bindings, not a Rust implementation. Grammar versions: TypeScript 0.23.2, JavaScript
  0.23.1, Python 0.23.6, Java 0.23.5 match `Cargo.toml`; Kotlin is PyPI `tree-sitter-kotlin` 1.2.0 against the crate
  `tree-sitter-kotlin-ng` 1.1.0, so the string-template miss may not reproduce in the crate (UNVERIFIED).
- Sampled commits are the local clones, not the pins in `docs/backtest-repos.md`: vscode `7a332eb7d3252ea89dbfa4bbc257a8e30237019d`,
  eslint `5abf6a2ed7588e9145fc7bcf46c3e731bcfdf1da`, django `bb4be85f88aa6535bcebf2cf2f7ea5661d8b45b5`, cassandra
  `c1030321071ab9f10b2f19d63087ab9313035001`, ktor `9114b4f6d02a7ada26502525c3a144e9742e5e83`. The sampling and rule scripts were not
  committed and could not be recovered, so the 30-method samples cannot be regenerated from the seed and the numbers cannot be
  reproduced; the 150 `path:line` entries below and the rule description above are the only record, and can be re-labeled.

## Sampled inputs

Repos: `microsoft/vscode` (TypeScript), `eslint/eslint` (JavaScript), `django/django` (Python), `apache/cassandra` (Java),
`ktorio/ktor` (Kotlin). Each entry is `path:first-last line` of the sampled method.

<details><summary>typescript (30)</summary>

- `src/vs/platform/terminal/node/terminalContrib/autoReplies/terminalAutoResponder.ts:28-57`
- `src/vs/workbench/api/node/extHostDiskFileSystemProvider.ts:16-25`
- `src/vs/workbench/contrib/terminalContrib/chatAgentTools/browser/tools/task/getTaskOutputTool.ts:63-81`
- `src/vs/workbench/contrib/url/browser/trustedDomainsFileSystemProvider.ts:138-144`
- `src/vs/editor/common/model/textModelText.ts:24-28`
- `extensions/copilot/src/extension/inlineEdits/vscode-node/inlineEditModel.ts:33-53`
- `src/vs/workbench/contrib/comments/browser/commentThreadAdditionalActions.ts:52-74`
- `src/vs/platform/agentHost/node/agentHostChangesetStateCache.ts:73-77`
- `extensions/markdown-language-features/src/markdownExtensions.ts:369-383`
- `src/vs/base/browser/ui/findinput/replaceInput.ts:254-257`
- `src/vs/workbench/contrib/notebook/common/model/notebookMetadataTextModel.ts:74-87`
- `src/vs/base/common/observableInternal/observables/derivedImpl.ts:73-83`
- `src/vs/platform/userDataSync/common/userDataSyncStoreService.ts:326-335`
- `extensions/typescript-language-features/src/ui/largeProjectStatus.ts:21-27`
- `src/vs/workbench/contrib/chat/browser/chatDebug/agentHostUsageSidecar.ts:413-417`
- `src/vs/editor/contrib/inlayHints/browser/inlayHintsController.ts:460-474`
- `src/vs/platform/quickinput/browser/quickInputController.ts:900-904`
- `src/vs/workbench/services/workingCopy/common/workingCopyHistoryTracker.ts:185-191`
- `extensions/copilot/src/platform/workspaceRecorder/common/resolvedRecording/documentHistory.ts:141-154`
- `src/vs/sessions/services/sessions/browser/closedItemHistory.ts:162-166`
- `src/vs/workbench/contrib/notebook/browser/view/cellParts/cellOutput.ts:260-271`
- `src/vs/workbench/contrib/chat/browser/attachments/chatContextPickService.ts:118-139`
- `src/vs/workbench/contrib/codeEditor/browser/dictation/editorDictation.ts:391-403`
- `extensions/copilot/src/extension/linkify/vscode-node/symbolLinkifier.ts:98-117`
- `extensions/copilot/src/extension/inlineChat/node/rendererVisualization.ts:51-67`
- `src/vs/platform/browserView/electron-main/browserSessionPermissions.ts:450-459`
- `src/vs/platform/agentHost/node/shared/editArcReporter.ts:275-290`
- `src/vs/workbench/contrib/remote/browser/remoteConnectionHealth.ts:30-44`
- `src/vs/workbench/services/configuration/common/configurationEditing.ts:231-242`
- `src/vs/workbench/contrib/chat/browser/chatDebug/chatDebugCacheExplorerView.ts:666-684`

</details>

<details><summary>javascript (30)</summary>

- `lib/services/suppressions-service.js:265-270`
- `lib/linter/rule-fixer.js:191-196`
- `lib/config/flat-config-array.js:182-202`
- `lib/rules/utils/fix-tracker.js:94-112`
- `lib/linter/code-path-analysis/code-path-analyzer.js:768-786`
- `tools/config-rule.js:374-384`
- `lib/rules/utils/char-source.js:13-16`
- `lib/linter/source-code-traverser.js:153-159`
- `lib/linter/esquery.js:95-113`
- `lib/rules/utils/lazy-loading-rule-map.js:100-104`
- `lib/rules/no-unreachable.js:30-34`
- `lib/linter/file-report.js:611-616`
- `lib/linter/linter.js:1367-1396`
- `lib/services/parser-service.js:32-61`
- `lib/eslint/eslint-helpers.js:127-131`
- `lib/eslint/eslint.js:1435-1439`
- `lib/config/config.js:829-843`
- `lib/config/flat-config-schema.js:303-309`
- `lib/shared/traverser.js:61-69`
- `lib/linter/vfile.js:106-112`
- `lib/languages/js/source-code/token-store/cursors.js:33-36`
- `lib/linter/file-context.js:58-74`
- `lib/linter/source-code-visitor.js:105-113`
- `lib/linter/code-path-analysis/code-path-segment.js:233-259`
- `lib/services/warning-service.js:44-49`
- `lib/linter/code-path-analysis/code-path-state.js:2226-2234`
- `lib/linter/code-path-analysis/id-generator.js:23-26`
- `lib/linter/code-path-analysis/fork-context.js:210-214`
- `lib/services/processor-service.js:93-97`
- `lib/languages/js/source-code/source-code.js:1325-1330`

</details>

<details><summary>python (30)</summary>

- `django/db/models/base.py:1762-1788`
- `django/contrib/auth/forms.py:575-578`
- `django/contrib/gis/gdal/feature.py:115-120`
- `django/contrib/gis/geos/linestring.py:181-186`
- `django/core/exceptions.py:223-226`
- `django/template/loaders/base.py:8-35`
- `django/contrib/auth/views.py:210-215`
- `django/contrib/contenttypes/fields.py:41-48`
- `django/utils/datastructures.py:118-129`
- `django/db/backends/utils.py:56-76`
- `django/utils/html.py:188-191`
- `django/utils/dateformat.py:218-223`
- `django/contrib/postgres/constraints.py:146-151`
- `django/core/cache/backends/locmem.py:92-100`
- `django/db/backends/mysql/client.py:64-72`
- `django/db/utils.py:279-282`
- `django/views/decorators/csrf.py:35-39`
- `django/contrib/contenttypes/apps.py:18-22`
- `django/contrib/gis/db/models/aggregates.py:49-58`
- `django/core/validators.py:524-540`
- `django/db/backends/sqlite3/_functions.py:547-553`
- `django/db/models/functions/datetime.py:247-250`
- `django/templatetags/l10n.py:31-36`
- `django/contrib/postgres/search.py:262-266`
- `django/forms/renderers.py:63-66`
- `django/db/backends/mysql/compiler.py:45-69`
- `django/contrib/postgres/forms/hstore.py:26-49`
- `django/core/files/base.py:65-73`
- `django/contrib/staticfiles/management/commands/runserver.py:11-24`
- `django/contrib/gis/db/backends/postgis/adapter.py:11-25`

</details>

<details><summary>java (30)</summary>

- `src/java/org/apache/cassandra/db/Slices.java:209-216`
- `src/java/org/apache/cassandra/tools/StandaloneSSTableUtil.java:87-96`
- `src/java/org/apache/cassandra/io/sstable/RangeAwareSSTableWriter.java:169-173`
- `src/java/org/apache/cassandra/auth/CassandraRoleManager.java:791-795`
- `src/java/org/apache/cassandra/security/DefaultCryptoProvider.java:58-67`
- `src/java/org/apache/cassandra/index/sasi/Term.java:68-75`
- `src/java/org/apache/cassandra/index/sai/disk/v1/vector/VectorPostings.java:107-110`
- `src/java/org/apache/cassandra/repair/messages/RepairMessage.java:161-164`
- `src/java/org/apache/cassandra/db/marshal/ValueComparators.java:35-42`
- `src/java/org/apache/cassandra/index/accord/RouteSecondaryIndexBuilder.java:99-109`
- `src/java/org/apache/cassandra/service/StartupChecks.java:654-658`
- `src/java/org/apache/cassandra/net/LatencySubscribers.java:52-55`
- `src/java/org/apache/cassandra/cql3/statements/PropertyDefinitions.java:105-116`
- `src/java/org/apache/cassandra/index/sasi/analyzer/AbstractAnalyzer.java:71-76`
- `tools/stress/src/org/apache/cassandra/stress/settings/OptionEnumProbabilities.java:66-70`
- `src/java/org/apache/cassandra/service/accord/serializers/GetDurableBeforeSerializers.java:53-57`
- `src/java/org/apache/cassandra/db/transform/Filter.java:42-48`
- `src/java/org/apache/cassandra/service/writes/thresholds/CoordinatorWriteWarnings.java:50-59`
- `src/java/org/apache/cassandra/utils/binlog/DeletingArchiver.java:80-84`
- `src/java/org/apache/cassandra/net/SharedDefaultFileRegion.java:56-59`
- `src/java/org/apache/cassandra/cql3/functions/masking/HashMaskingFunction.java:119-130`
- `src/java/org/apache/cassandra/db/memtable/TrieMemtable.java:145-151`
- `tools/stress/src/org/apache/cassandra/stress/settings/OptionReplication.java:65-69`
- `src/java/org/apache/cassandra/service/accord/txn/TxnReferenceOperations.java:83-86`
- `src/java/org/apache/cassandra/streaming/management/SessionCompleteEventCompositeData.java:64-79`
- `src/java/org/apache/cassandra/db/AbstractMutationVerbHandler.java:57-76`
- `src/java/org/apache/cassandra/repair/consistent/RepairedState.java:88-95`
- `src/java/org/apache/cassandra/db/guardrails/EnableFlag.java:120-133`
- `src/java/org/apache/cassandra/auth/jmx/AuthenticationProxy.java:148-159`
- `src/java/org/apache/cassandra/service/pager/AggregationQueryPager.java:213-224`

</details>

<details><summary>kotlin (30)</summary>

- `ktor-client/ktor-client-webrtc/ktor-client-webrtc-rs/common/src/io/ktor/client/webrtc/rs/Engine.kt:37-63`
- `ktor-server/ktor-server-plugins/ktor-server-auth/common/src/io/ktor/server/auth/TypedFormAuthConfig.kt:76-83`
- `ktor-shared/ktor-websockets/common/src/io/ktor/websocket/FrameCommon.kt:159-166`
- `ktor-server/ktor-server-netty/jvm/src/io/ktor/server/netty/NettyApplicationResponse.kt:141-151`
- `ktor-server/ktor-server-core/common/src/io/ktor/server/application/PipelineCall.kt:198-202`
- `ktor-server/ktor-server-plugins/ktor-server-compression/jvm/src/io/ktor/server/plugins/compression/Config.kt:140-149`
- `ktor-http/common/src/io/ktor/http/CacheControl.kt:64-68`
- `ktor-server/ktor-server-netty/jvm/src/io/ktor/server/netty/EventLoopGroupProxy.kt:41-58`
- `ktor-client/ktor-client-webrtc/common/src/io/ktor/client/webrtc/WebRtcDataChannel.kt:349-359`
- `ktor-http/common/src/io/ktor/http/CookieUtils.kt:271-275`
- `ktor-network/windows/src/io/ktor/network/util/NativeSocketAddressWindows.kt:66-75`
- `ktor-server/ktor-server-plugins/ktor-server-call-id/common/src/io/ktor/server/plugins/callid/CallId.kt:163-166`
- `ktor-network/posix/src/io/ktor/network/sockets/TCPServerSocketNative.kt:82-97`
- `ktor-server/ktor-server-core/jvm/src/io/ktor/server/config/HoconDecoder.kt:23-38`
- `ktor-server/ktor-server-netty/jvm/src/io/ktor/server/netty/NettyApplicationEngine.kt:551-555`
- `ktor-network/ktor-network-tls/ktor-network-tls-certificates/jvm/src/io/ktor/network/tls/certificates/builders.kt:147-165`
- `ktor-client/ktor-client-apache/jvm/src/io/ktor/client/engine/apache/Apache.kt:40-43`
- `ktor-network/ktor-network-tls/jvm/src/io/ktor/network/tls/platform/PlatformVersion.kt:10-22`
- `ktor-network/jvm/src/io/ktor/network/sockets/SocketOptionsPlatformCapabilities.kt:92-95`
- `ktor-server/ktor-server-tomcat-jakarta/jvm/src/io/ktor/server/tomcat/jakarta/EngineMain.kt:36-44`
- `ktor-server/ktor-server-jetty-jakarta/jvm/src/io/ktor/server/jetty/jakarta/JettyWebsocketConnection.kt:132-137`
- `ktor-server/ktor-server-plugins/ktor-server-sessions/common/src/io/ktor/server/sessions/Cache.kt:69-81`
- `ktor-server/ktor-server-netty/jvm/src/io/ktor/server/netty/NettyDirectEncoder.kt:17-26`
- `ktor-network/ktor-network-tls/jvm/src/io/ktor/network/tls/TLSAlert.kt:88-91`
- `ktor-server/ktor-server-cio/common/src/io/ktor/server/cio/backend/ServerRequestScope.kt:36-44`
- `ktor-server/ktor-server-plugins/ktor-server-default-headers/common/src/io/ktor/server/plugins/defaultheaders/DefaultHeaders.kt:98-106`
- `ktor-server/ktor-server-plugins/ktor-server-auth-oidc/jvm/src/io/ktor/server/auth/oidc/OidcJcaAlgorithms.kt:32-49`
- `ktor-client/ktor-client-plugins/ktor-client-json/common/src/io/ktor/client/plugins/json/JsonContentTypeMatcher.kt:10-17`
- `ktor-server/ktor-server-core/common/src/io/ktor/server/config/ConfigLoaders.kt:55-73`
- `ktor-server/ktor-server-plugins/ktor-server-auth/common/src/io/ktor/server/auth/SessionAuth.kt:110-114`

</details>
