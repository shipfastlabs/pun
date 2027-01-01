# Mago analyzer 1.74.1: maintained patches

## Source

This directory contains the library source and normalized manifest from the published
`mago-analyzer` 1.74.1 package. The package's `.cargo_vcs_info.json` identifies upstream
revision `61b38474881918a984c0a162b1426990e0a790e2`, directory `crates/analyzer`:

<https://github.com/carthage-software/mago/tree/61b38474881918a984c0a162b1426990e0a790e2/crates/analyzer>

The crates.io package checksum is
`35a190d1d24d57a702f93e0eea2b87197246536b2369098c70ee721ecef74b5b`.
`LICENSE-MIT` and `LICENSE-APACHE` come from the same upstream revision.

The copy excludes registry bookkeeping, the package lockfile, upstream test fixtures,
and benchmarks. The manifest removes those test targets and their development dependencies,
except `indoc`, which the inline loop-convergence tests need.
Every sibling `mago-*` dependency remains pinned to `=1.74.1`.
The root manifest patches `mago-analyzer` and `mago-codex`, excluding both directories from Pun's workspace members.

## Superseded by upstream 1.69.0–1.74.1

These patches, or the named parts of them, were removed in the 1.74.1 merge because upstream now ships the behaviour.

- "Templates declared by array keys": `TKeyedArray::specialize()` replaces Pun's `at_key()` and `bound_form()`. The
  passed-to type of an array literal and the entries `isset()` adds stay Pun's.
- `utils/template.rs`: another ancestor that maps the same template. The file is upstream's.
- "An explicit `mixed` casts to an array of explicit `mixed`", its `key_could_be_in_param()` part: upstream's
  `can_be_identical()` accepts a mixed key.

## Mago 1.69.0–1.74.1 changes rejected for PHPStan parity

Checked against PHPStan 2.3.5 with a probe or a PHPStan-derived test in `pun-analyse`.

Expected types:

- `utils/expected_type.rs` (5c23508) is deleted with its calls: it types `new Box(1)` by the type it is written to,
  where PHPStan reports `Box<int>` given for a `Box<int|string>`.
- `invocation/analyzer.rs`, `pad_array_map_callback_type()` (58a229c): PHPStan adds no `null` to callback parameters.
- `invocation/arguments.rs`, closure parameters inside an array argument (2800f4b), `expression/yield.rs`, closure
  hints (f5b3fafd), `statement/function_like/mod.rs`, `hint_returned_closure`: PHPStan types such parameters `mixed`.

Calls and templates:

- `invocation/template_inference.rs`: 4df5385 (PHPStan has `object`) and c14dc1c (`bool`).
- `invocation/post_process.rs`: `remember_method_results()`, since Pun's `stable_method_calls` also hold static calls,
  function calls and native types; `callback_object()`, `forget_variables_bound_into_arguments()` and
  `counts_with_side_effects` (PHPStan keeps what it knows after `array_map([$o, 'touch'], …)`, an array that holds
  `&$v`, and `count($countable)`); `coalesced_default_passes` (`is_string($m ?? 'x')` says nothing about `$m`).
- `invocation/post_process.rs` `is_readonly_property()`, `utils/expression/variable.rs`, `statement/class_like/`: only
  the native modifier counts, as in `MutatingScope::isReadonlyPropertyFetch()`. Upstream's `keeps_its_value()` also
  reads `@readonly` and `@immutable`, which PHPStan forgets after an impure call.
- `resolver/static_method.rs`: 7bdfd83, 85384e6 and 4225afb. `expression/call/method_call.rs`: a8ee2ba (PHPStan still
  narrows the receiver).
- `plugin/libraries/stdlib/array/array_map.rs` (b2dc21b): a `void` callback gives `void` values, not `null`.

Scopes and loops:

- `statement/try.rs`: forgetting members after `finally` (f381dd8, f03dae5).
- `statement/if.rs`: joining a failed `elseif` with every earlier clause (f887715). After an earlier `if` on the same
  variable, `$a` stayed `'bbb'` where all its values were ruled out; PHPStan has `*NEVER*`.
- `statement/loop/do.rs`: analysing `do … while (false)` once (9700e7b, 12b0c21). PHPStan has `int<1, max>` for `$i++`.
- `statement/loop/memo.rs` stays disabled, and the last pass always runs: a reused pass drops Pun's native types, throw
  scopes, variable flow and observations.
- `reconciler/`: narrowing `array-key` loosely compared with a float, the optional `null` key of a negated `isset()`
  (72ffb0d), truncating a list after a missing key, 7d6ee79, and dropping a sole shape in count narrowing.

Expressions:

- `expression/binary/`: `non-decimal-int-string` from a concatenation, `0.0 ** -1` as `INF|-INF`, `never instanceof X` as
  `never`, and `false` for a bool ordered against an enum case (PHPStan has `bool`).
- `expression/array.rs`, `expression/assignment/array_assignment.rs`: key templates kept by a spread or a write,
  renumbered keys as `int<n, max>`, resource keys as `int<1, max>`, dropping objects without `ArrayAccess`.
- `expression/assignment/mod.rs`: an unnamed `@var` typing a destructured value (`mixed`), and `$r = $o->float = 5` as
  `5.0` (`5`). A write through a reference changes the other variable only for a certain alias.

## Mago 1.69.0–1.74.1 merge adaptations

- `external/protocol.rs`: upstream's decimal string flags take bits 4 and 5, so Pun's implied flags move to 6 and 7.
- `assertion.rs` (7a543ac): all members must be arrays, not any. `formula.rs`: upstream's `false` clause only for
  `isset()` and `!empty()`.
- `context/block.rs`: `forget_members()` also drops Pun's remembered calls.
- `resolver/method.rs`, `resolver/property.rs`: the ambiguity guard applies to `T of mixed` only.

## Superseded by upstream 1.67.0 and 1.68.0

No Pun patch became redundant as a whole. `external/metadata.rs` and `external/protocol.rs` move Pun's
`Assertion::Overwrite` from kind 47 to 49, since upstream now uses 47 and 48 for its strict-subclass assertions.

## Mago 1.67.0 and 1.68.0 changes rejected for PHPStan parity

These were checked against PHPStan 2.3.5 with upstream's own test for the change, a probe where that test says
nothing, or a PHPStan-derived test in `pun-analyse`. The exceptions are a9b5af3f, 06d76d8e, c2957535, 3049be48,
8fd949c5 and 432212cf: they are left out because Pun's own code already covers the same ground, and have no probe of
their own. A commit named without "in part" is not in this copy.

Conditions and formulas:

- `formula.rs`, `boolval()` (1f2de724): narrows nothing. PHPStan keeps `int|string` on both sides of
  `if (boolval($value))`.
- `formula.rs`, `assertion.rs`, a coalesce compared with a literal (a621126e, b302976c, 80789151):
  `get_coalesce_literal_comparison_formula()` stays. After `($name ?? '') !== ''` PHPStan still has
  `non-empty-string|null`, and reports it where a `string` is expected.
- `formula.rs`, a ternary condition (22e30070): taken, except that an arm which is always true keeps its own clause.
  PHPStan keeps `null` in the else branch of `$node === null ? true : $node instanceof Left`.
- `assertion.rs`, a compared property the other operand writes (a46d0da1): keeps the comparison's facts. PHPStan has
  `int<min, 4>` for `$holder->value` there.
- `assertion.rs`, `$a = ($b = $c)` (89870647): narrows only the outer variable. PHPStan keeps `User|null` for the inner
  one and reports the property access on it.
- `assertion.rs`, `in_array()` makes its haystack non-empty (ca7ee8f6): taken for a strict comparison, or a loose one
  whose items' type covers the needle, as `InArrayFunctionTypeSpecifyingExtension` does
  (`in_array_proves_non_empty()`). A loose `in_array($string, $ints)` says nothing.
- `expression/binary/utils.rs`, an int and a non-numeric string (d095db87): taken, except for a plain `int` on the
  right. PHPStan gives `false` for `$int == 'a'` and `bool` for `'a' == $int`, but `false` for a literal or a range
  there.
- `expression/binary/utils.rs`, a template bounded by a literal float (7cbe934a): `$value < 2.0` with `T of 1.5` stays
  `bool`.
- `expression/match.rs`, a `match` without a default (24c05e90): taken when the arms are exhaustive. Otherwise PHPStan
  merges the scope no arm matched: after `match ($int) { 1 => $q = 1, 2 => $q = 2 }` the subject is `int`, and `$q`
  might not be defined.
- `expression/match.rs`, variables assigned by an arm (750a9f39): made `$enabled` `*NEVER*` in
  `$enabled && match (true) { … }`, where PHPStan has `true`.
- `utils/expression/`, the key of every offset in an `isset()` chain (e296e04b): Pun's own isset-chain narrowing stays.

Calls and templates:

- `invocation/resolver.rs`, a conditional return type ignores the argument's members the parameter rejects (725ea771):
  PHPStan reads the whole argument. Upstream makes `count()` of `non-empty-list<string>|false` an `int<1, max>`, so
  `count(preg_split('/_/', $name)) > 0` would always be true, and `array_pop()` of it a `string`.
- `invocation/resolver.rs`, a conditional return naming `static::CONSTANT` (c3bd6111): PHPStan resolves it to one branch
  (`int`) for a receiver that may be a subclass.
- `invocation/resolver.rs`, `invocation/template_inference.rs`, a template the result only takes as input (55c89626):
  PHPStan reports `expects callable(int|string): void, callable(1): void given`.
- `invocation/template_inference.rs`, a method template that shadows a class template (63e0e8c6): PHPStan reads the
  class template (`Call to an undefined method ShadowB::onlyA()`).
- `invocation/template_inference.rs`, `T&Countable` (44c0fda5): see mago-codex's PATCHES.md.
- `invocation/post_process.rs`, an assertion on a template from an inexact class-string (47cbe394): PHPStan narrows with
  the bound, so the else branch is `*NEVER*`.
- `invocation/analyzer.rs`, issues in a closure argument of a union receiver (a9b5af3f): Pun walks the arguments once
  for all receivers, so there is nothing to intersect.
- `invocation/arguments.rs`, a closure in an array argument (6b15e37d): rejected as f77ea76 was in 1.66.x.
- `utils/expression/mod.rs`, a call argument that reassigns the receiver (b860924d): PHPStan keeps the receiver's
  narrowing.
- `invocation/resolver.rs` (4acc794e, in part): a `static` that only a template argument brings in is the caller's when
  the receiver's own type arguments name it. Any other one is the receiver's: with
  `@use HasCollection<Collection<array-key, static>>`, `TModel::newCollection()` is `Collection<array-key, TModel>`.
- `invocation/arguments.rs`, an item that may be missing is `null` when passed by reference (142c7e16): after
  `array_push($a['k'], 1)` on `array{k?: list<int>}` PHPStan has `array{k: non-empty-list<int>}`.
- `expression/call/function_call.rs`: upstream's `drop_false_after_in_array()` (already in 1.66) is removed. PHPStan
  keeps `int|string|false` for `array_search()` after a true `in_array()` with the same arguments, strict or not. The
  fact `get_in_array_fact_id()` records is no longer read.
- The callback return type `array_map()` computes from its template (06d76d8e) and the by-reference return of a
  provider-typed call (c2957535): Pun's own code answers both.

Scopes and writes:

- `expression/yield.rs`, `context/block.rs` (f5b3fafd, 7286d629): `yield` forgets neither the properties of `$this` nor
  bound globals, and `Fiber::suspend()` forgets no bound globals. PHPStan keeps `string` for `$this->value` after a
  `yield`.
- `expression/yield.rs` (bf0a81d0): a generator that is sent `void` keeps `void`, which PHPStan reports as an argument.
- `context/scope/finally_scope.rs`, `statement/try.rs` (509df03c, f52ad05e, adfed4b2, 2cc2a13d in part, 3951be2d):
  "Actual finally entries and abrupt-exit transfer" already records what a `catch` and a `finally` see.
- `statement/loop/mod.rs` (432212cf): a variable set before every `continue` is not made defined after the loop.
  `body_end_is_reached` stays out, and `do.rs` tests `!back_edge_dead`.
- `expression/assignment/array_assignment.rs` (9542827e): a nested write under an unknown key makes the items
  `array<string, int>|string`, as PHPStan.
- `expression/closure.rs`, `statement/static.rs`, `statement/function_like/mod.rs` (659a6f21): the types a closure's
  by-reference writes give its captures stay as Pun infers them; see mago-codex's PATCHES.md. `capture_feedback.rs` and
  `inference_parity.rs` in `pun-analyse` hold PHPStan's answers.

Offsets, properties and operators:

- `resolver/static_property.rs` (8d0f82b8): an undeclared static property is `*ERROR*`, not `*NEVER*`.
- `resolver/static_property.rs` (731af187, in part): a class template in a static property's type is read as its bound
  only outside the class. Inside it PHPStan keeps the template: `static::$resolvers[…]($this)` is
  `class-string<TModel>`, not `class-string<Model>`.
- `resolver/property.rs` (3049be48, 8fd949c5): Pun already resolves the class templates of a magic property.
- `utils/expression/array.rs` (5d6401b4): the split of a callable's offsets into its string and array forms.
- `utils/expression/array.rs` (1aada4a1, in part): an offset of `array-key`, a numeric or a scalar reads its string
  part, without `null`.
- `utils/expression/array.rs` (8963826b, in part): a literal offset that may be missing keeps the type of the items that
  exist. PHPStan reports `Offset 1|5 might not exist` and gives `int`, not `int|null`.
- `utils/expression/array.rs` (3ec69249, in part): an offset read does not unfold a recursive alias, which PHPStan reads
  as `mixed`. Narrowing one does (`is_array($selection['a'])`).
- `reconciler/simple_assertion_reconciler.rs` (3219dcf8, in part): `isset($key[0])` on `array-key` gives `string`.
  PHPStan's `string&hasOffset(0)` is no `non-empty-string`.
- `reconciler/assertion_reconciler.rs` (c8d1e50a, in part): `class_exists()` drops a literal that names no class, but
  keeps the literal as written, a leading backslash included, and only `enum_exists()` checks the kind.
- `expression/binary/arithmetic.rs`, `expression/unary.rs` (b1736182): no operators for `MongoDB\BSON\Int64`; see
  mago-codex's PATCHES.md. Its casts (ebcc4011) are taken.

## Mago 1.67.0 and 1.68.0 merge adaptations

- `statement/loop/memo.rs`, `statement/loop/convergence.rs`: upstream's reuse of nested-loop results (92a16b58,
  965c0161) is merged but does nothing here, because Pun disables the loop memo (`const ENABLED: bool = false`). The
  cheaper branch merges (ffb007a8) and plain variable names (64fb4f81) are in use.
- `expression/call/`, `invocation/analyzer.rs`: the template arguments of each union member stay apart (be9a12d7), and
  Pun's single argument walk uses the merged `walk_templates`.
- `statement/loop/do.rs`: a do-while left by `break` (60b212a9) reads `loop_scope.break_locals` first, so what a
  `finally` writes on the way out counts (`finally_entry_observation.rs`).
- `invocation/template_inference.rs`: `bind_templates_named_by_constraint()` (1064dcdc) skips the parts of the argument
  that a template-free member of the bound accepts, as PHPStan's `UnionType::inferTemplateTypes()` does. A
  `Collection<int, string>` passed for `string|iterable<string>|Traversable<K, string>` binds nothing.
- `expression/binary/arithmetic.rs`, `expression/unary.rs`: `split_array_key()` (95bcd6e5) splits an `array-key`
  operand only when it is the whole operand, and `~$key` stays an `array-key`. PHPStan gives `int` for `$key + 1` and
  `(int|string)` for `~$key`, but `*ERROR*` for `int|string|null` plus `1`.
- `context/block.rs`: `update_references_after_branch()` tests `flags.inside_try()`, since Pun's scope has no
  `catch_scope`.
- `context/scope/finally_scope.rs`: Pun's exits, plus upstream's `constructor_returns`.
- `expression/unary.rs`: `+$arrayKey` is `int`, as PHPStan; upstream gives `float|int`.
- Outside the vendored crate: mago-prelude 1.68 narrows built-ins PHPStan does not. `pun-analyse`'s `codebase.rs` takes
  PHPStan's types for `base_convert()`, `decbin()`, `dechex()`, `decoct()`, `nl2br()`, `spl_object_hash()`,
  `str_getcsv()` and `str_rot13()`, the `$count` of `str_replace()` and `str_ireplace()` (`int`), and the key of a
  `PDOStatement` (`mixed`). It drops the magic properties and value types of MongoDB's `Document`, `PackedArray` and
  `Iterator`, and the `ClientEncryption` constants PHPStan does not know; the `ArrayAccess` value of `Document` and
  `PackedArray` is `mixed`.
- `pun-analyse`'s `return_types.rs` `iterable_keys()`: only a constant `array{}` counts as empty, since f37af63c makes
  `array<never, …>` empty too.
- `pun-analyse`'s `array_merge.rs`: an array of unknown keys (after `is_array()`) merges to `array<mixed>`. Upstream's
  `never`-keyed result is now empty (f37af63c), which lost PHPStan's findings on it.
- `pun-analyse`'s `throws.rs`: upstream makes an anonymous class final, as PHPStan. PHPStan finds no docblock for one
  declared in a trait of another file, so a too wide `@throws` is not reported there.
- `pun-analyse`'s `tests/receiver_templates.rs` covers the above and the rejections found on real projects.

## Superseded by upstream 1.66.x

- Upstream eb22581 (`finally` on `break` and `continue`, through `record_jump()` and `FinallyJump`) is not merged,
  because "Actual finally entries and abrupt-exit transfer" already applies a `finally` block to every abrupt exit.
  `statement/loop/break.rs` and `continue.rs` keep Pun's versions; `record_jump()`, `has_relational_comparison()` and
  the `body_end_is_reached` plumbing in `context/scope/finally_scope.rs` and `statement/loop/mod.rs` are removed.
  A `$y = 1; try { break; } finally { $y = 2; }` loop dumps `2` after the loop, as PHPStan 2.3.5 does.

## Mago 1.66.x changes rejected for PHPStan parity

- `invocation/arguments.rs`, `invocation/analyzer.rs`: closures inside a ternary, `match`, `??` (b32b04b) or an array
  literal (f77ea76) do not take their parameter types from the callable parameter. PHPStan types only a closure that
  is the argument itself: `$f = fn ($a, $b) => [$a, $b]` passed through `$c ? fn… : fn…` dumps `array{mixed, mixed}`.
  `for_each_closure_in_branches()`, `holds_closure()` and `register_element_closure_hints()` are removed.
- `invocation/post_process.rs` (266be3f): upstream's exceptions to `keeps_superglobals` (`session_*()`, `extract()`
  and built-ins taking a callable) are not taken; see "Merge adaptations".
- `invocation/post_process.rs` (a9d7050): only the closure half is taken ("Merge adaptations"). An array callback
  that runs a method of the current class (`array_map([$this, 'reset'], $a)`) does not forget `$this`'s property
  narrowings: PHPStan 2.3.5 keeps `$this->p` as `int` after it, while a closure argument that writes the property
  makes it `int|null`. `get_immediate_callbacks()` is not ported.
- `formula.rs`: `xor` narrowing (5683e2f). PHPStan does not narrow either operand of `xor`:
  `if ($a !== null xor $b !== null)` dumps `int|null` and `string|null`, and `is_int($x) xor $c` keeps `int|string`.
- `expression/binary/null_coalesce.rs`: the shortcut that analyses only the right side when the left is a variable
  never defined in the function. PHPStan still treats the right side as conditional: after
  `$absent ?? ($alsoRequired = 1)` it reports `Variable $alsoRequired might not be defined.`
  (`tests/coalesce_scope.rs`, `tests/coalesce_inputs.rs`). The file is Pun's 1.65.1 version, so upstream's
  `is_isset_from_loop_mixed()` keep of the left type is not taken there either.
- `utils/expression/array.rs` (b16f298): a float index becomes an int for arrays only (PHPStan: `$a[1.5]` on
  `array{1: 'a', 2: 'b'}` is `'a'`). A string offset reads the float as written, since PHPStan's string offsets take
  no float: `$s[1.5]` is `*ERROR*` (`tests/failed_string_offsets.rs`).
- `assertion.rs` `get_comparison_literal_operand()`, `get_float_bound()` (c4ce013): the `loop_condition` flag of
  `AssertionContext`, which drops a typed operand's bound in a loop condition unless `strict-arithmetic` is on.
  PHPStan narrows with the operand's type there: `for ($i = 0; $i < $n; $i++)` with `$n = 3` gives `int<0, 2>`,
  `int<1, 5> $n` gives `int<0, 4>`, and `$f = 2.5` gives `int<0, 2>` (`tests/failed_string_offsets.rs`). Upstream's
  int-union and float-literal bounds outside that flag stay: `$i < 2.5` is `int<min, 2>` and `$i < (3 or 7)` is
  `int<min, 6>`, as PHPStan.
- `resolver/property.rs`: upstream's `encountered_mixed` on a property of an unknown class. Pun returns the property
  as `ErrorType` there, and the flag made the read `mixed`; PHPStan dumps `*ERROR*`
  (`tests/unknown_class_property.rs`).
- `expression/closure.rs` (e4df80b): a `use (&$x)` capture the body only reads still registers as a reference to the
  outer scope, and `may_write_variable()` is not ported. Skipping it reset the native scope after the closure to the
  declared type: PHPStan keeps `'left'|'right'` in both the full and the native scope (`tests/capture_feedback.rs`),
  as Pun's existing capture feedback already did.
- `expression/construct/isset.rs` (74d7549): each `isset()` argument is analysed in the scope before the `isset()`,
  not one where the earlier arguments are set. Pun's `isset.variable` rule reads the stored argument types, and
  PHPStan's `IssetRule` checks every argument against the scope before the call: `isset($value, $value)` with
  `?int $value` reports nothing (`tests/incoming_isset.rs`). Upstream's redundant-argument report (97c6a57) and quiet
  variable-variable names stay.
- `reconciler/negated_assertion_reconciler.rs` (4664728): the split of a non-closure callable into a callable string
  and a callable object when an array assertion fails. PHPStan keeps `callable(): mixed` after `!is_array($callback)`
  and after `!is_string($callback)` (`tests/callable_branches.rs`). The upstream literal-string arm above it stays.
- `expression/assignment/array_assignment.rs`: upstream's combining of the written union in
  `update_type_with_key_values()` and its fractional-float key report. PHPStan writes each shape on its own:
  `$a[2] = …` on `array{}|array{bool, false}` is `array{2: bool}|array{bool, false, bool}`, not
  `array{0?: bool, 1?: false, 2: bool}` (`EmptyRuleTest::testRule`).
- `assertion.rs` `scrape_string_function_result_assertions()`: only the `trim()`, `ltrim()` and `rtrim()` half is
  taken (PHPStan: `trim($s) !== ''` makes `$s` `non-empty-string`). Case functions compared with `''` narrow nothing:
  PHPStan keeps `string` after `strtolower($s) === ''` and `ucfirst($s) !== ''`
  (`coverage/string-function-literal-narrowing`).
- `expression/variable.rs`: `get_mixed_maybe_from_loop()`.
- `expression/array_access.rs`: Pun's hunks stay; upstream's `is_delayed_fetch` evaluation order,
  `isset_on_unlisted_offset` and the fractional-float array-key report are dropped.
- `statement/static.rs`: Pun's `staticVariablesFromUsages` typing stays over upstream's `null` start (0a39040).
- `assertion.rs`: Pun's isset-chain key narrowing stays; Pun still specifies both operands on identity (upstream's
  `IsEqual` for the other operand stays out, as in 1.65.0); the `psl\` assertions stay deleted.
- `invocation/template_inference.rs`: Pun's `open_shapes` and `never_kind` stay; upstream's `ignore_null` is dropped.
- `invocation/return_type_fetcher.rs`: upstream's `@this-out` narrowing of a returned `$this` (55a7044) is not ported.
- `invocation/return_type_fetcher.rs`, `expression/partial_application/mod.rs`: a template bound to `void` reading as
  `null` (`read_void_template_as_null()`, f6f647c). PHPStan keeps the `void`: it reports `Result of method
  Generator<int,int,mixed,void>::getReturn() (void) is used.` and `Result of function call_user_func (void) is used.`
  (`dumpType()` prints `null` for every void call, so it does not tell them apart).
- `expression/assignment/array_assignment.rs`: Pun's `extended_shapes` stays; upstream's open keyed-array append
  branch (161f0e7) is dropped.
- `statement/if.rs`: Pun's `else` and native-state handling stay.
- `statement/loop/mod.rs`: Pun's assignment map and post-expressions stay; upstream's `contains_loop` depth reduction
  is dropped.

## Mago 1.66.x merge adaptations

- `common/global.rs`: upstream's `$_FILES` shape, with Pun's `callable` field and `sorted()` keys.
- `expression/array.rs`: Pun's finite builder, plus upstream's `known_int_offset`, the string-key cast overwrite and
  `merge_spread_members()`.
- `expression/closure.rs`, `expression/arrow_function.rs`: upstream's `closure_signature_hints` are consulted first,
  then Pun's callback and template-argument logic; upstream's mutated-object capture and `offsets_are_captured` are
  added.
- `invocation/post_process.rs` (a9d7050): `forget_closure_captured_properties()` and `uses_property_as_offset()`
  (`utils/expression/mod.rs`). A closure that writes `$this->p`, passed to a call or called, makes `$this->p`
  `int|null`, as PHPStan.
- `invocation/post_process.rs` (266be3f): `keeps_superglobals` in `clear_object_property_narrowings()` keeps
  superglobal narrowings after any built-in function call, as `FuncCallScopeEffectsHelper` invalidates volatile
  expressions only after a non-built-in callee. PHPStan 2.3.5 keeps `$_GET['a']` as `string` after
  `file_put_contents()`, `header()`, `session_start()`, `extract()`, `usort()` and `array_map('g', $a)` with an
  impure `g()`, and forgets it after a user function, a method or static call, or a called closure, as Pun did.
- `invocation/post_process.rs`: upstream's `remaining_after_shift_or_pop()` (9b6c1cf, 1f8c35e), outside loops only;
  PHPStan dumps `array{'a', true}` and `array{1, 'a'}`. In a loop the shrinking list never converged and reported
  `count($data) > 0` as always true and `!empty($ads)` as always set, where PHPStan generalizes the list
  (`bug-6013`, `bug-8030`, `bug-12658` in `tests/levels.rs`).
- `statement/loop/mod.rs` (218b3f7): the do-while condition is analysed after the body, as upstream, but also after a
  body that always leaves, as PHPStan's `DoWhile` handling does: `do { throw …; } while (false);` reports
  `doWhile.alwaysFalse` (`DoWhileLoopConstantConditionRuleTest`, `HelperFinally`).
- `expression/assignment/mod.rs`: `self_assigned_facts`, `remove_descendants` for compound property writes, and
  `holds_object`.
- `expression/binary/arithmetic.rs`: Pun's mixed+mixed and in-loop numeric results, plus upstream's isset-from-loop,
  `float_result` and overflow; `integer_power_range()` is removed.
- `expression/binary/comparison.rs`, `expression/class_name.rs`, `utils/expression/array.rs`, `statement/switch.rs`,
  `statement/loop/foreach.rs`, `statement/if.rs` (`pending_readonly_writes`): both sides.
- `expression/unary.rs`: upstream's `report_string_offset_write()` runs in Pun's `increment_operand()` and
  `decrement_operand()`.
- `expression/composite_string.rs`: upstream's backtick handling, with Pun's comment.
- `invocation/analyzer.rs`: upstream's `array_filter()` mode filter.
- `invocation/resolver.rs`: upstream's NAN containment check runs earlier, behind Pun's unknown-class guard.
- `reconciler/*`: Pun's guards, plus upstream's generic keep, `has_type_check`, `refresh_offsets_of_narrowed_keys`
  and float narrowing.
- `expression/call/static_method_call.rs`: upstream's mixin host and carrier; the recursive call passes `mixin_object`.
- `statement/function_like/mod.rs`: `expand_type_union()` takes `function_is_final: bool`, from `is_final_method()`.
- `assertion.rs`: upstream's `is_finite`, single-variable `@assert-if-false`, loose array equality skip (6bd9582),
  template bound for `==` (0b214df) and `is_int_range_bound`.
- Pun's `callback_invocations()` and `get_function_parameter_type()` take `settings` for MANA 2.4's
  `ProviderContext`.
- `context/scope/if_scope.rs`: the duplicate field from both sides is removed.
- Outside the vendored crate: `pun-lint`'s `property_type.rs` matches upstream's new `TFloat` variants, and
  `pun-analyse`'s `convert.rs` and `pun-lint`'s `compare/mapper.rs` map `INF`, `-INF` and `NAN` to a constant float
  (`dumpType(INF)` is `INF`, as PHPStan). `ExternalAnalyzer::initialize()` takes `strict_arithmetic = false`.
- Outside the vendored crate: mago-prelude 1.66 documents `dns_get_record()` as `list<array<string, mixed>>|false`.
  `pun-analyse`'s `codebase.rs` gives a built-in with a native `array` or `array|false` PHPStan's arrays; a docblock of
  only arrays and `false` without templates no longer hides the native type from it, so `dns_get_record()` is
  `list<array>|false`, as PHPStan (`coverage/elvis-list-returns`).
- Outside the vendored crate: mago-prelude 1.66 rewrote `array_slice()`'s conditional return. `pun-analyse`'s
  `return_types.rs` used to fall back to it for a shape with optional items; it now takes its own general slice,
  which gives what the 1.65 stub gave (`array_slice(array_slice($items, 0, 1), 0, 0)` on `array{0?: 'optional'}` is
  `array{}`, as PHPStan; `tests/array_slice.rs`). Its float literals read `INF` and `NAN` through
  `get_literal_value()` (`range.rs`, `dead_code/function_discard.rs`), and the analyzer's `%` and bitwise folding
  (`modulo_integer()`, `to_int`) do too: `\INF % 2` is `0`, as PHPStan (`tests/duplicate_array_keys.rs`).

## Superseded by upstream 1.65.0

These patches, or the named parts of them, were removed in the 1.65.0 merge because upstream now ships the behaviour.

- "`=== []` narrows to the empty array": upstream's `get_empty_array_equality_assertions()` asserts `IsIdentical`
  of `array{}`. `crates/pun-analyse/tests/empty_array_identity.rs` still covers it.
- `statement/function_like/mod.rs` `with_inferred_type_parameters()`: Pun already accepts the inferred type's
  arguments through `is_contained_by_with_erased_template_arguments()`, so the helper is deleted.
- `statement/try.rs`: upstream's `pre_try_clauses` does what Pun's "when a catch does not leave, the clauses after the
  try statement are those that held before it" already does; Pun's version stays.

## Mago 1.65.0 changes rejected for PHPStan parity

- `assertion.rs` `get_typed_value_equality_assertions()`: upstream's guard on the other operand's assertion
  (`var_type != other_value_type && !has_single_value()`) and its `IsEqual` branch. Pun specifies both operands, as
  `specifyTypesForIdentical`.
- `assertion.rs`: the `psl\` special-function assertions stay deleted, with upstream's named-argument changes to them.
- `expression/binary/logical.rs`: `false && x` and `true || x` analyse the dead operand in a throwaway scope
  upstream; Pun keeps analysing it in the real right-hand scope so its assignments survive.
- `expression/call/method_call.rs`: the null receiver on a nullsafe call's skip edge. "Nullsafe calls restore shallow
  receiver devices" already merges the short circuit with the scope from before the receiver.
- `expression/call/mod.rs`: the per-target locals reset and merge stays out ("Invocation operands have one physical
  evaluation").
- `expression/closure.rs`: upstream's `widen_by_reference_type()` rename; Pun deleted the function.
- `expression/instantiation.rs`: the `self` in a final class counting as `static`.
- `invocation/post_process.rs`: `array_multisort()` reordering and renumbering every array (cfe3941). PHPStan's
  signature passes neither array by reference, so the arguments keep their types; `multisorted()` is deleted.
- `invocation/analyzer.rs`: the unpacked-argument template inference moved before closure typing, as upstream, but
  without its second `analyze_and_store_argument_type()` call (unpacks are evaluated once, in written order).
- `resolver/method.rs` `has_incomplete_hierarchy()`: an unknown receiver class counts as an incomplete hierarchy
  upstream, which makes the call `mixed`. PHPStan reports `class.notFound` and types the call `*ERROR*`, so only a
  known class with an incomplete hierarchy counts; upstream's intersection members are kept.
- `resolver/property.rs`: magic `__get`/`__set` typing. Pun leaves the property `mixed`, so the
  `NonDocumentedProperty` report stays unconditional.
- `statement/function_like/mod.rs`: the closure parameter's final type keeps Pun's intersection
  (`enterAnonymousFunctionWithoutReflection`).

## Mago 1.65.0 merge adaptations

- Upstream's new `from_docblock` flag (`with_from_docblock()`, `docblock_variant()`) is added next to Pun's code in
  `expression/array_access.rs`, `assignment/mod.rs`, `binary/*`, `invocation/return_type_fetcher.rs`,
  `resolver/property.rs` (in `declared_type_impl()`, when the decided type differs from the native one) and
  `statement/function_like/mod.rs` (recomputed after Pun's decideType clamp).
- `utils/docblock.rs`: upstream's `excluded: &[Word]` replaces `exclude_variable: Option<Word>`; Pun's
  `native_assignment` stays the last parameter, and upstream's destructuring call passes `false`.
- `utils/conditional.rs`: upstream removed `entry_clauses`. `statement/if.rs`: `if_scope.negated_clauses` is
  upstream's `SaturatedClauses`; Pun's removal of the clauses a transferred variable reconciled rebuilds it from a
  `Vec<Rc<Clause>>`.
- `expression/call/mod.rs`: upstream's rule that a call with several targets keeps only the assertions every
  returning target makes (`or_assertion_maps()`) runs in Pun's two invocation loops.
- `expression/assignment/array_assignment.rs`, `plugin/libraries/stdlib/array/array_map.rs` and
  `reconciler/simple_assertion_reconciler.rs`: upstream's new `TList` and `TKeyedArray` literals carry Pun's
  `callable` field, and keyed items are Pun's `KnownItems`.
- `reconciler/simple_negated_assertion_reconciler.rs`: upstream's split of a non-closure callable uses Pun's
  `get_callable_array_shape()`, a keyed array carrying the callable, in place of upstream's intersection.
- `reconciler/assertion_reconciler.rs`: Pun's `is_only_accepted` and `contained_only_through_requirement` guards stay,
  and the contained type is no longer swapped for the replacement, as upstream.
- `reconciler/mod.rs`: upstream's missing-key `continue` arm keeps Pun's `!callable_array` guard.
- `resolver/method.rs`: upstream's `inside_isset` save and restore wraps the receiver in Pun's
  `resolve_method_targets_after_receiver()` split.
- `expression/partial_application/method_partial_application.rs`: an empty first-class callable result with no
  external target stays `Closure`; otherwise it goes through upstream's `combine_partial_application_closures()`.
- `invocation/resolver.rs`: a late-static conditional return builds its union with `TUnion::from_vec()`.

## Superseded by upstream 1.62.0

These patches, or the named parts of them, were removed in the 1.62.0 merge because upstream now ships the behaviour.

- "Unpacked appends that may add nothing": upstream's `appends_only_possibly_empty_values()` in
  `invocation/post_process.rs` (0553acd4).
- "Templates of the calling scope are not inferred by a call", the function name: upstream calls it
  `is_calling_scope_template()` (139b2a2a). Pun keeps its body, which covers every template of the calling scope as
  PHPStan's TemplateTypeArgumentStrategy does; upstream's covers only class-like parents.
- "Unpacking a value of unknown keys into an array literal": upstream sets `is_list = false` the same way.
- "Literal integer division overflow", the division part: upstream's `expression/binary/arithmetic.rs` gives a float
  literal for every inexact int division, as PHPStan's `getDivType` (980c5527), and uses `checked_div`/`checked_rem`
  (0f4b50ef). The `PHP_INT_MIN % -1` part stays.
- "Inference at level max on an application", the `get_coalesced_count_argument_id()` bullet: upstream's function
  (339d9da), which also rejects an unpacked argument. The `!=` and `DoesNotHaveExactCount` call sites stay.
- "method_exists() of mixed": upstream's asserted type in `reconciler/simple_assertion_reconciler.rs`.
- "Overwriting assertions and count narrowing on list shapes", the sentence on a sealed shape whose size can never be
  N: upstream has the same predicate.

## Mago 1.62.0 changes rejected for PHPStan parity

- `expression/call/method_call.rs`: the in-place non-null narrowing of a nullsafe receiver for later calls
  (4c5ec281). "Nullsafe calls restore shallow receiver devices" drops it for the ensure device.
- `invocation/post_process.rs` `apply_this_out_type()` (4c5ec281): Pun assigns `@phpstan-this-out` unconditionally
  earlier, as PHPStan's MethodCallHandler; applying it twice could undo assertion narrowing.
- `expression/call/mod.rs`: the per-target locals reset and merge (2835c829). "Invocation operands have one physical
  evaluation" already evaluates arguments once.
- `invocation/arguments.rs`: write-back of a `mixed` argument to `end()`/`reset()`/`next()`/`prev()`. PHPStan's
  `&rw_array_arg` only reads it.
- `invocation/template_inference.rs`: a `never` input binding nested templates to `never` (dc3be503). PHPStan gives
  `Opt<mixed>` and "Unable to resolve the template type" for upstream's own `Opt::orElse(fn () => throw …)` case.
- `resolver/method.rs`: `encountered_null` for a possibly undefined nullsafe receiver (74245e94). Only its
  `possibly_undefined_from_try()` term is kept.
- `expression/assignment/array_assignment.rs`: `false` becoming `null` in an offset write's container (f6114fc2).
- `expression/binary/null_coalesce.rs`: restoring the pre-RHS locals when the right side is `never` (2e273eec).
  Pun's scope join already drops a `never` side ("Assignment certainty and null-coalesce scopes").
- `expression/clone.rs`: object-only clone results (fddfe35e, 8358246f). Pun keeps `resolve_clone_type()`, a port
  of PHPStan's `CloneHandler::resolveCloneType`.
- `expression/throw.rs` and `statement/try.rs`: the `catch_scope` locals merge (abf92e8b) and finally re-walk
  (8df085e). "PHPStan variable scope transfers" models catch and finally with throw points.
- `expression/unary.rs`: `(int)` keeping a template whenever every bound is an int (8b842a79). Pun keeps it only for
  a single int bound.
- `utils/expression/array.rs`: a non-empty string at offset 0 or -1 counting as set (d2d49bc1).
  `AccessoryNonEmptyStringType::hasOffsetValueType` is always maybe.
- `utils/expression/mod.rs` `merge_conditional_locals()` (dd25d802): Pun deleted the function.
- `formula.rs`: the `$lhs ?? false` falsy-branch formula (348a3c3). It still narrows the falsy branch, which PHPStan
  does not.
- `reconciler/simple_assertion_reconciler.rs`: `isset()` narrowing a `mixed` holder to a keyed array (PHPStan never
  specifies a MixedType holder).
- `statement/function_like/mod.rs`: the int-not-in-float guard in `fits_declared()`, which Pun's closure return
  inference no longer has.
- `statement/loop/foreach.rs`: skipping the body for a `never` key or value (cb16b58). Pun keeps an empty array's
  key and value `never` ("Inference on a Larastan application").
- `statement/loop/mod.rs`: re-walking a `for` loop's update expressions inside `record` ("A for loop's update
  expressions on the last pass").

## Mago 1.62.0 merge adaptations

- `expression/array.rs`: upstream's widening of a key that may repeat an earlier one (548a6ae4) runs only in Pun's
  general-key branch; finite keys still go through `set_finite_array_offset()`.
- `expression/constant_access.rs`: Pun's constant selection passes upstream's new `php_version` argument.
  `plugin/libraries/stdlib/constant.rs` passes PHP 8.3, since providers get no version; only `PHP_ZTS` and
  `PHP_DEBUG` differ, and 8.3 keeps their 1.61 type.
- `reconciler/mod.rs`: upstream's `items_of_keys()` takes Pun's `KnownItems`, and runs before Pun's
  `variable_keys_item` branch, which is now the fallback.
- `statement/loop/mod.rs`: upstream's continue-only variables (e2518b6) join Pun's possibly-undefined exit type, and
  its `nested_loop_variables` gate (39f1b93) combines with Pun's `repeated_variables` pass.
- `statement/unset.rs`: upstream's `in_array` fact forgetting (c99fec3) runs in Pun's `write_back()`.
- `TList` literals that upstream added carry Pun's `callable` field.

## Superseded by upstream 1.58.0–1.61.0

These patches, or the named parts of them, were removed in the 1.61.0 merge because upstream now ships the behaviour.

- "New-object template defaults": upstream's declared template defaults for `new` in `expression/instantiation.rs`
  and `utils/template.rs` (commit `2066b186`, 1.59.0).
- "Nonempty concatenation truthiness": upstream 1.61's `expression/binary/concat.rs` makes two nonempty operands
  non-falsy and requires every alternative on a side to be nonempty, in both the aggregate and pairwise paths.
  The `string_casing.rs` concat regression still covers it.
- "Laravel-framework level max parity", the `expression/composite_string.rs` bullet: upstream 1.61 folds an
  interpolated string's truthiness and casing part by part itself.
- "General array writes do not assert a literal arm", the literal-arm half: upstream 1.61's
  `get_index_literal_types()` and `writes_every_key()` in `expression/assignment/array_assignment.rs`.
- "Full expression arithmetic and global constants", the namespace-fallback restriction and platform lookup by the
  resolved name: upstream 1.61's `expression/constant_access.rs`.
- "For and while entry-scope pollution", Pun's empty-condition infinite-loop check: upstream 1.61's
  `is_always_true_literal()` test of the last for condition in `statement/loop/for.rs`.
- "Regex array shapes (preg_match)", the `get_formula()` half of the `preg_match_bool_cast()` bullet: upstream
  1.61's `get_base_formula()` reads every `(bool)` cast as its operand.

## Semantic changes

The raw callback gather patch originally changed three source files. The table below describes that
patch before the native-state additions documented at the end of this file.

| File | Change |
| --- | --- |
| `src/context/mod.rs` | Gather depth (`raw_callback_gather_depth`) and speculative diagnostic/state isolation (`gather_callback()`). |
| `src/expression/mod.rs` | Suppress expression observer hooks during the speculative walk. |
| `src/invocation/analyzer.rs` | Gather under the raw callable parameter (`gather_raw_callback()`) and use that signature for template inference only. |

The reference is PHPStan 2.3.1, source revision
`cb3b7e99489b2e3789ee2eec10501cb7a72580ea`:

- [`ArgumentsHandler::gatherClosureArgType()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ArgumentsHandler.php#L969-L997)
  gathers before sibling arguments specialize the callback's inputs.
- [`ArgumentsHandler`'s final acceptor](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ArgumentsHandler.php#L734-L744)
  uses those gathered types, not the contextual body result.
- [`ClosureTypeResolver`'s depth limit](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/Helper/ClosureTypeResolver.php#L158-L164)
  stops speculative body walks at depth two and uses the native declared return.

The gather uses fresh artifacts and a cloned outer block. Shared mutable control-flow scopes
are detached. The live context's namespace, type-resolution context, statement span, property types,
and class-initializer cache are restored before a result or error leaves the gather.
Speculative diagnostics are recorded and discarded. Function and method return providers stay active.

The normal callback walk still publishes contextual body artifacts, argument types, and observer events.
Only the callable type supplied to template inference changes. This distinction preserves precise
inner `dumpType()` results while preventing those contextual literals from fixing output templates.

## Bounds

The patch applies to statically resolved user-defined generic functions and methods with a single
callable parameter signature and direct inline anonymous or arrow functions. The callback parameters
must have non-mixed native declarations. Callbacks without parameters are also supported.
Intrinsic builtin handling is unchanged.

Untyped and native-mixed callback parameters remain on Mago's existing path. Mago's
`analyze_function_like()` discards unresolved mixed-bound templates when initializing those parameters.
Walking under mixed would incorrectly change an identity callback's `T` return to mixed.
Supporting that case requires a separate change to parameter initialization, not a guessed return type.

Other unchanged paths include callable unions, nested closure arguments inside arrays, unpacked arguments,
callback-local templates, parameter-dependent conditional signatures, and closure bind scopes.
External analysis sessions and provider-supplied effective signatures do not use this gather.

Observer isolation covers Pun's current expression observer. A registry with stateful statement,
declaration, or call hooks needs corresponding isolation before using speculative gathers. Expression
hooks that publish observations implement `ExpressionHook::is_observer()`. The registry skips those
hooks during gathering, but runs semantic expression hooks in their existing order. Pun's model-attribute
hook and dynamic return providers therefore retain their type refinements in the speculative signature.

## Verification

Public regression tests live in `crates/pun-analyse/tests/callback_gather.rs` and
`crates/pun-analyse/tests/fixtures/callback-gather/`. The expected diagnostics are PHPStan 2.3.1's
JSON output, without identifier or message substitutions. The upstream `testBug10612` case reads
its expectations from the existing exported rule fixture.

From `crates/pun-analyse/tests/fixtures/callback-gather`, the oracle capture command is:

```sh
php ../../../../../.oracle/phpstan/vendor/bin/phpstan analyse -c phpstan.neon --error-format=json --no-progress |
	jq '.files | with_entries(.key |= split("/")[-1] | .value = .value.messages)' > expected-phpstan.json
```

The focused suite checks contextual inner dumps, assigned outer results, constant and captured returns,
renamed helpers, named method arguments, receiver/class resolution, builtin callbacks, active return
providers, observer isolation, and the recursive gather cutoff. Shared explicit-mixed conversion is
an independent requirement: a semantic mixed-valued array must print as PHPStan's `array<mixed>`,
not merely `array`.

### Recorded results

Validation used Pun `91a52dcc` plus the production dump and Origins commits (`2bad0c75` and `003d9736`).
The unchanged analyzer reports `array<1|2|3, 1|2|3>` at `bug-10612.php:39`.
The patched analyzer's public `run_mago()` reports `array<array-key, mixed>` there.
Both contextual inner dumps retain `array{1}|array{2}|array{3}` and `1|2|3`.

At that revision, the public callback suite had five passing tests and five failures, all from the remaining
`array` versus `array<mixed>` conversion difference. The failures include the original upstream case
at levels 0, 5, and 9. Expectations remain the actual oracle messages. The array-slice suite passes
all five tests, including Methods bug12880, and the debug suite passes all ten tests.

The remaining conversion difference came from `types/convert.rs::source_type(Origin::Call)`, which
supplies the declared `array<RK, RV>` from the fixture's `@return`. At that revision, `restore()` handled
mixed against mixed, but not mixed against a template's bound. The semantic patch does not alter
this separate metadata conversion.

Main integration adds template-bound restoration and resolved method-call provenance in Pun's shared
conversion. The callback suite now passes all ten tests, including the original upstream case at levels
0, 5, and 9 and the named-argument method callback. The precise inner dumps and constant/captured-return
controls remain unchanged. The maintained analyzer patch remains the same three-file change measured below.

The public Analyzer test injects a one-shot call-hook error during a gather and checks propagation.
Its successful second analysis checks that an expression observer sees the callback body once.
Removing observer filtering makes that assertion fail with two visits instead of one.
The builtin list callback, captured constant, and return-provider controls also retain their
unchanged-analyzer behavior. Earlier literal-array builtin precision mismatches are unrelated
baseline behavior and are not repaired by this patch.

Changed executable-line coverage against the published package is **79/79**:
`context/mod.rs` 17/17, `expression/mod.rs` 2/2, and `invocation/analyzer.rs` 60/60.
The error-propagation test covers the fallible gather's error path. No private helper tests or
coverage exclusions are used.

The instrumented test command is:

```sh
CARGO_BUILD_JOBS=1 RAYON_NUM_THREADS=2 CARGO_TARGET_DIR=target-callback-gather \
	CARGO_LLVM_COV_TARGET_DIR="$PWD/target-callback-gather/coverage" \
	timeout 900 nice cargo llvm-cov --dep-coverage mago-analyzer --no-report --no-fail-fast \
	-p punphp-analyse --test callback_gather --test array_slice --test debug
```

The measurement intersects added or replaced source lines with LLVM's executable-line records.
It uses `llvm-cov export --format=lcov` with the callback, array-slice, and debug test executables
and the merged profile. This measures the maintained patch, not the entire vendored analyzer.

### Semantic expression hooks during gathers

The original blanket expression-hook guard also skipped Laravel's `ModelAttributes`. A callback returning
an undocumented model column consequently contributed `mixed` even though the migration declares `string`.
The ordinary contextual visit cannot repair the raw signature selected for template inference.

`ExpressionHook::is_observer()` defaults to `false`: ordinary hooks retain upstream's semantic contract.
Pun's definedness hook and the test observers return `true`. `HookContext::raw_callback_gather` carries the
internal dispatch phase; both registry dispatches filter observers before invoking them. This preserves
semantic type updates without publishing speculative observations. Existing native invalidation on
semantic setters and hook skips remains in effect.

The public Laravel regression extends `fixtures/laravel/app/Probe.php` with direct, arrow and ordinary
closure reads of `LinkUntagged::$url`. The model has no property annotation, so the migration-backed hook
must supply its type. `scripts/export-laravel-fixture.py <disposable-pinkary-copy>` captures four `string`
dumps under both `parseModelCastsMethod` settings. Before selective dispatch, both Laravel tests fail:
the direct read is `string`, but both gathered results and the closure body read are `mixed`.

Property resolution caches a read before the after-expression hook runs. When that hook replaces the
expression type, dispatch now synchronizes an existing property cache entry with the replacement. Otherwise
a closure importing captured descendant locals, or a subsequent memoized read in its body, recovers the
pre-hook `mixed`. Entries unchanged by the hook retain their narrowed or assigned types. With both fixes,
all four dumps match the oracle under both cast settings; the combined callback/native/shape/receiver
regressions pass (27 tests). Native values remain unavailable after semantic mutation.

The `coverage/callback-observers` fixture checks the production definedness observer. A callback's raw
array parameter may be empty, while its contextual array is nonempty. Only the contextual visit may
publish variable certainty. PHPStan reports one `nullCoalesce.variable` error for the nonempty input
and none for the unknown-array control. Publishing the speculative visit would lose that distinction.

Fresh instrumentation of `callback_gather`, `laravel`, `native_lane`, and the filtered observer fixture
passes all 22 public tests. Direct `llvm-cov export` over those four executables measures all **27/27**
changed executable production lines: Pun's `infer.rs` 3/3, and the maintained analyzer's expression
dispatch 14/14, hook context 1/1, hook trait 3/3, and registry 6/6. No exclusions are used for this patch.

## Passive native state: bounded slices

`Settings::track_native_types` defaults to `false`. When enabled, the existing analysis walk retains
a second local map and a second expression map. The full lane still owns body traversal, path selection,
diagnostics, and observer events. Native transfers consume the results of that walk. They do not analyze
an expression again, strip comments, choose another path, or widen an unsupported value to `mixed`.
No native-dependent Pun rule is enabled by this patch.

The public queries are `AnalysisArtifacts::get_native_expression_type()`,
`HookContext::get_native_expression_type()`, and `HookContext::get_native_variable_type()`.
Each returns `None` when native tracking is disabled, the expression is unevaluated, or its transfer
is unsupported. `Some(mixed)` is a real PHPStan-native value, not an availability marker.
Expression queries describe the evaluation at that span. A later unsupported operation does not
invalidate earlier, completed evaluations. Local queries describe the current live scope.

### Supported transfers and ownership

- `src/native.rs` defines the supported subset and passive transfers. Root scope starts with an empty
  native map. A named user function starts its own map before default-value evaluation, using
  `type_declaration_metadata`, not PHPDoc-adjusted `type_metadata`. Missing hints mean native `mixed`.
  Scalar, null, and mixed declarations, including nullable scalar declarations, are supported.
  Unsupported default expressions or semantic hooks invalidate that scope before its body starts.
- Resolved scalar literals share the literal value already computed on the authoritative walk.
  These literal values have no PHPDoc input. Direct local reads, parenthesized values, direct scalar
  copies, plain assignments, and reassignment propagate native operands. Reassignment replaces the
  current native value. It does not restore the variable's original declaration.
  Assignment targets named `$this`, `$GLOBALS`, or starting with `$_` remain outside this subset.
- `expression/assignment/mod.rs` distinguishes the assigned local from the assignment expression.
  PHPStan's assignment-position `@var` makes the native local `mixed`, while the assignment expression
  still yields the RHS's native value. A standalone named annotation preserves the previous native local.
  Variable-less non-assignment annotations remain unsupported.
- `expression/call/function_call.rs` reuses the normal resolved target. A statically named user function
  with a supported contract returns its `return_type_declaration_metadata`, or native `mixed` without
  a return hint. Full return providers remain active and run once. Their PHPDoc-aware replacement does
  not replace the native declaration. Builtins, methods, and dynamic targets remain unsupported.
- `context/block.rs` owns native locals. Cloning a block clones its map, not a mutable shared native scope.
  `artifacts.rs` owns native expression values and uses the existing checkpoint operations for insert,
  removal, keep, rollback, merge, and opaque-hook detach/restore. Completed child-body values transfer
  to their parent alongside full values. There are no independent native convergence decisions.
  Every lane uses the generic `ExpressionTypeCheckpoints<T>`, which carries upstream 1.61's
  silent-recording counter, and
  `expression_type_checkpoint_matches()` passes upstream's `cleaned` range to the own-type and
  call-termination lanes too. `begin_expression_type_recording()` and
  `begin_silent_expression_type_recording()` open a checkpoint on every other lane, which the matching
  `finish_*` call keeps, so a recording never leaves those lanes without their paired checkpoint.
- `invocation/analyzer.rs` creates paired scratch artifacts for raw callback gathers. The existing
  cloned block, detached shared scopes, context restoration, and suppressed expression observers still
  isolate speculative work. Scratch native values are not published. Callback bodies themselves remain
  outside this native subset.

### Scalar operator transfers

The second slice changes only `src/native.rs` in the analyzer. Its pure transfers consume available
native operands after the full walk visits them. No operator calls an expression analyzer, emits a
diagnostic, runs a provider, changes full locals, or chooses a control-flow path.

The reference is PHPStan 2.3.1's `Reflection/InitializerExprTypeResolver.php`: `getUnaryPlusType()`,
`getUnaryMinusType()`, `getPlusType()`, `getMinusType()`, `getMulType()`, `getDivType()`, `getModType()`,
`resolveCommonMath()`, and `resolveConcatType()`. The bounded transfers use Mago's existing scalar
types, constructors, and truthiness queries.

- Unary `+` and `-` accept single general or literal integers and finite floats. Checked integer
  arithmetic preserves constants and promotes overflow to a float, including negation of `PHP_INT_MIN`.
- Binary `+`, `-`, `*`, and `/` accept those same numeric shapes. Exact constant integer division
  retains an integer. General integer division by `1` or `-1`, and division of integer zero, yields
  native `int`. Other general integer division yields `int|float`. An integer zero multiplier folds
  to zero, including float zero when the other operand is a float. A float zero multiplier does not
  receive that extra general-operand fold, matching PHPStan.
- Integer `%` accepts a known nonzero integer divisor. Constants retain PHP's dividend sign.
  A general integer dividend yields the bounded remainder range, or literal zero for divisors `1`
  and `-1`. Division or modulo by known zero and non-finite results are unavailable.
- `!` and non-short-circuit `xor` use native truthiness. Strict comparisons accept single general
  or literal integers, finite floats, general or literal strings, booleans, and null. Numeric loose
  equality, ordering, and spaceship comparisons are supported. Direct reads of the same local,
  including parenthesized reads, retain PHPStan's equality result without a second evaluation.
  Integer constant comparisons do not round through floats.
- String concatenation accepts strings only. Constants concatenate bytes. Empty operands preserve
  the other string, and general results retain non-empty or non-falsy guarantees. Mago flattens concat
  trees without visiting intermediate binary nodes. The native transfer folds the same visited leaves
  iteratively and publishes no synthetic artifacts or observer events for those intermediate nodes.

Implicit arithmetic coercion from strings, booleans, or null is unsupported. So are arithmetic on ranges
or unions, float modulo, modulo with an unknown divisor, comparisons of refined non-literal strings or
unions except the literal guards below, and non-numeric loose comparisons. Short-circuit operators,
coalesce, exponentiation, bitwise operators,
increments, decrements, and compound assignments remain unsupported. These cases return no native
value and invalidate the live native scope. They never fall back to the full value or guessed `mixed`.
Explicit scalar casts have the separate bounded contract below.

### Deliberate availability limits

Unsupported syntax invalidates native availability before its children run. A supported operator with
unsupported operand types invalidates availability when its native transfer consumes those operands.
Completed operand artifacts remain valid records of their earlier evaluations. Subsequent assignments
do not recover that scope. This scope-wide rule avoids claiming that an unsupported operation left
aliases or locals unchanged. Each separately analyzed named function can initialize its own native scope.

Loops, exceptional control flow, references, arrays, members, class scopes, methods,
closures, arrows, captures, globals, statics, unset, dynamic calls, and undefined local reads
are unsupported. Functions with by-reference returns or parameters, variadics, output parameters,
assertions, generators, accessed globals, or non-scalar parameter declarations do not initialize native
state and are not supported native call targets. Non-scalar native returns are also unavailable.
External analysis sessions do not initialize native state.

Read-only expression observers retain their normal visits and can inspect both values. Semantic hook
setters, opaque mutable artifact or block access, and skipped statements, expressions, or calls invalidate
native availability and cached native values. Their effects have no native transfer contract yet.
Opaque mutation preserves the paired checkpoint history even when a hook replaces all artifacts.
The existing limitation on speculative stateful statement, declaration, and call hooks still applies.

These choices leave general condition filtering and joining, reference effects, member state, callback scope
entry, native invocation specialization, and explicit native-aware semantic hook contracts for later
slices. They do not settle the separate architecture choice between a maintained Mago patch and a
separate scope engine.

### Native oracle and regression checks

`crates/pun-analyse/tests/native_lane.rs` uses the public `Analyzer` and public native queries, not
Pun's inference or conversion. `fixtures/native-lane/expected-phpstan.json` contains PHPStan 2.3.1's
unmodified native dump messages. The tests adapt scalar display syntax and union ordering only.

From the repository root, capture the oracle with a disposable directory:

```sh
mkdir -p /tmp/pun-native-oracle
sed -E 's/^([[:space:]]*)(.*); \/\/ native$/\1\\PHPStan\\dumpNativeType(\2);/' \
	crates/pun-analyse/tests/fixtures/native-lane/scalars.php > /tmp/pun-native-oracle/scalars.php
php .oracle/phpstan/vendor/bin/phpstan analyse --level=0 --error-format=json --no-progress \
	/tmp/pun-native-oracle/scalars.php > /tmp/pun-native-oracle/result.json
jq '[.files[].messages[] | select(.identifier == "phpstan.dumpNativeType") | {line,message,identifier}]' \
	/tmp/pun-native-oracle/result.json > crates/pun-analyse/tests/fixtures/native-lane/expected-phpstan.json
```

The oracle exits nonzero because native dumps are diagnostics. An unrelated implicitly-nullable
parameter deprecation is excluded by identifier. The native expectations are never generated by Pun.

The instrumented native and regression checks use a private target directory:

```sh
CARGO_BUILD_JOBS=1 RAYON_NUM_THREADS=2 CARGO_TARGET_DIR=/tmp/pun-native-lane-target \
	CARGO_LLVM_COV_TARGET_DIR=/tmp/pun-native-lane-target/coverage \
	timeout 900 nice cargo llvm-cov --dep-coverage mago-analyzer --no-report \
	-p punphp-analyse --test native_lane --test callback_gather --test array_slice --test debug
```

Changed-line measurement compares this slice with local main `030a143d`, including the new `native.rs`.
Export LCOV directly from the four instrumented test executables and the merged profile, then intersect
added or replaced source lines with executable `DA` records. The `cargo llvm-cov --dep-coverage` report
filter excludes this vendored path, so its empty report is not a coverage result.

The first slice's clean-profile run passes all 33 tests: native lane 8/8, callback gathers 10/10,
array slice 5/5, and debug 10/10. The native suite compares 29 actual PHPStan native dumps, including
nullable defaults, reassignment, copies, typed and untyped returns, assignment expressions, standalone
annotations, and nested annotated assignments. It checks 27 unsupported body transitions, unsupported
parameter and call contracts, semantic mutations during bodies and default initialization, hook skips,
paired checkpoint restoration, raw-gather observer isolation, and single-call full return providers.
Native-on and native-off runs retain identical full expression values, issues, and observer counts.

Changed analyzer executable-line coverage is **229/229 (100%)**, measured against `030a143d` with no
coverage exclusions or private-helper tests. This is line coverage of this maintained-source slice,
not branch coverage or whole-analyzer coverage.

| Source file | Covered changed executable lines |
| --- | ---: |
| `src/artifacts.rs` | 56/56 |
| `src/context/block.rs` | 1/1 |
| `src/expression/assignment/mod.rs` | 9/9 |
| `src/expression/call/function_call.rs` | 17/17 |
| `src/expression/mod.rs` | 7/7 |
| `src/invocation/analyzer.rs` | 1/1 |
| `src/lib.rs` | 4/4 |
| `src/native.rs` | 105/105 |
| `src/plugin/context.rs` | 14/14 |
| `src/settings.rs` | 1/1 |
| `src/statement/function_like/mod.rs` | 5/5 |
| `src/statement/mod.rs` | 3/3 |
| `src/utils/docblock.rs` | 6/6 |

### Scalar operator verification

`fixtures/native-lane/operators.php` adds 107 pinned PHPStan native dumps in
`expected-operators-phpstan.json`. Capture them with the oracle command above, substituting
`operators.php` for `scalars.php` and `expected-operators-phpstan.json` for `expected-phpstan.json`.
The original 29 scalar expectations are unchanged. Display adaptation also normalizes float spelling,
range spacing, and PHPStan's `non-falsy-string` to Mago's `truthy-string`. PHPStan's parenthesized
benevolent numeric union displays as Mago's `int|float`. This does not enable native-dependent rules
or add PHPStan's benevolent-union checking behavior to Mago.

On unchanged native source `20d3e19c`, the public operator test fails at line 10: `+$integer` returns
`None` instead of PHPStan's `int`. The completed slice passes all 35 tests: native lane 10/10, callback
gathers 10/10, array slice 5/5, and debug 10/10. Native tracking on and off retain equal public full
artifacts, issues, and observer visit counts. Both artifact queries and live observer queries match
all 136 native dumps. Thirty-five additional unsupported operator shapes check absence at the failed
expression and after reassignment. The previous unsupported arithmetic default and assignment cases
now use shifts, while supported arithmetic defaults and assignments have positive oracle checks.

The oracle caught another distinction during development: `0 / $integer` yields native `int`, not
`int|float`. That case remains in the fixture. A direct constant `PHP_INT_MIN / -1` probe exposed an
existing panic in the full analyzer's remainder calculation. That code is outside this slice and is
unchanged. The fixture instead annotates the existing minimum-valued local on another assignment.
PHPStan preserves its native constant while Mago's full local becomes general `int`, so the public
test can verify native minimum division and modulo without that independent full-lane panic.

The clean-profile run uses the instrumented command above with the private target
`/tmp/pun-native-operators-target`. LCOV export from the four test executables and the merged profile,
intersected with added or replaced lines against `20d3e19c`, reports **232/232 changed analyzer
executable lines** in `src/native.rs` and **123/123 changed test executable lines** in `native_lane.rs`.
There are no coverage exclusions or private-helper tests. These are line-coverage measurements, not
branch coverage or a claim of complete native operator parity.

### Scalar casts

The third passive-native slice changes only `src/native.rs` in the analyzer. It permits `(int)`,
`(float)`, `(bool)`, and `(string)`, including the `integer`, `double`, `boolean`, and `binary` aliases.
The transfer consumes the operand's existing native artifact after the authoritative walk visits it.
It performs no expression analysis, observer or provider dispatch, full-type lookup, or full-state mutation.
Native queries remain opt-in and default-off.

PHPStan 2.3.1's `InitializerExprTypeResolver::getCastType()` delegates to `toInteger()`, `toFloat()`,
`toBoolean()`, or `toString()` on the operand type. The corresponding implementations are in
`IntegerType`, `IntegerRangeType`, `FloatType`, `StringType`, `BooleanType`, `NullType`, `MixedType`,
and the `Constant/Constant*Type` classes at the pinned source revision above.

- Single native integers, finite floats, strings, booleans, null, and unconstrained mixed are supported.
  Identity casts retain the native type. Integer ranges retain their bounds under integer casts and
  become general float under float casts. Boolean casts reuse Mago's pure truthiness queries.
- General boolean conversions retain PHPStan's `0|1`, `0.0|1.0`, or `''|'1'`, not a widened integer,
  float, or string. Unconstrained native mixed casts to the requested general scalar type, as PHPStan
  specifies. This does not substitute mixed for an unavailable input.
- Constant strings use the leading numeric prefix, not whole-string `is_numeric()` or Unicode trim.
  The prefix accepts PHP's six ASCII whitespace bytes, a sign, decimal digits, an optional fraction,
  and a complete exponent. An incomplete exponent is ignored. Arbitrary bytes after the prefix are
  ignored. Non-numeric strings become numeric zero. The existing pure `string_to_int()` handles the
  valid prefix, with an explicit zero result for an infinite parsed string value.
- Finite float-to-int casts truncate and wrap modulo 2^64. Overflowing numeric strings instead saturate
  at the integer limits unless they parse as infinity, which casts to zero. Rust's saturating `as i64`
  is not a substitute for the float case.
- Constant integer strings reuse `mago_word::i64_word()`. Nonzero finite float strings use PHP's default
  `precision=14`, including rounding and uppercase exponent spelling, rather than Mago's shortest Ryu
  representation. Custom PHP INI precision is not modeled. `ConstantFloatType::toString()` deliberately
  gives both `'-0'|'0'` for either zero sign, and the native transfer preserves that union.
- A general float string retains `numeric-string&uppercase-string`. The shared `get_string_with_props()`
  constructor discards casing for numeric strings, so this transfer uses `TString::general_with_props()`
  directly. The test formatter reads the stored casing because Mago's string display also omits it.

Union inputs, including nullable parameters and unions produced by prior casts, remain unsupported.
So do non-finite literal operands or float results, constrained mixed, non-scalar operands, and other
cast syntax. General or ranged integer-to-string casts are unavailable: PHPStan's decimal-integer-string
accessory has no exact Mago scalar representation. These cases poison the current native scope through
the existing invalidation path. Reassignment does not recover availability. No flow, reference, member,
callback, call, parameter-entry, or native-dependent rule support is added.

`fixtures/native-lane/casts.php` and `expected-casts-phpstan.json` contain **133 actual PHPStan native
dumps**. Capture them with the existing native-oracle recipe, substituting `casts.php` and
`expected-casts-phpstan.json`. The oracle is PHPStan **2.3.1** at
`cb3b7e99489b2e3789ee2eec10501cb7a72580ea`. No expectation comes from Pun.

Discriminating oracle results include:

| Expression or input | PHPStan native result |
| --- | --- |
| `(int) 9223372036854775808.0` | `-9223372036854775808` |
| `(int) '9223372036854775808'` | `9223372036854775807` |
| `(int) 1e20` | `7766279631452241920` |
| `(int) -9223372036854777856.0` | `9223372036854773760` |
| `(int) '1e999'` | `0` |
| `(float) "\v\f-12.5e-1rest"` | `-1.25` |
| `(int) '1e+'` | `1` |
| `(int) "\xc2\xa012"` versus `(int) "12\xff"` | `0` versus `12` |
| `(bool) '0'` versus `(bool) '00'` | `false` versus `true` |
| `(string) 0.0` and `(string) -0.0` | `'-0'\|'0'` |
| `(string) 1.2345678901234567` | `'1.2345678901235'` |
| `(string) 1e-4` versus `(string) 1e-5` | `'0.0001'` versus `'1.0E-5'` |

The unchanged native source at `11a57541` fails the public cast test on line 10: `(int) $integer`
returns `None` instead of PHPStan's `int`. The patched public Analyzer passes all 133 dumps through
both artifact and live observer queries. The fixture also checks PHPDoc distinctions, scalar copies,
reassignments, nested casts, range casts, and retained string properties. Nineteen additional unsupported
cast contexts check absence at the cast and after reassignment. The original 29 scalar and 107 operator
expectations are unchanged.

A fresh-profile run passes **37 tests**: native lane 11/11, callback gathers 10/10, array slice 5/5,
debug 10/10, and the focused integer-division-overflow regression 1/1. Native enabled and disabled
retain identical full artifacts, issues, and observer visit counts. Every visited expression in the
cast fixture is observed once. The default-off setting is also asserted through the public API.

The instrumented commands above use private target `/tmp/pun-native-casts-target` for this slice.
The first command runs `--test native_lane --test callback_gather --test array_slice --test debug`.
A separate `--test coverage -- literal_integer_division_overflow_matches_php_and_phpstan` command
runs the existing arithmetic regression. Both use one Cargo job and two Rayon threads.
Fresh LCOV export from those five executables, intersected with added or replaced lines against
`11a57541`, measures **152/152 changed analyzer executable lines** and **39/39 changed test executable
lines**. There are no exclusions, gap entries, or private-helper tests. This is changed-line coverage,
not branch coverage or whole-analyzer coverage.

### Scalar conditional state

The conditional slice supports `if`, `elseif`, `else`, and ternaries with direct scalar guards,
negation, strict literal comparisons, and ordered integer comparisons. It uses the existing body walk.
`utils/conditional.rs` supplies native true-branch state after that walk visits the condition.
`statement/if.rs` carries false-branch state through the ordered `elseif` chain and records native
snapshots beside the existing continuing variable scopes. Bare and scalar-valued returns do not
contribute a continuing snapshot. Missing variables on one edge retain their when-defined type.
An unsupported contributing edge makes the joined native state unavailable.

Full PHPDoc-aware types still choose which `if` edges continue, including pruned branches that the
full walk visits for diagnostics. Those visits retain their native observations. A body skipped by
the full reconciler does not acquire synthetic observations or a guessed native continuation.
The supported policy is PHPStan's default `treatPhpDocTypesAsCertain=true`.

Ternaries have two distinct rules. Their native result selects values by native condition truthiness.
Their continuation selects one edge only for a full literal boolean, not for a truthy integer or string.
For native `false` with PHPDoc `true`, `flag ? (value = 1) : (value = 2)` therefore has native result
`2` but continuing native `value` equal to `1`. `expression/conditional.rs` publishes the native result
after the full result setter, which invalidates any previous native artifact at that span.

`native.rs` filters the bounded scalar maps without changing full locals or assertions. Strict integer
and string comparisons preserve PHPStan's decided-comparison behavior: an equal edge intersects with
the literal, while a full-decided unequal edge becomes `never` or leaves native state unchanged.
Ordered integer guards intersect ranges using checked boundaries. Native joins normalize the complete
truthy and falsy string partition without changing Mago's full-type combiner.

The authority is PHPStan 2.3.1 at `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`:
`Analyser/StmtHandler/IfHandler.php`, `Analyser/ExprHandler/TernaryHandler.php`,
`Analyser/ExprHandler/Helper/IdenticalNarrowingHelper.php`, `MutatingScope::applySpecifiedTypes()`,
and `ScopeOps::finishMerge()`. The `native-lane/conditions.php`, `condition-guards.php`,
`condition-edges.php`, `condition-boundaries.php`, and `condition-wrappers.php` fixtures have fresh
`dumpNativeType` captures.
Public Analyzer tests compare artifact and observer queries against those captures. They also compare
full artifacts, diagnostics, observer visits, and return-provider counts with native tracking disabled.
Pure wrappers retain any repeated operand visits already made by the full conditional analyzer.

Mixed truthiness, floating-point guard subtraction, additional numeric or casing refinements on native
string guards, effectful wrapped conditions, short-circuit conditions, general arithmetic conditions,
loops, arrays, objects, and exceptional effects remain unsupported. Existing supported named-call
transfers are unchanged. No second walk, provider call,
observer call, native-dependent rule activation, or coverage exclusion is added.

On unchanged native source `632c633a`, the first public regression fails at `conditions.php:6`:
the true branch reports no native type instead of PHPStan's `true`. The five new fixtures retain
**178 actual PHPStan native records**. The original scalar, operator, and cast captures are unchanged.
For each fixture, the oracle replaces only `expression; // native` with
`\PHPStan\dumpNativeType(expression);`, preserving source lines. From the repository root, its command is:

```sh
timeout 900 nice php .oracle/phpstan/vendor/phpstan/phpstan/phpstan.phar analyse \
	--configuration=/tmp/pun-native-conditional-research/phpstan.neon --level=3 \
	--error-format=json --no-progress --memory-limit=1G --debug \
	/tmp/pun-native-conditions-evidence/conditions.php
```

The disposable configuration sets `phpVersion: 80400` and a scratch `tmpDir` only.
The final JSON line supplies unmodified `phpstan.dumpNativeType` records. Exit 1 is expected.
The other four fixtures use the same command with their respective scratch filenames.

The clean-profile run passes **60 focused public tests**: native lane 16, callback gather 10,
array slice 6, debug 10, variables 4, dead code 4, mixed subtraction 9, and integer-division overflow 1.
Scoped rule sweeps pass Operators (12 cases) and Variables (51 cases). Scoped level sweeps pass
Comparison (404 cases), DeadCode (114 cases), and Variables (94 cases), retaining their existing gaps.
These sweeps are regression checks, not complete PHPStan parity.

The instrumented native command above also selects `--test variables --test dead_code
--test mixed_subtraction`. The separate arithmetic command selects
`--test coverage -- literal_integer_division_overflow_matches_php_and_phpstan`.
Rule and level runs select `--test rules` or `--test levels`, with `PUN_RULES_FILTER` or
`PUN_LEVELS_FILTER` set to the named directory and a trailing slash. All use the private target
`/home/user/workspace/target-native-conditions`, one Cargo job, two Rayon threads, and
`cargo llvm-cov --dep-coverage mago-analyzer --no-report` under `timeout 900 nice`.

Fresh LCOV export from those executables covers **397/397 changed analyzer executable lines**
against `632c633a`: native transfers 356, if statements 22, ternaries 13, conditional utility 5,
and if-scope initialization 1. Changed public test executable lines are **61/61**.
The measurement uses fresh profiles and unfiltered LLVM records, with no exclusions or private-helper
tests. This is changed-line coverage, not branch coverage or whole-analyzer coverage.

## Literal integer division overflow

`src/expression/binary/arithmetic.rs` uses checked remainder and division when folding integer division.
After the existing zero check, signed division overflow produces a literal float through the normal
numeric-result path. The matching `PHP_INT_MIN % -1` case produces literal integer zero instead of
falling back to general `int`. Other arithmetic precision and error-result handling are unchanged.

The reference is PHPStan 2.3.1's `Reflection/InitializerExprTypeResolver.php`, `getDivType()` and
`getModType()`, at the source revision above. `getDivType()` explicitly preserves the float result
when integer division has no remainder but overflows. PHP 8.5.12 on this 64-bit host agrees.

The public Analyzer regression is
`crates/pun-analyse/tests/coverage.rs::literal_integer_division_overflow_matches_php_and_phpstan`.
Its fixture directory is `tests/fixtures/coverage/integer-division-overflow/` in that crate.
The PHP file has no annotations. `(-9223372036854775807 - 1)` constructs the actual minimum integer.
The direct spelling `-9223372036854775808` is a separate control because PHP parses its positive
literal as a float before negation.

On unchanged arithmetic source `3d85e90f`, this public test panics at `arithmetic.rs:863:34`:
`attempt to calculate the remainder with overflow`. The first expression reaches that code without
an annotation, alternate walk, or file skip. The patched analyzer returns float
`9.223372036854776E+18` for minimum division by `-1` and integer `0` for the corresponding modulo.

The committed expectations come from the pinned PHPStan executable and actual PHP evaluation.
All 13 numeric results match their PHPStan dump and PHP runtime value. The controls include both
signed integer neighbors, minimum division by `1` and `-2`, ordinary integral division, positive and
negative fractional float division, negative modulo, and the direct overflowing literal spelling.
The two zero-divisor controls produce PHP `DivisionByZeroError` and PHPStan `*ERROR*`. The test
checks Mago's located `invalid-operand` diagnostics and unavailable native values for those controls.
Mago's pre-existing mixed full-type fallback after the invalid pair is not PHPStan `ErrorType` parity
and remains outside this patch. General non-integral integer division precision is also unchanged.

Capture the PHPStan expectations from the repository root with the same pinned executable:

```sh
mkdir -p /tmp/pun-native-arithmetic-oracle
sed -E 's/^([[:space:]]*)(.*); \/\/ result$/\1\\PHPStan\\dumpType(\2);/' \
	crates/pun-analyse/tests/fixtures/coverage/integer-division-overflow/literals.php \
	> /tmp/pun-native-arithmetic-oracle/literals.php
php .oracle/phpstan/vendor/bin/phpstan analyse --level=0 --error-format=json --no-progress \
	/tmp/pun-native-arithmetic-oracle/literals.php > /tmp/pun-native-arithmetic-oracle/result.json
jq '[.files[].messages[] | select(.identifier == "phpstan.dumpType") | {line,message,identifier}]' \
	/tmp/pun-native-arithmetic-oracle/result.json
```

The oracle exits 1 because dumps are diagnostics. The PHP runtime expectations evaluate each marked
expression independently with `eval('return ' . $expression . ';')`, recording `get_debug_type()` and
the value, or the caught exception's class and message. JSON uses `JSON_PRESERVE_ZERO_FRACTION`.
Neither expectation file is generated from Pun.

The focused test compares native tracking enabled and disabled: full expression types, references,
and issues are equal. The unchanged native suite also compares all public full artifacts and observer
counts, preserving the existing 29 scalar and 107 operator oracle expectations.

The clean-profile validation passes **36 tests**: the focused regression, native lane 10/10, callback
gathers 10/10, array slice 5/5, and debug 10/10. It uses one Cargo job, two Rayon threads, and the private
target `/tmp/pun-native-operators-target`:

```sh
CARGO_BUILD_JOBS=1 RAYON_NUM_THREADS=2 CARGO_TARGET_DIR=/tmp/pun-native-operators-target \
	CARGO_LLVM_COV_TARGET_DIR=/tmp/pun-native-operators-target/coverage \
	timeout 900 nice cargo llvm-cov --dep-coverage mago-analyzer --no-report \
	-p punphp-analyse --test coverage -- literal_integer_division_overflow_matches_php_and_phpstan
CARGO_BUILD_JOBS=1 RAYON_NUM_THREADS=2 CARGO_TARGET_DIR=/tmp/pun-native-operators-target \
	CARGO_LLVM_COV_TARGET_DIR=/tmp/pun-native-operators-target/coverage \
	timeout 900 nice cargo llvm-cov --dep-coverage mago-analyzer --no-report \
	-p punphp-analyse --test native_lane --test callback_gather --test array_slice --test debug
```

LCOV export from these five executables and the merged fresh profile, intersected with added or
replaced source lines against `3d85e90f`, reports **9/9 changed analyzer executable lines** and
**104/104 changed test executable lines**. No coverage exclusions, gap entries, or private-helper tests
are used. This measures changed executable lines, not branch coverage or the whole analyzer.

## Full expression arithmetic and global constants

These changes use the same Mago 1.57.0 package and PHPStan 2.3.1 revisions listed above.
They preserve the separate signed-division overflow correction documented above.
No dependency versions change.

| File | Change |
| --- | --- |
| `src/expression/binary/arithmetic.rs` | Keep non-finite float results and evaluate literal float remainders after PHP integer conversion (`modulo_integer()`). `definite_arithmetic_runtime_error()` detects a zero `%` divisor through the same conversion, replacing upstream's literal-`0.0` float check. |
| `src/expression/constant_access.rs` | Honor authoritative metadata and reuse evaluated declaration values (`context.constant_types`). |
| `src/context/mod.rs` | Retain evaluated global constant values (`constant_types`) across function-local artifacts in one file analysis. |
| `src/statement/constant.rs` | Save initializer values produced by the full expression analyzer. |

Upstream 1.61 now restricts the namespace fallback for qualified and imported names, and selects the
platform type by the resolved constant's name, so those two parts of the original patch are upstream code.

Pun's `crates/pun-analyse/src/codebase.rs` supplies exact numeric builtin metadata from
PHPStan's exported symbols. The metadata includes `INF`, `NAN`, and the platform unions for
`PHP_INT_SIZE`, `PHP_INT_MAX`, and `PHP_INT_MIN`. Explicit metadata takes precedence over Mago's
platform approximation. That approximation remains the fallback for builtin PHPDoc types.
Platform handling uses the selected symbol's name and builtin flag, not the alias at its use site.

The arithmetic reference is PHPStan's
[`InitializerExprTypeResolver::getModType()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Reflection/InitializerExprTypeResolver.php#L1397-L1455).
Both scalar operands become integers before `%`. Integer operands remain integers throughout,
including values above `2^53`. Float conversion follows PHP's `zend_dval_to_lval`: truncate,
wrap modulo `2^64`, and convert non-finite values to zero. Divisor checks use the converted value,
so `0.9`, `INF`, and `NAN` are zero divisors. The signed minimum modulo `-1` is zero, not a Rust panic.
Float arithmetic retains `INF` and `NAN` instead of discarding them as general `float`.

The constant reference is
[`ConstantResolver::resolveConstant()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ConstantResolver.php#L66-L95)
and its `resolvePredefinedConstant()` implementation. A qualified or imported missing constant
cannot fall back to a global constant with the same short name. Evaluated initializer values are
keyed by the selected declaration's span, including its file identity. Explicit declared types
retain their precedence. No variable type is replaced with a declaration: reassignment and assertion
narrowing still use the actual inferred value.

### Arithmetic and constant verification

The new public `duplicate_array_keys::full_arithmetic_and_constant_resolution_match_phpstan` test
compares all 43 diagnostics in `fixtures/duplicate-array-keys/expected-full-constants.json`.
The capture command, from that fixture directory, is:

```sh
php /home/user/workspace/repo/.oracle/phpstan/vendor/bin/phpstan analyse \
	-c full-constants.neon --no-progress --error-format=json |
	jq '.files |= with_entries(.key |= split("/")[-1])' > expected-full-constants.json
```

Before the patch, the five duplicate diagnostics for `OVERFLOW`, `NONFINITE`, `MODULO`, and
`QUALIFIED_SIZE` are absent. Runtime overflow and non-finite subtraction produce general `float`.
After the patch, all nine duplicate-array-key public tests pass. The new fixture also checks
runtime expressions, both float wrap directions, integer precision, builtin aliases, source
shadowing, missing qualified constants, zero divisors, unknown operands, reassignment, and assertion
narrowing. The retained division control still produces `9.223372036854776E+18`.

The combined suites pass **36 public tests and three unit tests**: duplicate array keys, array
slicing, callable origins, debug shape metadata, and callback gathers. The exported Arrays fixtures
match **5/5 duplicate-key cases and 1/1 offset case**, with no new failures. The old worktree's
runner still exits 101 because its gap list contains the now-passing `testDuplicateKeys` case.
Main already removed that stale gap. This patch does not edit the list.

Fresh changed executable-line coverage against this slice's parent is **49/49**, without exclusions:
arithmetic 24/24, constant access 16/16, declaration recording 5/5, context initialization 1/1,
and Pun's builtin metadata 3/3. Coverage comes from the nine public duplicate-key tests alone.
The instrumented command is:

```sh
CARGO_BUILD_JOBS=1 RAYON_NUM_THREADS=2 CARGO_TARGET_DIR=target-array-duplicate-keys \
	CARGO_LLVM_COV_TARGET_DIR="$PWD/target-array-duplicate-keys/coverage" \
	timeout 900 nice cargo llvm-cov test --dep-coverage mago-analyzer \
	-p punphp-analyse --test duplicate_array_keys --no-report
```

The measurement merges that executable's fresh raw profile with `llvm-profdata merge -sparse`,
then uses `llvm-cov export -format=lcov` directly. The intersection with added production lines
includes `codebase.rs` and the four analyzer files in the table. Cargo's dependency-name report
filter excludes this local patched path, so its empty report is not the measurement.

### Global initializer resolution before inference

The original file-context cache misses a declaration after the consuming function or in a
scanned-only file. `const KEY = 5.9 % 2.0` therefore gives a copied variable `float|int`, although
the array rule independently recovers its value `1`.

Pun's `codebase::resolve_initializers()` now resolves referenced global declarations before the
normal inference walk. It uses the same production expression evaluator as array initializer
recovery, not another arithmetic implementation. The resolver retains only already-loaded global
declaration files alongside the analysed sources. Composer's lazy scan rounds do not change.
Only referenced initializers and their dependencies are evaluated. Other function bodies and
declarations in a scanned file are not analysed.

Each evaluation keeps the original file identity, resolved imports, and namespace. It runs an
isolated expression statement against the declaration metadata, without publishing diagnostics
or observer events. A declaration-span recursion guard removes the active approximation while
resolving dependencies, matching `ConstantResolver`'s mixed recursive lookup. Completed values
become authoritative declaration metadata, so ordinary assignments and later assertions see the
same types. Global PHPDoc `@var` tags do not widen the reflected value. Builtin platform unions
keep their existing metadata and are not reevaluated.

When Mago's mixed operand loses the scanner's general `int|float` bound, the resolver preserves
that bound with PHPStan's benevolent-union marker. The marker survives dependent numeric joins.
Neither path manufactures a literal value for a cycle. Failed evaluations retain the original
metadata. This does not implement general runtime evaluation of `define()` expressions that
depend on a caller's local variables or function-specific dynamic return providers.

`tests/constant_initializers.rs` compares full public diagnostics with PHPStan 2.3.1, including
forward declarations, scanned dependencies, copies, reassignment, assertion narrowing, platform
unions, recursive declarations, global PHPDoc, namespace identity, and literal `define()` values.
The lazy-autoload control has an unreferenced file with a conflicting constant: scanning that
file would change the observed value from `1` to `99`.

Capture the expectations from `crates/pun-analyse/tests/fixtures/constant-initializers/`:

```sh
php /home/user/workspace/repo/.oracle/phpstan/vendor/bin/phpstan analyse \
	-c phpstan.neon --no-progress --error-format=json |
	jq '.files |= with_entries(.key |= split("/")[-1])' > expected-phpstan.json
```

The `global.neon`, `cycles.neon`, and `autoload.neon` captures use the same command with their
matching `expected-*.json` names. The autoload oracle explicitly scans the selected declaration;
Pun's public control discovers that file through Composer instead. Array key and unpacking code,
providers, native state, conversion, mappings, and gap lists are unchanged.

Verification matches all 29 fresh oracle diagnostics, including 28 full-type dumps. The combined
public regressions pass 73 tests, and the exported `Constants/` and `Arrays/` rule filters pass
without changing saved expectations. Fresh LLVM profiles cover all 165 changed executable lines
in `codebase.rs`, measured against `9bc30d06` without exclusions.

## PHPStan variable scope transfers

`context/variable_scope.rs` ports variable-holder certainty and conditional holders alongside the
running expression types. Its references are PHPStan 2.3.1's `ScopeOps::mergeVariableHolders()`,
`createConditionalExpressions()` and `matchConditionalExpressions()` at the revision above.
The state clones with `BlockContext`; it does not share mutable branch state or perform another
syntax walk to reconstruct control flow.

Continuing `if`, switch and loop edges join actual incoming scopes. Disjoint guard values can retain
both a variable's presence and its explicit absence in the opposite branch. Assignments invalidate
dependent holders. Include/extract and standalone annotations update certainty at their transfer
points. Builtin input-reference parameters do not create variables, while output references still do.
Try/catch snapshots follow throw points even when exception diagnostics are disabled.
`statement/try.rs` deliberately discards upstream 1.61's catch and finally scope changes: the filtered
`FinallyScope { locals }` entry snapshot, the end-only try's first-catch replacement, and the finally
block's narrowing of the continuing locals. Pun had already replaced upstream's `FinallyScope::locals`
merges, and `FinallyScope` keeps only Pun's `break_depth` and `exits`. PHPStan's `TryCatchHandler`
builds each catch and finally entry from throw-point scopes, which `FinallyScope::exits` and
`variable_throw_scopes` supply. Impossible
branches still publish diagnostic observations, but their break, continue and throw edges do not
contribute to the enclosing flow.

Unreachable `else` bodies reconcile the negated conditions before publishing observations. An exhaustive
`int|string` split therefore passes `never` to an `assertNever()` call, while an incomplete split retains
the uncovered type. Only actual assignment statements defer their target's `@var` handling to the
assignment analyzer. A standalone annotated global read receives its type before observation, without
creating an absent function-local variable. The original four-mode variable expectations remain unchanged.

The changes span `artifacts.rs`, block/if/loop contexts, assignment and variable analysis, function
calls and invocation post-processing, include/throw, reconciliation, statement control flow and
annotation handling. Pun's `rules/variables.rs` consumes the live observations for DefinedVariableRule
and CompactVariablesRule. Missing observations remain unknown, never definitely absent.
Overlapping guard-type subtraction remains conservative.

Public `variables` tests compare the four-configuration matrix, flow fixture and transfer controls
with fresh PHPStan diagnostics. The exported Variables fixture group covers both rules. The inline
`convergence` tests also check the incoming-edge joins. Integration retains native locals and paired
artifacts, and keeps the definedness hook observational so speculative callback gathers cannot publish
its events. No dependency pins or native-dependent rule activation change.

## Array assignment certainty

`src/expression/assignment/array_assignment.rs::analyze()` invalidates certainty at the final root
transfer. Invalidating the root also removes stale absence and conditional holders for its descendant
paths. The written root loses its possibly-undefined flags. Other locals retain their correlations.
This happens after every index is read and after the fallible property update, not during the
intermediate array-type calculations. In 1.61 the `invalidate_variable_certainty()` call sits just
before upstream's root insert and its new `assigned_variable_ids` entry, after upstream's
`pin_open_type_parameters()` has fixed an `ArrayAccess` root's open type parameters.

Without this transfer, `$a[$t] = []` can retain the absence established by `!isset($a[$t])`.
Input-reference handling then skips `array_unshift()`'s mutation. The existing level-4
`Arrays/DeadForeachRuleTest::testBug2457` consequently reports a false `foreach.emptyArray` at line 24.
PHPStan 2.3.1 reports no errors. No loop or reporting-rule changes are needed.

The public `array_assignment_certainty` tests add precise non-loop mutation checks for assigned
dynamic and nested paths. Both dumps change from `list<int>` to PHPStan's `non-empty-list<int>`.
The controls retain unrelated correlated absence, forget a mutated discriminator, and report an
undefined index. A public Analyzer observer also checks that a root used as its own nested index
remains absent during the index read and becomes defined only after the write.

Capture the oracle from `crates/pun-analyse/tests/fixtures/array-assignment-certainty`:

```sh
php /home/user/workspace/repo/.oracle/phpstan/vendor/bin/phpstan analyse \
	-c phpstan.neon --no-progress --error-format=json |
	jq '.files |= with_entries(.key |= split("/")[-1])' > expected-phpstan.json
```

Fresh LLVM profiles from the focused tests and their array, variable, callback, dead-code, and native
controls cover **4/4 changed production executable lines**. No exclusions or gap entries change.

## Assignment certainty and null-coalesce scopes

`expression/assignment/mod.rs` clears the two possibly-undefined flags on a local's assigned type.
The source expression keeps its flags. PHPStan's
[`AssignHandler`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/AssignHandler.php#L1361-L1371)
assigns a direct local with certainty `yes`, independently of the source value's availability.
This prevents an optional array offset or a coalesced property from making its assigned local optional.

`expression/binary/null_coalesce.rs` joins the isset-success scope with the RHS scope through the shared
variable-scope operations. It narrows the existing root local without evaluating the LHS twice.
An absent root stays absent. A `never` RHS contributes no continuing scope, and the surviving LHS is
non-null rather than truthy. PHPStan's
[`CoalesceHandler`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/CoalesceHandler.php#L88-L105)
uses the same join, including RHS variable effects when the LHS is statically known.
This join replaces two upstream 1.61 additions: the `IsIsset` reconciliation of the LHS after a `never`
RHS (`$x ?? throw ...`) and the `merge_conditional_locals()` merge after an assigning RHS. As in
upstream 1.61, the isset-success LHS value (`non_null_lhs_type`) is not possibly undefined.
The expression's result-type selection and the skipped RHS's exception isolation stay unchanged.
The passive native lane gains no transfers.

`crates/pun-analyse/tests/coalesce_scope.rs` compares public diagnostics and type dumps with PHPStan 2.3.1.
The fixture covers copied offsets, optional creation and reassignment, known-null and known-set operands,
an absent LHS, self-assignment, and a terminating RHS. Regenerate its oracle with
`scripts/export-analyse-expected.py crates/pun-analyse/tests/fixtures/coalesce-scope`.
The unchanged level-1 and level-4 Variables fixtures also cover bug-10577, pr-4372, bug-14459, and
unnecessary-null-coalesce-side-effects. No existing fixture expectation or gap is changed by this patch.

## Template array-offset refinement

`src/reconciler/mod.rs::adjust_array_type` refines the live constraints of template parameters through
the same offset transfer as ordinary arrays. It preserves surviving union members and propagates the
whole refined inner union into its parent once. Same-identity template offsets intersect their live
constraints explicitly because the general template comparator identifies parameters by name and scope.

The PHPStan 2.3.1 references are `MutatingScope::specifyExpressionTypeInPlace`,
`TypeCombinator::intersect`, `TemplateUnionType::filterTypes`, and
`ConstantArrayType::setOffsetValueType`. PHPStan combines compatible open shapes before refinement.
The patch reuses Mago's shared combiner on the current constraint. A declared shape template's
constant-array constructor omits open extras, and its offset builder produces a plain shape;
other template forms retain their name, defining entity, and intersections. Declaration metadata
establishes only the shape classification. Its original values never replace the refined constraint.
This distinction prevents a general array with newly known offsets from becoming a sealed shape.
An alternative that already satisfies the offset constraint retains its template identity, matching
`TypeCombinator::intersect`'s supertype check before the constant-array builder.

Public oracle fixtures live in `tests/fixtures/renamed-named-argument/` under `pun-analyse`.
`template_offset.php` reproduces the missing named-argument warning after an offset assertion.
`template_offset_controls.php` checks open and closed alternatives, branch joins, reassignment,
unrelated offsets, nested templates, tuple and list constraints, class templates, and general arrays.
Run its `oracle.php` generator with the pinned PHPStan 2.3.1 PHAR, then run
`cargo llvm-cov --dep-coverage mago-analyzer --no-report -p punphp-analyse --test renamed_named_argument`.

`reconcile_keyed_types` also invokes the parent transfer for an unchanged, defined offset when every
live parent alternative proves that the offset is required. Cached or fallback value types alone do
not prove existence. Unreachable values, undefined values, negative existence assertions, and empty
checks cannot take this path. The existing changed-variable, certainty, and descendant-invalidation
gates remain unchanged, as do native state, invocation, and plugin dispatch.
`template_offset_certainty.php` checks absent and optional offsets, optional siblings, unreachable
conditions, closed union alternatives, required list offsets, and string offsets against PHPStan.

## Resolved argument observations

Expression hooks receive `before_arguments()` after invocation resolution and before argument analysis.
Pun's variable observer uses the resolved parameter metadata instead of resolving a receiver before its
expression has run. This matches PHPStan's MethodCallHandler and ArgumentsHandler ordering and removes
the observer's duplicate function/method lookup. Computed, chained and nullsafe receivers now use the
same output-reference contract as local receivers. Non-nullable native input references still report
undefined reads; PHPStan's built-in input/output classification remains authoritative.

The dispatcher applies the existing observer exclusion during raw callback gathering. It does not call
expression hooks twice, perform a second expression walk, or introduce a native-type transfer.
`pun-analyse/tests/variables.rs` checks computed reference receivers against four fresh PHPStan 2.3.1
configuration captures, including ordinary input-reference controls.

## Coalesce RHS narrowing and failed variable reads

`expression/binary/null_coalesce.rs` reconciles the already-evaluated LHS into the inverse-isset scope
before evaluating the RHS. PHPStan's `CoalesceHandler` skips this certainty reduction for a surely-set
plain `??` operand. Its `AssignOpHandler` still applies the counterfactual reduction for `??=`.
Mago's synthetic binary preserves the assignment operator's three-byte span, distinguishing it from
the two-byte plain operator without a second expression walk or a context-wide assignment flag.

`expression/variable.rs` returns the shared codex error value for an ordinary read when the live scope
knows the variable is absent. PHPStan's `VariableHandler::createTypeCallback` returns `ErrorType` in
that case. Reference creation still runs before the read result is selected and, as in upstream 1.61,
reads `null`; an input-reference span in `variable_state.non_creating_references` skips that creation
path. An undefined variable read inside `isset()` or `unset()` keeps Pun's `mixed`, not upstream's
`null` for unset reads, and the merge drops upstream 1.61's `has_extracted_variables()` checks (see
the `extract()` note under "Foreach body and exit-scope pollution"). Pun converts the marked mixed
value to its existing `Type::Error`.
This preserves the error through self-coalescing assignment instead of replacing it with `mixed` or
the LHS's earlier concrete type. The passive native lane gains no new transfer.
Pun's level helper still treats this error as implicit mixed when level 10 checks it, matching
`RuleLevelHelper::findTypeToCheckImplementation()` before its mixed/error fallback.

The existing `coalesce_scope` oracle fixture includes nullable RHS reads, known-set plain operators,
counterfactual assignment operators, optional self-assignment, and absent self-assignment. Its saved
diagnostics come from PHPStan 2.3.1 through `scripts/export-analyse-expected.py`.

## Named variadic reference arguments

`invocation/analyzer.rs::find_named_parameter_offset` binds an unmatched named argument to the final
variadic parameter. PHPStan's `ArgumentsNormalizer::reorderArgs()` and `ArgumentsHandler::processArgs()`
use that parameter for both type checking and reference writes. Retaining only the argument's allowed-read
observation would hide the initial undefined read but leave subsequent reads incorrectly undefined.

Pun's resolved argument observer also reads callable-signature parameters. Closure parameters have no
separate native reflection in PHPStan; typed closure and callable output references can create variables,
while a named function's non-nullable native reference remains an input. The public `variables` fixture
checks positional, named, variadic, arrow, and typed-callable outputs alongside ordinary value and native
input-reference controls. Expectations come from PHPStan 2.3.1.

## Generic array keys after unset

`src/statement/unset.rs` (`unset_member()`, `unset_keyed()` and `subtract_key()`) ports generic key
subtraction from the same PHPStan 2.3.1 revision. The references are `ArrayType::unsetOffset()` at lines 519–537,
`TypeCombinator::doRemove()`, and `TemplateTypeTrait::tryRemove()` at lines 399–423.

A single literal integer or string offset removes that value from a generic array's key type.
The existing strict literal reconciler supplies integer range splitting, finite string removal,
and the non-empty-string refinement for removal of the empty string. No second scalar evaluator
or rule-local type reconstruction is added. Empty key domains become empty constant arrays.
Unknown offsets and unions of offsets do not subtract a particular key.

Template keys keep their name, defining scope, intersection metadata, and union flags while their
bounds narrow recursively. A compatible literal offset on a generic template array returns an
ordinary array, matching PHPStan's `new self` in `ArrayType`. Disjoint and unknown offsets keep
the outer template identity. Template arrays with additional intersections or known-item
refinements do not enter this new projection path.

An open shape retains its empty known-item map after its last explicit key is removed. This
prevents a later unset from mistaking the remaining open shape for a generic array and subtracting
its extra keys. The public repeated-unset control distinguishes these two representations.

### Generic unset verification

Public fixtures `unset/generic-keys.php` and `unset/generic-key-identities.php` use PHPStan's
actual JSON diagnostics at level 0 and PHP version 80400. Their tests compare every message,
identifier, line, tip, and ignorable flag. No diagnostic is filtered or suppressed.

Before this patch, `unset/template-arrays.php:38` reports `array<int, int>` instead of
`array<int<min, -1>|int<1, max>, int>`. After the patch, that fixture passes in full.
All 18 oracle diagnostics in `generic-key-identities.php` match. Those controls include finite
template exhaustion, unchanged template arguments, scalar value templates, numeric-string key
normalization, nonnumeric string keys, and repeated unsets on an open shape.

The combined public run passes 34 tests and retains two failing tests. Array metadata (1),
array slicing (5), callable origins (2), debug types (10), and duplicate keys (9) all pass.
The unset suite passes 7 of 9 tests. The exported Arrays harness passes. The exported UnsetRule
harness matches 9 of 10 cases and retains the existing nested-invalid-offset failure.

Fresh changed executable-line coverage against `712ce49a` is **51/51**. The six public test
executables above provide the profiles. No coverage exclusion or private-helper test is used.
The instrumented command is:

```sh
CARGO_BUILD_JOBS=1 RAYON_NUM_THREADS=2 CARGO_TARGET_DIR=target-unset-rule \
	CARGO_LLVM_COV_TARGET_DIR="$PWD/target-unset-rule/coverage" \
	timeout 900 nice cargo llvm-cov test --dep-coverage mago-analyzer \
	-p punphp-analyse --test unset --test array_metadata --test array_slice \
	--test duplicate_array_keys --test debug --test callable_origins --no-report
```

### Retained unset boundaries

The failing tests keep these oracle expectations active:

- `generic-keys.php:98–99`: mixed and benevolent array keys require `mixed~0`. Mago's mixed
  representation cannot retain an excluded literal.
- `generic-keys.php:108`: the public converter renders an empty open shape as a generic array.
- `generic-keys.php:116`: an `isset`-refined generic array needs key subtraction together with
  `hasOffsetValue(5, string)`. Mago's known-item representation also describes open constant
  shapes, whose extra keys must not be subtracted. This patch does not guess which source produced it.
- `generic-keys.php:137–138`: PHPStan seals a template constant-array mutation because the
  `TemplateConstantArrayType` constructor omits its bound's unsealed metadata from the parent.
  The current template-bound representation does not preserve that distinction.

Generic non-key offsets still need shared PHP scalar-to-key conversion. This patch does not add
an engine-wide error type, widen incoming declarations, change a gap list, or activate a rule mapping.

## Virtual offset-unset write-back

`src/statement/unset.rs` (`write_back()`, `set_existing()` and `set_existing_items()`) ports the
virtual assignment from PHPStan 2.3.1, revision `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`. Its sources are
`Analyser/StmtHandler/UnsetHandler.php:110–151`, `Analyser/ExprHandler/AssignHandler.php:1803–1850`,
`Type/ArrayType.php:460–517`, `NullType::setExistingOffsetValueType()`, and
`ConstantArrayTypeBuilder::setOffsetValueType()`.

The unset receiver comes from its stored expression result, not just a cached local. A scalar
receiver becomes `get_error()`. The write-back walks already-evaluated containing offsets from
the inside out and updates their mutable root. It never evaluates an index again, dispatches an
expression observer, or replaces an incoming expression artifact. Each union keeps its source flags.
Null remains null, including a null containing receiver.

Finite union keys join single-key write alternatives instead of overwriting every key strongly.
`src/expression/assignment/mod.rs` exposes the existing array updater,
`array_assignment::update_type_with_key_values()`, within the crate for this transfer. Upstream 1.61
added that function's `definite` parameter; `set_existing()` passes `true`, which keeps the pre-1.61
behaviour. The merge also drops upstream 1.61's `write_back_to_holding_arrays()`, which `write_back()`
already covers. No second expression evaluator is added. Root writes invalidate descendants and
variable certainty through the existing `BlockContext` APIs, then record the virtual assignment.

Generic containing arrays use `ArrayType::setExistingOffsetValueType()` rather than ordinary assignment.
They keep their key type, listness, and existing non-empty guarantee. A write does not assert that an
offset exists. Written shapes update their present keys in each original shape, retaining required keys.
Optional writes combine their values without making an existing required key optional.
The constant-array extractor recognizes sealed keyed arrays, fixed lists, and template bounds.
Shape alternatives stay separate inside Mago so its array combiner does not discard their non-empty
guarantee. Pun's PHPStan type combinator performs the final union reduction.

This patch requires the maintained codex error marker and Pun's conversion of `TMixed::is_error()`
to `Type::Error`. Validation imports the codex parent-default and error-marker commits as dependencies.
A disposable workspace copies only the converter's error-marker clause into the older Pun source.
Neither the validation dependencies nor that converter change belong to this patch.

### Virtual unset verification

The unchanged analyzer leaves the scalar root as `3`, preserves invalid nested leaves as `1`,
fails to propagate valid nested removals, and emits the extra `unset.php:18` diagnostic.
The patch makes all ten exported `Variables/UnsetRuleTest` cases pass, including that regression.
Public oracle controls also prove copy isolation, sibling preservation, reassignment, cached-offset
invalidation, one index increment, weak union writes, nullable parents, and property roots.

`unset/write-back.json` contains all 63 diagnostics from the actual PHPStan 2.3.1 oracle, at
level 0 and PHP version 80400. The public test retains every diagnostic and its flags.
It currently matches 55 of 63 diagnostics and fails on the boundaries listed below.
No gap, ignore, expectation filter, or rule-local suppression is added.

`unset/generic-parents.json` records 12 fresh oracle diagnostics, all matching the public analyzer.
Its asymmetric controls cover preserved required child keys, scalar errors, empty written shapes,
list parents, optional union writes, fixed-list values, template bounds, and copies.
The ordinary assignment updater previously made generic parents non-empty and optionalized a required
surviving child key. The dedicated existing-offset transfer fixes both differences.

The combined public run passes 37 tests and retains three failing tests. Array metadata (1),
array slicing (5), callable origins (2), debug types (10), duplicate keys (9), and the scoped
UnsetRule harness (1) pass. The unset suite passes 9 of 12 tests. Exported Arrays, DefinedVariable,
CompactVariables, ReadOnlyProperty, and OffsetAccessWithoutDimForReading fixtures also pass.
The existing generic-key oracle failures remain unchanged.

The third retained public failure checks the existing `Properties/data/bug-13856.php` fixture.
A fresh PHPStan run confirms its two exported diagnostics, including `unset.offset` at line 73 on
`ArrayObject<*NEVER*, *NEVER*>`. The scoped MissingReadOnlyPropertyAssignRule harness reproduces
only that missing diagnostic. Shared constructor, property, and offset inference is a separate patch.

Fresh changed executable-line coverage is **162/162** for this write-back patch and **213/213**
for generic key subtraction plus write-back against `712ce49a`. No exclusion is used.
The visibility-only module change adds no executable line. The measurement uses fresh profiles
from these public tests and exports LCOV from their seven current executables:

```sh
CARGO_BUILD_JOBS=1 RAYON_NUM_THREADS=2 CARGO_TARGET_DIR=target-unset-rule \
	CARGO_LLVM_COV_TARGET_DIR="$PWD/target-unset-rule/coverage" \
	PUN_RULES_FILTER=Variables/UnsetRuleTest \
	timeout 900 nice cargo llvm-cov test --dep-coverage mago-analyzer \
	-p punphp-analyse --test unset --test array_metadata --test array_slice \
	--test duplicate_array_keys --test debug --test callable_origins --test rules \
	--no-report --no-fail-fast -- --test-threads=2
```

Validation uses the disposable workspace's manifest for the converter clause described above.
Profiles are merged with `llvm-profdata merge -sparse`. `llvm-cov export -format=lcov` reads
those profiles and the exact executables from that run, without older binaries or profiles.

### Remaining write-back boundaries

- `write-back.php:81–83`: the weak-write values and optionality match, but shape key order does not.
  Mago stores keyed items in a `BTreeMap`. Pun restores source order only for identical key sets,
  so mutated union shapes lose their original order.
- `write-back.php:98`: PHPStan's UnsetRule reads the statement-entry scope for both targets.
  Pun observes the second target after the first virtual mutation and misses its original scalar error.
  The rule needs an entry-scope type-read contract. Deferring mutation or evaluating targets again
  would break the stored-result transfer.
- `write-back.php:127,165,185,194`: the shared offset and variable readers still supply synthetic
  null for missing accesses, absent variables, and the null arm of nullable offset reads.
  PHPStan supplies ErrorType and discards error-valued arms when another offset-read arm succeeds.
  The write-back preserves the received types instead of guessing whether a null is synthetic.
  The independent real-null controls prevent replacing every null with ErrorType.

Unsealed constant-array-valued generic parents remain outside the sealed-shape extraction contract.
The existing `generic-keys.php:98–99,108,116,137–138` failures retain their original oracle expectations.
These boundaries and the retained generic-key failures still prevent whole-rule parity.
This patch does not activate a rule mapping or change the shared readers, converter, or observation API.

## Empty-array template inference

`invocation/template_inference.rs` retains empty input arrays for generic container parameters.
PHPStan 2.3.1's `ArrayType::inferTemplateTypes()` infers their iterable key and value as `never`.
Constant shapes still infer only from matching keys, so an absent optional key does not supply a
template value. Pun overlays exported empty-array constructor defaults before invoking this path;
Mago's nullable API-stub default is not the runtime value for ArrayObject and ArrayIterator.
`generic_defaults/empty-arrays.json` retains the actual oracle's 15 diagnostics, including populated
controls, optional shapes, generic empty lists, readonly assignment, and invalid unset offsets.

## Template constant-array unset reconstruction

`src/statement/unset.rs` (`unset_member()`, `constant_array()` and `unset_keyed()`) distinguishes a
declared template constant-array bound from a generic array with known offsets added by flow analysis.
The declaration comes from `TypeResolutionContext`, matched by template name and defining entity.
The transfer preserves the current inferred items and template identity. It does not replace the
current value with the declaration's bound.

The reference is PHPStan 2.3.1 at revision `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`:

- `Type/Generic/TemplateConstantArrayType.php:23–66`: the parent constructor omits unsealed
  extras. `recreate()` builds the new bound from that sealed parent.
- `Type/Constant/ConstantArrayType.php:1375–1505`: a matching literal removes a key. Finite
  unions and general keys make matching items optional. A match still calls `recreate()` when
  the matching item was already optional. A disjoint offset returns the original type.

`unset_keyed()` reports whether the constant-array branch recreates its type, not whether the
new map differs by value. A template constant-array mutation discards unsealed parameters only
when that flag is true. Unchanged offsets preserve the original displayed bound.
Pun's existing `rules/unset.rs::has_offset()` helper checks a template constant array against
its sealed parent while retaining the unsealed bound in the diagnostic. Statement-entry
observations and the shared expression readers are unchanged.

`unset/template-open-shapes.json` records 20 diagnostics from the real oracle with PHP 8.4.
Its public test covers copies, unchanged literals and unions, required and already-optional keys,
general strings, class and method templates, ordinary open shapes, and an offset-refined generic
array that must not become a sealed template shape. No existing expectation changes.

Fresh instrumented public tests cover **38/38 changed executable lines** against this follow-up's
parent: 32 in the maintained transfer and 6 in Pun's unset offset helper. No exclusions or
private-helper tests contribute to that count. The combined run uses the seven-target command
above directly in this worktree, not the earlier disposable manifest.
It passes 38 tests and retains three failures: the remaining generic-key dumps, bug-13856, and the
write-back fixture's shared reader, statement-entry observation, and shape-order differences.
Separate exported Arrays, DefinedVariable, CompactVariables, and ReadOnlyProperty checks pass.
The exported UnsetRule cases match 10 of 10, and the generic-key diagnostics improve from 30 of 36
exact matches to 32 of 36.

Validation uses the exact `expression/variable.rs` and `types/convert.rs` error-reader versions
from main `d357ffbb`. Those validation-only changes are not part of this follow-up. On this base,
the write-back fixture still matches 55 of 63 oracle diagnostics, and bug-13856 still lacks its
line-73 diagnostic. All saved expectations remain active.

### Remaining representation boundaries

The original `generic-keys.php:137–138` diagnostics now match. Four dump mismatches remain:

- Lines 98–99 require `mixed~0`. Neither maintained `TMixed` nor Pun's `Type::Mixed` stores a
  subtracted literal. A shared representation and its operations are required.
- Line 108 retains an empty known-item map with unsealed parameters. The converter's
  `array()` shape guard requires a nonempty map, so it renders that value as a generic array.
- Line 116 requires key subtraction together with `hasOffsetValue(5, string)`. Pun's accessory
  model has no `HasOffsetValue`. Mago also uses the same keyed-array representation for declared
  open shapes and generic arrays refined by offsets. Those cases require distinct unset
  transfers. This patch does not guess from the map contents or restore a wider declaration.

Indirect template bounds and unsealed constant-array-valued generic parents remain outside this
direct keyed-bound correction. Whole-rule parity remains incomplete. The gap list and rule mapping
are unchanged.

## Failed-read arguments and string offsets

These corrections build on `1cc0e2fe`, which retains ErrorType for failed variable and offset reads
and discards failed union arms when another offset-read arm succeeds. Real null values remain null.
The reference is PHPStan 2.3.1 at `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`:
`Type/ErrorType.php`, `Rules/FunctionCallParametersCheck.php`, `Type/StringType.php:70–84`, and
`Type/Constant/ConstantStringType.php::getOffsetValueType()`.

`src/invocation/arguments.rs::verify_argument_type()` returns before type verification for an ErrorType
input. It does not skip argument evaluation, binding, reference checks, or reference output writes,
which run separately. Genuine string, mixed, null, and false argument errors remain active.
This is commit `6aee6d16`.

`src/utils/expression/array.rs::handle_array_access_on_string()` returns ErrorType when the evaluated
index type cannot contain an integer. The predicate visits union members and template constraints.
It does not use argument compatibility: PHP accepts integers for float parameters, but a float index
has PHPStan `isInteger()` certainty No. Numeric strings are also definitely noninteger index types.
Integer-capable unions, mixed, scalar, numeric, and array-key types retain the existing read value.
During isset analysis, the helper uses the same absent-value placeholder as keyed-array reads so
coalesce takes the fallback branch. Index diagnostics still use the original evaluated index type.
No index is evaluated again. This is commit `80b661cd`.

### Failed-read verification and remaining boundaries

Public tests are `crates/pun-analyse/tests/failed_arguments.rs` and `failed_string_offsets.rs`.
Their fixtures and fresh PHPStan JSON outputs live in `tests/fixtures/failed-reads/` under that crate.
The argument fixture uses level 9; the string-offset fixture uses level 0. Both use PHP version 80400.

Before the argument correction, the maintained analyzer reports 12 argument-type errors where the
oracle reports six. The corrected verifier retains exactly those six genuine errors, plus independent
binding and reference diagnostics. The test also checks index evaluation and reference output types.
The initial string fixture reproduces 11 wrong results among 20 dumps. The expanded regression matches
all 29 oracle dumps, including invalid literal and general indexes, template bounds, copies, float
postincrement, valid and uncertain indexes, and coalesce. The copied string-offset compound-assignment
control has no secondary `assignOp.invalid` diagnostic.

Validation on `1cc0e2fe` plus these two corrections passes all 53 non-unset public checks in the focused
matrix, including callbacks, native state, variables, coalesce inputs and scopes, incoming isset,
array metadata, array slicing, assignment certainty, dead code, and the scoped exported
`Arrays/OffsetAccessAssignOpRuleTest` fixtures. This uses the harness on that base, not later main's
stricter combined level sweep. Loop-convergence tests pass 9/9.

The unchanged raw array-access tests pass 2/3. `negated_isset_narrows_parent_array_type` retains two
extra `MixedArgument` diagnostics from echo's separate
`common/construct.rs::verify_construct_input_type()`. That verifier is outside these corrections.
A fresh PHPStan level-9 control reports only the two primary offset diagnostics; PHPStan's
`Rules/Cast/EchoRule.php` skips ErrorType inputs.

The same base retains three public unset failures: `readonly_array_access_offset_keeps_constructor_arguments`,
`generic_key_subtraction_matches_phpstan`, and `virtual_unset_write_back_matches_phpstan`.
They concern constructor defaults, generic key metadata, shape order, and statement-entry observations.
The failed-read values at `write-back.php:127,165,185,194` are corrected by the shared-reader dependency.
No saved diagnostic, raw test expectation, or gap list changes in these follow-ups.

Fresh LLVM profiles cover **15/15 changed executable lines** across the two corrections:
`invocation/arguments.rs` 2/2 and `utils/expression/array.rs` 13/13. The measurement intersects the
added source lines with LCOV records from the focused matrix's current executables. It uses no
coverage exclusions. These corrections do not change the passive native-state implementation.

### Generic offsets retain their own array kind

The next correction closes `generic-keys.php:108` and `:116`. It uses the codex constant-array
marker instead of inferring source kind from the presence of known keys or restoring a declaration.
The template branch in `statement/unset.rs` `unset_member()` now uses that marker too. A template generic
array refined by `isset()` becomes an ordinary array after compatible literal-key subtraction.
A template constant array still retains its identity when its bound is recreated.

`unset_keyed()` in `statement/unset.rs` separates the two transfers:

- `ArrayType::unsetOffset()` subtracts a compatible literal from the generic key domain.
- `HasOffsetValueType::unsetOffset()` removes an assertion only for its exact literal key.
  General and finite-union offsets retain that assertion.
- `NonEmptyArrayType::unsetOffset()` drops standalone non-emptiness. A surviving required offset
  establishes non-emptiness again.
- `ConstantArrayType::unsetOffset()` retains the existing shape transfer, including empty open shapes.

Pun converts required offsets of a generic array to `HasOffsetValue` accessories without replacing
the generic value type. This preserves a narrowed offset such as `string` inside an `int|string`
array. The accessory has value-only traversal and no PHPDoc node. Public type operations and the
Analyzer fixture use fresh PHPStan 2.3.1 expectations. Non-array offset-value comparisons remain
outside this array-origin accessory port. Invalid-offset readers, unset entry observations,
and default generic constructors are unchanged.

`subtract_key()` delegates a mixed key domain to `TMixed::subtract()`. This supplies the
`mixed~0` values required by `generic-keys.php:98–99` without changing the shared mixed operations.
PHPStan's `ArrayType` constructor normalizes the benevolent `array-key` alias to mixed. Mago's
`TScalar::ArrayKey` retains that source distinction, so the transfer applies the same normalization.
An explicit `int|string` union retains its two members and uses scalar subtraction instead.
Unsetting an offset on a mixed receiver delegates to `TMixed::unset_offset()`, which can remove an
excluded empty array. Copies retain their own exclusions, repeated literal unsets combine them,
and a runtime key does not subtract its entire type. The public runner exercises the converter's
excluded-set branch as well as the statement producer.

The repeated-scalar control in `unset/entry-reads.php:9` depends on the shared raw offset reader,
not the entry observer. `ConstantArrayType::getOffsetValueType()` converts a matching `ErrorType`
to ordinary mixed when another explicit key survives. A singleton array takes the all-keys path
and retains `ErrorType`. The virtual unset assignment consumes that stored receiver type.
Mago's raw known-offset reader currently returns the error value unchanged in both cases.
Normalizing only the displayed type cannot repair the value written back into its parent.

### Verification of generic offset metadata

Before this correction, the first 17 public controls matched only 4 oracle diagnostics. The final
fixture matches all 27 fresh PHPStan diagnostics. The original `generic-keys.php` matches all 36
unchanged diagnostics, including lines 98, 99, 108, and 116. The array-origin accessory oracle also
covers 13 types and 88 asymmetric supertype comparisons.

All 50 `punphp-phpstan` tests and 36 neighboring Analyzer tests pass. The exported UnsetRule cases
match 10 of 10. The neighboring Arrays harness matches all five duplicate-key cases and its
offset-access case. On this older validation base, the complete `unset` binary passes 12 tests
and retains two failures: the already-fixed constructor-default fixture and older write-back
entry, failed-read, and shape-order behavior. Those tests and expectations remain unchanged.

Fresh LLVM profiles from 22 exact current executables cover **106/106 changed production lines**:
64 in Pun, 21 in this analyzer transfer, and 21 in codex. No exclusions or private-helper tests
are used. An isolated public `generic_key_subtraction_matches_phpstan` run also hits the mixed
dependency's `convert.rs:407` excluded-set expression twice. That run uses no injection hook.

The instrumented runs use one Cargo job, two Rayon threads, a private target directory, and
`cargo llvm-cov test --dep-coverage mago-analyzer,mago-codex --no-report`. The Analyzer run includes
`unset`, `mixed_subtraction`, `array_metadata`, `array_slice`, `duplicate_array_keys`, `debug`,
`callable_origins`, `error_marker`, and `rules`, with `PUN_RULES_FILTER=Variables/UnsetRuleTest`.
The separate `punphp-phpstan` run includes every package test.

## Failed-read construct inputs

The follow-up to `30804564` changes only
`src/common/construct.rs::verify_construct_input_type()` in production. It returns before type
verification when the input is ErrorType, following PHPStan 2.3.1's `Rules/Cast/EchoRule.php` and
`PrintRule.php`, which skip ErrorType inputs. The failed read retains its primary diagnostic.
`analyze_construct_inputs()` still evaluates inputs, processes subsequent echo values, and checks
purity independently. Print still produces its ordinary result. No reader, native transfer, Pun
query, or unset behavior changes.

`crates/pun-analyse/tests/failed_constructs.rs` uses the fresh level-9, PHP-80400 oracle records in
`tests/fixtures/failed-reads/expected-constructs-phpstan.json`. It checks primary read diagnostics,
genuine invalid echo and print inputs, purity, two echo-argument increments, and print's result.
The fixture covers failed inputs to echo, print, eval, exit, and die. It also retains Mago's existing
null, false, and mixed exit errors, derived from its `int|string` input contract. Those three controls
are not PHPStan compatibility assertions: this PHPStan oracle does not check those exit argument types.
No saved expectation is replaced or suppressed.

Before this correction, the unchanged `negated_isset_narrows_parent_array_type` test fails on two extra
`MixedArgument` diagnostics. Afterward, all three raw array-access tests pass with their original
expected issues, and the nine convergence tests pass. The new public fixture loses exactly ten
failed-read type cascades while keeping its five genuine construct type errors, ten primary read
diagnostics, and independent purity diagnostic. Its dumps remain `2` for the incremented index and
`1` for print's result.

Validation on `30804564` plus this correction passes all 27 focused public tests, including the
11 native-on/off and 10 callback tests, the earlier failed-reader regressions, and both coalesce
regressions. The unrelated unset failures recorded above are not changed or reclassified here.
Fresh profiles cover **3/3 changed LLVM-mapped executable lines**: the condition, early return, and
fall-through closing brace. LCOV counts are 36, 11, and 25, respectively, using only this run's
current executables. No coverage exclusion is used.

## Constant-array error-valued offset reads

PHPStan 2.3.1's `ConstantArrayType::getOffsetValueType()` normalizes an error-valued verified
offset to mixed when another explicit key survives or the shape is unsealed. Its sealed
singleton instead returns the unchanged iterable value, retaining ErrorType. Apply that
distinction in the known-key read path of `utils/expression/array.rs`, only for constant
shapes. Generic-array reads retain their existing behavior.

The distinction affects inference, not just display: repeated invalid nested unsets read the
error-valued child before writing the virtual parent back. The existing public `entry-reads.php`
fixture checks multi-key normalization, singleton preservation and index evaluation; expectations
remain the actual PHPStan output. All 15 public unset tests now pass, including generic-key
metadata and nested write-back. The eight-target reader, metadata, slice and mixed-subtraction
matrix passes all 30 tests. Fresh dependency coverage covers all **6/6 changed executable lines**
without exclusions; the error-normalization assignment executes three times.

The legacy `run_mago()` spike test retains its original unmodified Mago CLI capture. The
maintained engine intentionally differs for ErrorType cascades, as the argument and construct
regressions already require. A fresh PHPStan 2.3.1 capture of the same spike input reports five
primary errors, including the undefined echo input, and no `echo.nonString` error. The spike
comparison now applies that oracle-backed exception only to Mago's secondary mixed-argument
echo warning; all primary Mago codes, lines and messages remain exact. No runtime compatibility
setting or supported CLI behavior changes.

## General array writes do not assert a literal arm

PHPStan 2.3.1's
[`ArrayType::setOffsetValueType()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/ArrayType.php#L362-L428)
adds `HasOffsetValueType` only for a single constant offset. A general string can contain a
literal arm in Mago's representation. For example, a guarded lowercase string can be stored as
`non-empty-lowercase-string|''`. Its empty-string arm is not a definitely written offset.

Upstream 1.61's `expression/assignment/array_assignment.rs` now rejects partial literal extraction
itself: `get_index_literal_types()` returns no keys for such an index, and `writes_every_key()`
passes the resulting `definite` flag to `update_type_with_key_values()` for root and nested writes.
Pun keeps only the other half. In `update_array_assignment_child_type()`, general writes retain
existing generic-array offset values (the `is_constant_shape()` guard), as
[`HasOffsetValueType::setOffsetValueType()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/Accessory/HasOffsetValueType.php#L182-L197)
requires. Constant shapes still widen overlapping entries. The converter is unchanged: a required
known item on a generic array still means `hasOffsetValue`.

## Bounded foreach chains retain array exit states

[`ForeachHandler::tryProcessUnrolledConstantArrayForeach()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/StmtHandler/ForeachHandler.php#L658-L841)
passes each constant entry's exit state into the next entry. Treating the entries as one union
instead makes an unset look like a union-key unset. PHPStan deliberately retains offset accessories
for that union operation, so changing `unset_keyed()` would break non-loop controls.

`statement/loop/foreach.rs` ports the sequential chain for array exits on one sealed list with
one to sixteen required entries. Direct value variables and optional direct key variables are
supported. Each iteration uses fresh artifacts, detached shared block state, and the existing
speculative gather's observer and diagnostic isolation. The normal loop walk still supplies
diagnostics, expression observations, and non-array locals.

Nested loops, references, statement hooks, destructured or indirect targets, optional entries,
shape unions, associative iterators, and bodies with loop exits retain the existing loop path.
The patch does not claim PHPStan's complete loop-unrolling contract or change generic unset rules.

Public regressions live in `crates/pun-analyse/tests/array_mutation_states.rs` and
`tests/fixtures/array-mutation-states/`. The original exported `testBug11146` and `testBug5298`
expectations are unchanged. Fresh PHPStan 2.3.1 captures check general and literal writes, unrelated
definite offsets, literal and union unsets, zero and multiple iterations, and replay bounds.

The fixture capture command, from its directory, is:

```sh
env -u AUGMENT_AGENT -u AMP_CURRENT_THREAD_ID -u AI_AGENT -u CURSOR_TRACE_ID -u CURSOR_AGENT \
	-u GEMINI_CLI -u CODEX_SANDBOX -u CODEX_THREAD_ID -u OPENCODE_CLIENT -u OPENCODE \
	-u CLAUDECODE -u CLAUDE_CODE -u REPL_ID \
	php ../../../../../.oracle/phpstan/vendor/bin/phpstan analyse -c phpstan.neon \
	--error-format=json --no-progress |
	jq '{files: (.files | with_entries(.key |= split("/")[-1]))}' > expected-phpstan.json
```

Validation on `7a973a30` plus this patch passes all 77 focused public tests, including the 6 new
tests and all 34 freshly captured diagnostics. The complete level-4 number-comparison file passes
its 37 cases. The level-3 property-assignment file has zero new failures across 90 cases, but its
harness fails because two unrelated passing cases remain in that base's gap list: `testBug3383`
and `testIntegerRangesAndConstants`. The patch does not change the shared gap list.

Fresh profiles from the current executables cover **73/73 changed executable lines**, without
exclusions: 9 in array assignment and 64 in foreach. The generic-array accessory guard and the
constant-shape widening control both execute. The dependency is instrumented explicitly with
`cargo llvm-cov --dep-coverage mago-analyzer --no-report`; an unfiltered LCOV report retains the
vendored source paths.

## Negative guards retain mixed exclusions

`simple_negated_assertion_reconciler.rs` uses the shared `TMixed::subtract()` for negative
scalar, array, object, named-object, and null type assertions on mixed values. PHPStan 2.3.1's
`MixedType::subtract()` unions repeated exclusions. Its `ErrorType::subtract()` retains error
identity. The maintained API provides both contracts. The outer union retains its existing flags.
Falsey mixed values also retain their finite positive domain through `get_empty()` and the shared
intersection API. A negative guard must not widen a falsey value into an unrestricted complement.

`negated_assertion_reconciler.rs` routes mixed literal comparisons through the same producer.
Strict inequalities retain their constant exclusions. Loose comparisons do not claim strict
type exclusions. Non-mixed literals keep the existing specialized handler. Predicate evaluation,
reference processing, certainty, native dispatch, and Pun's conversion layer are unchanged.

The public `mixed_subtraction` fixture `guards.php` contains the actual PHPStan 2.3.1 records for
negative predicates, copies, repeated guards, short-circuit conditions, terminating branches,
joins, reassignment, strict literals, null, truthiness, and failed reads. It also checks that a
partial offset-domain exclusion permits unset while the complete excluded domain rejects it.
Its Analyzer control compares all full expression types and issues with native tracking on and
off, without an injection hook.

The exact public oracle comparison retains three unresolved array descriptions at lines 30,
39, and 41. PHPStan's `IsArrayFunctionTypeSpecifyingExtension` creates explicit mixed key and
value parameters, producing `array<mixed, mixed>`. Mago's assertion uses placeholders, and Pun's
current converter produces implicit mixed parameters and describes the exclusion as `array`.
Those saved oracle records remain active. No converter, representation, mapping, or gap changes
are part of this patch.

One further active record at line 153 exposes the positive guard's falsey join: its `is_int`
alternative contributes int instead of 0. `simple_assertion_reconciler.rs` still replaces mixed
with the asserted type without intersecting its positive falsey constraint. That producer is
outside this negative-assertion patch.

The mutation control at lines 168 and 169 exposes the shared API's array subtraction boundary.
After unset, PHPStan removes the empty array from the excluded array domain, leaving only
non-empty arrays excluded. Codex's `mixed/subtraction.rs::remove()` currently handles integer
partial differences but retains the complete array exclusion. The subsequent ArrayAccess guard
therefore produces an extra unset error. The oracle record and negative control remain active.
This shared API correction is outside the analyzer-producer ownership of this patch.

This producer does not add iterable, callable, structural-accessory, or generic-constraint
complements. Loose coercive comparisons also need separate transfers. A fresh PHPStan probe of
`$value != 0` requires `mixed~(0|0.0|'0'|false|null)`, not just `mixed~0`. The unchanged resource
predicate control returns mixed, matching PHPStan.

## Falsey guard intersections and explicit array assertions

The follow-up closes the three producer and transfer failures recorded above. The original
`guards.php` regression now matches all 36 PHPStan 2.3.1 records, without changed expectations.

`simple_assertion_reconciler.rs` intersects a falsey mixed value with the asserted type instead
of replacing that value with the entire asserted domain. The intersection uses the finite
falsey domain and strict assertion containment. In particular, integer zero does not satisfy
`is_float()`. Subsequent positive float and bool guards retain their surviving literals.
In 1.61 this falsey-mixed branch, with Pun's subtracted-mixed intersection after it, sits inside
upstream 1.61's new mixed guard in `reconcile()`, which skips a `null` assertion on a mixed that
cannot be null, and runs before upstream's truthy-mixed branch.

`assertion.rs` supplies explicit mixed key and value types for builtin `is_array()` assertions,
matching `IsArrayFunctionTypeSpecifyingExtension::specifyTypes()`. The prelude annotation does
not carry that distinction. A user-defined function named `is_array` retains its own assertions.
Unconstrained keyed-array refinements keep these source-owned parameters. Pun's atomic converter
reads the mixed identity from Codex, not an annotation flag or the reported type string.
The positive array intersection also absorbs constant-array alternatives covered by its generic
array. Re-unioning those alternatives would normalize away the explicit mixed key again.

Codex's accompanying patch retains explicit mixed through subtraction, unset, unions,
intersections, copies, and distinct-array joins. It also subtracts the empty-array domain
from an array exclusion after unset, retaining only non-empty arrays in that exclusion.

Fresh controls are in `mixed-subtraction/array-guards.php` and `guard-types.php`. Their oracle
records remain strict. Two additional records expose separate existing contracts: the shared
type reporter adds parentheses around a single non-empty-array exclusion at array-guards.php:74;
and Mago infers a string assertion from an unannotated user function at line 137, which PHPStan
does not infer. This patch does not change `restore_metadata`, the shared type reporter, or
inferred function assertions.

## Declared assertions at invocation boundaries

`invocation/post_process.rs` does not publish body-inferred conditional assertions as call-site
contracts. It checks `FunctionLikeMetadata::assertions_inferred`, which the scanner sets only
when no explicit assertions exist. The populator clears that flag when a method inherits a
declared assertion. It does not inherit a parent's body predicate as a declared child contract.
Body-inferred metadata remains available to callback providers.

PHPStan's `FuncCallHandler::specifyTypes()` checks registered type-specifying extensions,
conditional return types, and reflected PHPDoc assertions. It does not inspect the callee's
body for an argument predicate. `BetterReflectionProvider` builds those assertions from the
resolved PHPDoc. Both paths are pinned at `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`.

Only the inferred conditional maps are omitted. Argument evaluation, reference output,
exception processing, unconditional assertions, and plugin assertions keep their existing paths.
Declared `@phpstan-assert`, `@phpstan-assert-if-true`, and `@phpstan-assert-if-false` contracts
still apply, including inherited method contracts and opposite-branch exclusions.

`mixed-subtraction/call-assertions.php` records 28 fresh PHPStan 2.3.1 diagnostics for functions,
methods, closures, assignments inside arguments, and reference output. Public analyzer controls
compare those records with native tracking enabled and disabled. `inherited-assertions.php`
adds four oracle records for an overriding method with its own inferred predicate and an
overriding method without one. Neither inherits the parent's inferred assertion.
The existing strict record at `array-guards.php:137` now matches mixed. Its line 74
type-description mismatch is unchanged.

## File-local global constant values

`expression/constant_access.rs` prefers an encountered user declaration's local value when its atoms
differ from canonical initializer metadata. Forward reads and reads from other files retain reflection
unions. Equal atoms keep the canonical union markers, including existing benevolent numeric bounds.
Built-in constants keep their authoritative metadata and platform handling.

`expression/call/function_call.rs` records an already-scanned `define()` declaration's visited value
in that same overlay. The declaration span must match the call, so another two-argument call cannot
define or refine a constant. This reuses existing argument artifacts without a second observer walk.

The public `pun-analyse/tests/attributes.rs` regressions compare both reflection and local-flow results
with PHPStan 2.3.1. Global initializer arrays, duplicate keys, reassigned copies, namespace lookup,
scanned declarations, and precise arithmetic share the same controls. This patch does not change
class-constant union storage or add cycle resolution semantics.

## Raw class-constant values and late-bound declarations

The class-constant resolver and cached receiver consume Codex's canonical union without converting it
to a single atom. Named, `self`, and `parent` reads retain the raw initializer even when a native or
PHPDoc declaration is broader or incompatible. An overridable late-bound receiver instead exposes
the effective declaration type. Final receiver classes and final untyped constants retain raw values.
Final typed constants still expose their declared type through an overridable receiver.

`resolver/class_constant.rs` keeps Pun's `expander::expand_class_constant_value()` selection and
deliberately rejects upstream 1.61's late-bound descendant join, which unions the constant's value
from every known descendant (or widens its literals past 64 descendants). PHPStan's
`ClassConstFetchHandler` reads the constant on the receiver's class only and gives a late-bound
receiver the declared type, never a union of subclass values.

Declaration-expression analysis remains independent: a PHPDoc compatibility diagnostic checks the
runtime expression type, not the canonical reflection union. The external metadata writer uses its
existing union wire encoding directly. No extension protocol or dependency version changes are needed.

The fresh PHPStan 2.3.1 controls in `class-constant-initializers/declared.php` distinguish each selection
and verify that a mismatched `@var string` reports runtime value 1 while exact reads retain `1|4`.

## Expression callbacks without provider metadata

`ExpressionHook` requires `Send + Sync`, not `Provider`. The registry stores expression callbacks and
dispatches their hook methods without reading provider metadata. The thread-safety requirements stay
unchanged. Existing providers can still implement both traits.

Pun's internal initializer scope uses this callback contract without an unused `Provider::meta()`
implementation. The public class-initializer controls exercise the callback through ordinary analysis,
including lexical `self` and `parent` arithmetic. No new analysis entrypoint or metadata calls are added.

## Raw object constant readers and member lookup

Class-constant resolution and cached receivers use `expand_class_constant_value()` to keep raw
initializer objects bare. The class-access wrapper no longer expands an already-resolved value
again. Global constant reads preserve that identity for canonical values, while encountered local
declarations retain ordinary constructor inference.

Method-template collection and property localization specialize a temporary receiver through
`specialize_named_object_for_member_lookup()`. A bare `Box` therefore stays bare when read as a
constant, but its members still use the declared template defaults or bounds. Explicit receiver
arguments and class-relative template scopes retain their existing paths.

The source contract is PHPStan 2.3.1's
[`ObjectType::getClassReflection()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/ObjectType.php#L1952-L1968),
with default selection in
[`TemplateTypeHelper::resolveTemplateTypes()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/Generic/TemplateTypeHelper.php#L64-L68).
Public controls in `initializer-objects/` distinguish raw values, native and PHPDoc declarations,
constructor flow, repeated property reads, and member return types.

## Literal-array reads inside destructuring targets

`expression/assignment/mod.rs` preserves PHPParser's target roles when preparing list values.
`ParserAbstract::fixupArrayDestructuring()` recursively converts short and legacy arrays inside a
short-array target, but stops at explicit `list()`. Arrays inside that explicit list remain literals.
The item reference marker belongs to PHPParser's `ArrayItem`, not its value expression.

PHPStan 2.3.1's `AssignHandler::doPrepareTarget()` defers List_ children. Its `applyWrite()` prepares
each child after evaluating the RHS and earlier list items. A literal-array child takes the ordinary
expression-read fallback, so its keys and nested values are evaluated without assigning its variables.
Assignments within those literals retain their normal effects. Target keys are evaluated once.
The owning sources are pinned at `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`.

Pun's `rules/infer.rs` adapter observes reference-item values when an array is actually evaluated as
a literal, matching `ArrayHandler::processExpr()`. The broad undefined-allowed reference selection
does not suppress those reads. Destructuring writes do not fire literal-array expression hooks.
Call-result processing, canonical initializer inference and reference-alias storage are unchanged.

Public controls are in `tests/assignment_target_reads.rs` and `fixtures/assignment-target-reads/`.
The capture uses PHPStan's public Analyser at levels 0, 1, 2, 7, 8, 9 and 10. Reachable cases compare
the variable, assignment, nullsafe, append-read, parser and type-dump diagnostics. Purity collectors
are unchanged. Separate boundary controls compare read observations without claiming support for
unreachable syntax-rule callbacks or dynamic-variable write identities. Complete oracle diagnostics,
including those independent contracts, remain in the capture.

## Failed method-call results

`expression/call/method_call.rs` stores `ErrorType` when method analysis leaves no result.
The fallback runs after argument analysis, callable-signature providers, and magic return providers.
It does not replace a resolved result, including private methods and real `never` returns.
Unknown dynamic selectors instead produce mixed. Existing nullsafe short circuits retain their results.
The ordinary method resolver marks unresolved `method_exists` assertions as mixed: PHPStan's
[`HasMethodType`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/Accessory/HasMethodType.php#L160-L174)
provides a permissive dummy reflection rather than a failed lookup. Actual reflected methods keep their signatures.

`expression/call/static_method_call.rs` uses the same missing-reflection fallback. An invalid class operand
instead produces mixed: PHPStan first converts that operand to `ErrorType`, whose method reflection is permissive.
The shared invocation owner stays unchanged. Dynamic function and callable resolution have separate fallback
contracts, so a missing invocation artifact alone cannot select a universal call result.

The source contracts are PHPStan 2.3.1 at `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`:

- [`MethodCallHandler::resolveReturnType()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/MethodCallHandler.php#L453-L505)
  distinguishes failed reflection, dynamic names, and nullsafe propagation.
- [`MethodCallReturnTypeHelper::methodCallReturnType()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/Helper/MethodCallReturnTypeHelper.php#L43-L58)
  filters union members by method availability before selecting a reflected return.
- [`StaticCallHandler::resolveReturnType()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/StaticCallHandler.php#L497-L580)
  converts expression receivers to object or class-string object types before method lookup.
- [`MethodCallCheck::check()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Rules/Methods/MethodCallCheck.php#L51-L61)
  retains unknown-class errors. Pun's ordinary receiver check now retains them too.

The public `analyse()` regressions in `crates/pun-analyse/tests/failed_methods.rs` compare complete diagnostics,
tips, and ignorable flags against fresh PHPStan JSON in `fixtures/failed-methods/`. Only capture paths are shortened.
The original matrix changes from 18 diagnostics, with 17 exact matches, to all 28 PHPStan diagnostics.
Raw relative initializer calls change from 3 to all 11 diagnostics without changing their receiver identities.
The boundary fixture checks copied failures, overwritten values, mixed and object receivers, unions, dynamic names,
documented magic methods, static operands, callable controls, nullsafe short circuits, terminating calls,
and `method_exists` assertions on named and unnamed objects.

The dependency's public-Analyzer test `failed_method_fallback_preserves_active_signature_and_return_providers`
uses a real framed PHP worker. It checks callable-signature providers on otherwise absent instance and static
methods, magic return providers, a native Rust return provider, and a first-class callable invocation.

Fresh LLVM instrumentation covers all 23 added executable production lines without exclusions: eight in
Pun's receiver check, four in instance calls, seven in static calls, and four in the ordinary method resolver.
The instrumented public regressions compare 80 complete diagnostics and the engine's actual `never` result
against 81 PHPStan records. Pun's separate `never` display is deliberately not used as an engine expectation.
The final snapshot passes 59 selected public tests, the active-provider test, and all Methods, Functions,
and Operators rule and level partitions: 764 rule cases and 1,508 level cases. Existing gap allowances are
unchanged; no executed gap became stale.

This patch does not change function-call fallback, constant-string dynamic method diagnostics, general nullsafe
chain reconstruction, undocumented magic reflection, or Pun's `never` display. Those independent contracts
remain outside this patch.

## Failed named function results

`expression/call/function_call.rs` stores `ErrorType` when an ordinary named call has no result after argument
and invocation processing. Reflected and provider results remain intact, and the existing after-call hooks
retain their opportunity to replace the result. Dynamic callable expressions and the shared invocation owner
remain unchanged.

This follows PHPStan 2.3.1's
[`FuncCallHandler::resolveReturnType()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/FuncCallHandler.php#L883-L885):
absent function reflection returns `ErrorType`, even when `function_exists()` suppresses the primary missing-function
diagnostic. This differs from the permissive dummy method reflection supplied by `method_exists()`.

The public regression in `crates/pun-analyse/tests/failed_functions.rs` compares complete diagnostics, tips and
ignorability with PHPStan captures at levels 0, 2 and 10. It covers copied failure values, evaluated arguments,
imports and qualified names, function-existence guards, resolved functions, built-ins and a closure control.
Regenerate its expectations with `tests/fixtures/failed-functions/capture.php` and the pinned PHPStan PHAR.

## Explicit mixed offset results

`utils/expression/array.rs` preserves the explicit flag when reading an offset from mixed.
The result is a fresh unconstrained mixed, not a copy of the receiver's truthiness, non-nullness,
or subtracted types. Nested reads therefore keep explicit identity without inheriting receiver constraints.
The existing never-from-loop handling remains unchanged. Unknown properties and methods still produce
implicit mixed even when their receiver is explicit mixed.

This follows PHPStan 2.3.1's
[`MixedType::getOffsetValueType()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/MixedType.php#L845-L848).
The public controls in `crates/pun-analyse/tests/explicit_mixed_producers.rs` also exercise declarations,
the real prelude, assignment copies, overwritten values, closure captures, and both union orders.
No assignment, capture, or combiner changes are needed once the producers supply the existing flag.
The fixture README records the separate native-property, clone, falsey-join, and invalid `array_pop`
boundaries rather than treating them as explicit-mixed parity.

## Parameter-dependent first-class callback returns

`expression/partial_application/function_partial_application.rs` preserves conditional return types
when constructing a first-class function signature. `invocation/analyzer.rs` binds that callback's
named parameters to the surrounding call's expected inputs before resolving its conditional return.
The specialized signature replaces the provisional callback bounds when inferring the outer call.
Ordinary generic callbacks retain their existing inference path.

This follows PHPStan 2.3.1's `GenericParametersAcceptorResolver::resolve()` and
`ResolvedFunctionVariantWithOriginal::resolveConditionalTypesForParameter()`: parameter names and
passed argument types remain available until conditional return resolution.
The public `callback_gather` controls compare fifteen fresh PHPStan observations and the unchanged
level-9 bug-11056 fixture. They cover positive and negated conditions, named arguments, a nonzero
parameter index, unknown strings, copied callables, and ordinary generic and arrow controls.
The callback, callable-origin, explicit-mixed producer, and native-lane suites pass 33 public tests.
Fresh LLVM profiles cover all 32 changed executable engine lines without exclusions.

Recapture the conditional observations from the repository root:

```sh
php .oracle/phpstan/vendor/bin/phpstan analyse \
	--configuration=crates/pun-analyse/tests/fixtures/callback-gather/phpstan.neon \
	--no-progress --error-format=json \
	crates/pun-analyse/tests/fixtures/callback-gather/conditional.php |
	jq '[.files[].messages[]]'
```

## Nested constant-list foreach back edges

`statement/loop/foreach.rs` extends the bounded array-exit chain above to nested loops and local
continue exits, following PHPStan 2.3.1's
[`ForeachHandler::tryProcessUnrolledConstantArrayForeach()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/StmtHandler/ForeachHandler.php#L658-L841).
Each required entry receives the preceding entry's fallthrough and local-continue scopes. A
nonlocal continue does not become an inner back edge. The existing sixteen-entry limit remains;
a nested speculative chain also respects PHPStan's product limit of eight. Normal assignment
invalidates dependent offset caches when binding each key and value. Speculative artifacts and
callbacks stay isolated; the ordinary walk still owns diagnostics and non-array observations.

`reconciler/mod.rs` resolves a selector from its current scope before reading or refining its
containing array, as
[`MutatingScope::specifyExpressionTypeInPlace()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/MutatingScope.php#L3773-L3820)
does. Only a single constant key identifies a named offset; union selectors do not establish
every alternative. The original dynamic expression id remains the cache identity. Positive
isset assertions use the same key resolution. A false isset narrows a required nullable offset
to null. A nullable offset that might be absent leaves the containing array unchanged: null
from an iterable-value fallback is not evidence that the entry exists. Optional non-nullable
offset removal and other value assertions keep their existing refinement paths. This follows
[`DefaultNarrowingHelper::createIssetSingleSubjectNonTrueTypes()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/Helper/DefaultNarrowingHelper.php#L633-L795).
The public `coalesce_scope.rs` controls compare repeated missing-offset probes, generic arrays
and lists, required and optional nullable entries, optional integer entries, and nested offsets.

Public controls in `tests/constant_foreach.rs` retain the original `bug-13643.php` fixture and
compare complete diagnostics with fresh PHPStan captures under `tests/fixtures/constant-foreach/`.
They cover conditional writes and continue forms, already-integer, non-integer and missing
entries, asymmetric key/value assignment, loop budgets, ordinary observations and literal-selector
scopes. References, breaks, returns, hooks, optional entries, shape unions, associative iterators
and non-direct targets still use the ordinary path. In particular, this does not fix the separate
ordinary-path over-refinement after unconditional writes through a by-reference union selector.

## Invocation bottom identity

`invocation/resolver.rs` keeps a complete `TUnion` when resolving parameter-linked return types and
conditional branches. The selected branch's implicit, explicit accepting, or nonaccepting never
identity survives the outer union reconstruction. An unresolved condition combines the actual branch
types through the shared union operation. It does not mark every signature-derived bottom explicit.

This follows PHPStan 2.3.1's
[`ConditionalTypeForParameter`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/ConditionalTypeForParameter.php)
and [`ConditionalType`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/ConditionalType.php),
which return the selected type rather than reconstructing a never type. The public Analyzer controls
in `crates/pun-analyse/tests/never_identity.rs` compare selected, negated, and unresolved branches with
fresh scope captures. Call evaluation, closure return inference, termination facts, and the external
wire protocol are separate owners and remain unchanged here.

## Never values and call termination

`invocation/return_type_fetcher.rs` resolves the declaration before consulting return providers.
Its result retains both the selected value type and whether the resolved declaration is explicitly
never-returning. `expression/call/mod.rs` requires every possible target to terminate, with no
mixed or nullable continuation. Provider-selected implicit never remains an observable value type.

PHPStan's `TypehintHelper::decideType()` retains an explicit PHPDoc never even when the native
declaration returns object, array or void. The declaration compatibility fallback preserves that
bottom instead of replacing it with the native return. Argument-driven template inference also
retains the input never kind when extracting residual atoms, so forwarded callable returns keep
their actual identity without turning implicit bottom into explicit never.

This ports PHPStan 2.3.1's `FuncCallHandler::processExpr()`: resolved acceptors establish call
termination before dynamic return rewrites. PHPStan models `call_user_func()` and
`call_user_func_array()` forwarding as value rewrites of mixed-returning builtins; Mago's generic
forwarding signatures must not introduce an intrinsic exit edge. Nullsafe calls retain
`NullsafeMethodCallHandler`'s non-terminating expression result, even for a non-null receiver.
Expression statements separately terminate for explicit never values, following `ExpressionHandler`.

`AnalysisArtifacts::call_terminations` keeps these evaluation facts separate from copied types.
Function and closure artifacts transfer the facts to their parent. The existing changed-entry
checkpoint implementation now also handles boolean observations, preserving nested rollback,
merge, speculative replay and opaque-hook mutations without cloning complete maps on entry.
Call and pipe evaluations start with a checkpoint-aware false fact before expression hooks run.
Skipped or unresolved loop conditions and increments cannot retain a previous terminating result;
removing the entry instead would let a checkpoint merge restore the old true fact.
Pun's flow and finally checks consume the resolved facts. Unused-call checks suppress only
explicit never results. Throw, exit and die produce nonaccepting never; a terminating closure body
without return values infers non-accepting never, as `ClosureTypeResolver` does. A body whose only
returns are bare `return;` statements (upstream 1.61's `AnalysisArtifacts::has_bare_return`) infers
`void` instead.

`crates/pun-analyse/tests/never_calls.rs` compares public diagnostics with the pinned PHPStan
capture under `tests/fixtures/never-calls/`. The fixture distinguishes implicit return values,
native and PHPDoc declarations, conditional named arguments, callable invocation, forwarding
inside and outside other calls, nullsafe calls and their arguments, loop bodies and finally blocks.
The public Analyzer controls in `native_lane.rs` also replace replayed conditions and increments
through hooks, checking skipped calls, replacement values and unresolved targets with native
tracking both enabled and disabled.

## Terminating expression bottom identity

`expression/construct/exit.rs` and `expression/throw.rs` emit nonaccepting never, matching PHPStan
2.3.1's [`ExitHandler`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/ExitHandler.php#L68-L79)
and [`ThrowHandler`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/ThrowHandler.php#L49-L60).
This changes three type emissions, not termination facts, throw edges, or argument evaluation.
Nonaccepting never remains explicit.

The earlier clone note misattributed the accepting result of `fn () => exit()` to arrow inference.
PHPStan's [`ClosureTypeResolver`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/Helper/ClosureTypeResolver.php#L672-L688)
retains the body type. The installed 2.3.1 PHAR and source tag agree. Correcting the expression
producers also corrects their arrow and forwarded return types without normalizing arrow returns.

The public Analyzer regression in `crates/pun-analyse/tests/never_identity.rs` uses
`tests/fixtures/never-identity/expected-producers.json`, captured by `capture-producers.php` with
the pinned PHPStan bootstrap. It checks direct exit, die, and throw expressions, hinted and unhinted
arrows, statement-body closures, named never calls, forwarding, intrinsic call facts, and statement
continuation. Dynamic return controls retain implicit, explicit accepting, and nonaccepting never
through unhinted arrows. A blanket arrow normalization would fail those controls. Arrow inference,
native inference, clone inference, and shared combinators remain unchanged.

## Edited-body declaration ownership

The class, interface, trait, enum, method, and function duplicate guards compare against
`CodebaseMetadata::declaration_span()`. A current-file anonymous-signature snapshot records the
scanner-selected span of each named declaration owned by that file. This lets body edits change
declaration ends and positions without causing the analyzer to skip the edited body as a duplicate.
Populated named signatures and their project ownership remain shared. Without a refresh, the original
span remains authoritative. Another file's declaration is never remapped, and same-file duplicates
still compare against only the selected declaration.

The public controls in `pun-analyse/tests/closure_freshness.rs` exercise all six guards, moved bodies,
same-file duplicates, and a declaration owned by another project file. The exact Rector regression in
`pun-lint/tests/moved_closure.rs` requires both these ownership checks and fresh anonymous signatures.
Closure, invocation, scope, and plugin lookup APIs retain their existing signatures and lifetimes.

The native CLI now matches the supplied Rector 2.6.1 expectation byte for byte and is idempotent.
All 63 focused and adjacent public controls pass. Fresh profiles cover **6/6 changed analyzer
executable lines** against `e1c66a25`, without exclusions. The full commands, snapshot ownership,
and combined changed-line coverage are recorded in
[`mago-codex/PATCHES.md`](../mago-codex/PATCHES.md#current-file-anonymous-signatures).

## Clone result object guarantees

`expression/clone.rs` follows PHPStan 2.3.1's
[`CloneHandler::resolveCloneType()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/CloneHandler.php#L40-L43)
and [`CloneTypeTraverser`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/Traverser/CloneTypeTraverser.php).
The result intersects the operand with `object`, then changes outer `$this` members to `static`.
Union and intersection members are visited. Object type arguments and template bounds are not traversed
when replacing `$this`. Operand evaluation and the existing clone diagnostic collector remain unchanged.

Unconstrained templates retain their scope and mixed bound with an object intersection.
Other template bounds retain their identity after intersecting the bound with object.
Callable signatures use the existing `HasMethod('__invoke')` object with the original callable payload
as an intersection member. The callable cast reads that payload without losing its signature.
No shared type normalization, native inference, or converter changes are included.

The public `clone_inference` regression compares 28 observations with fresh, identical PHPStan 2.3.1
and 2.2.7 captures under `tests/fixtures/clone/`. It checks explicit and implicit mixed operands,
object/scalar unions, nullable and invalid operands, enum and callable results, template bounds,
`$this` unions, and assignment effects. Observers check one visit per clone and operand.
The diagnostic comparison covers `clone.nonObject` and the operand's `function.notFound` at level 7,
not unrelated captured diagnostics. Mago's existing enum clone diagnostic remains intentional.
The `$this` union comes from a flow join: a PHPDoc `$this|Item` parameter has a separate scanner gap.

An operand that is already never retains its complete union before the per-atomic reconstruction.
PHPStan's object intersection and clone traversal preserve implicit, explicit accepting, and
nonaccepting never. Newly impossible clones, such as `clone 1`, still produce implicit never.
This preservation belongs to clone inference, not shared combinators or call-termination producers.

`capture-never.php` captures all three PHPStan 2.3.1 identities directly and through a dynamic
return extension on mixed-returning functions. The matching public Analyzer hooks supply the same
operands. The regression checks operand and clone identity, single evaluation, and statement
continuation. Real `call_user_func()` named and closure operands also retain nonaccepting never
without an intrinsic termination fact. Their clone statements stop execution, but a clone nested
inside another call does not stop continuation. The scalar control retains implicit never and
continues. Regenerate these expectations with `capture-never.php` and the pinned PHPStan bootstrap.

## Receiver-aware native property observations

The passive native lane now enters bounded method scopes and transfers scalar/mixed and simple
named-object parameters without consulting PHPDoc replacements. Instance property observations
reuse `resolver/property.rs::resolve_declared_property` and the original declaration metadata.
Full property types, declarations, diagnostics and inferred full return types are unchanged.

PHPStan's native property reflection is receiver-dependent. For `ThisType`/`StaticType`,
[`CallbackUnresolvedPropertyPrototypeReflection::transformPropertyWithStaticType()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Reflection/Type/CallbackUnresolvedPropertyPrototypeReflection.php#L80-L101)
reuses transformed PHPDoc metadata when it equals the native type; mixed equality ignores
explicitness. Consequently an undocumented declared-mixed property read through `$this` or its
copy has implicit native mixed, while an ordinary named-object receiver retains explicit native
mixed. A real `@var mixed` or `@var int` changes this comparison; removing comments cannot model it.
Untyped properties remain native implicit mixed even when documented. Method prototypes instead
compare their effective return with the native return, preserving the observed documented-mixed
method result through `$this`.

Mixed offsets derive their explicitness from the native operand, never its full property type.
Assignment copies and initial reference aliases transfer that value. Arrow and by-value closure
captures transfer independent native holders; by-reference closure feedback transfers the shared
full holder, matching PHPStan's observed native explicitness change. These are evaluation-only
changes: closure metadata, lookup, overlays, callbacks and scanner machinery are not modified.

The public `native_properties` regression compares 47 fresh observations from PHPStan 2.3.1 and
Rector's PHPStan 2.2.7, including native availability, type and explicit identity, full-type equality
with native tracking disabled, and immutable declaration metadata. Regenerate both captures with
`tests/fixtures/explicit-mixed/oracle.php`, passing each version's bootstrap and `native-properties.php`.
The unchanged native engine has all 47 observations unavailable.
Seven additional dual-version observations in `native-receiver-controls.php` cover scalar native
declarations, a constructed expression receiver, and the different native identities of a documented
mixed method called through `$this` and an ordinary receiver.

This is not a complete native engine. Native callable values remain unavailable, but creating an
unexecuted closure preserves unaffected outer holders. Unsupported by-reference bodies invalidate
the outer continuation. Dynamic/nullsafe members, magic/hooked or class-annotated properties, nonscalar property or
method results, method arguments, constructors, generic/compound receiver domains and reference
writes remain unavailable. Constructor-free named instantiation is supported. No comment-blanked
fallback or direct-property syntax exception is used.

## Simultaneous ASCII string casing guarantees

Concatenation and positive string assertions preserve `TStringCasing::Both` through the codex's
independent casing guarantees. PSL splice retains the guarantees shared by the source and replacement.
Unicode and grapheme case conversion still sets only its requested guarantee; it does not assume
that an input unchanged by ASCII case conversion stays unchanged by Unicode case conversion.
Pun's type conversion emits both PHPStan string accessories.

Complete snapshots use protocol 2.1. String casing tags 0, 1, and 2 still mean unspecified,
lowercase, and uppercase. Tag 3 means both. Both header readers reject protocol 2.0 instead of
silently dropping the extra guarantee. The casing snapshot tests check fixed legacy bytes,
all four round trips, current-version acceptance, and old-version rejection.

This patch does not add a `str_repeat` return-type provider or change literal byte storage.

Fresh profiles cover **16/16 changed analyzer executable lines**, **99/99 changed production lines**
including codex and Pun conversion, and **294/294 changed Rust test lines**, without exclusions.
The 38 selected Pun tests pass. The standalone analyzer suite passes 420 of 426 tests.
The same six failures occur on pristine `19a99280` (419 of 425 tests pass): three destructuring tests,
the static-interface-call test, and two foreach-variable tests. The new casing snapshot test passes.
The standalone run adds protocol coverage to the codex run. Temporary Cargo patches point `mago-codex`
and `mago-syntax` at their maintained directories:

```sh
cargo llvm-cov --manifest-path third_party/mago-analyzer/Cargo.toml --dep-coverage mago-codex \
	--no-report --lib --features mago-codex/serde -- --test-threads=2
```

Coverage is the intersection of changed lines against `19a99280` and LLVM's executable-line records.
The reports use `llvm-cov export` directly because cargo-llvm-cov's dependency report filters out path dependencies.

The combined casing and `str_repeat` replay on `a147e34b` preserves the current NeverKind conversion
and separate call-termination facts. The current native-lane replay, inspection, convergence, never,
and callback controls pass in the 212-test Analyzer selection. All 19 protocol-module tests pass,
including the new casing tags and rejection of protocol 2.0. This replay does not rerun the complete
standalone engine suite described above. Fresh private profiles cover **16/16 changed analyzer
production lines**, **441/441 combined production lines**, and **422/422 Rust test lines** against
`a147e34b`, without exclusions, using one Cargo job, one Rayon thread, and `CARGO_INCREMENTAL=0`.

## Boolean operand scopes

Boolean expressions retain their evaluated post scope and both filtered branch scopes.
`&&` takes its truthy override from the evaluated RHS. `||` takes its falsey override from the RHS.
The opposite branches apply specifications to the merged operand scope. Nested expressions reuse
the captured scopes instead of applying an earlier operand's assertions to reassigned variables.
`if` joins the actual continuing branch types through the existing variable-scope merge service.

These contracts follow PHPStan 2.3.1's
[`BooleanAndHandler`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/BooleanAndHandler.php),
[`BooleanOrHandler`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/BooleanOrHandler.php),
and [`BooleanNarrowingHelper`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/Helper/BooleanNarrowingHelper.php).
The RHS walk still occurs when the LHS has a known Boolean result, matching PHPStan's captured
assignment effects. Excluded mixed values use the shared intersection operation during positive
assertion reconciliation, so narrowing to an object does not discard its negative constraints.
Public controls retain the original negative-branch expectations and cover assignments, nested
conditions, returns, ternaries, scalar guards, and generic or receiver-specific object identities.

## Named-object exclusions in protocol 2.2

Named-object snapshots append an exclusion-presence flag after the remapped-parameters flag.
When present, the payload is a nested union: request snapshots retain its request-local handle;
complete provider responses omit handles, as they do for other nested unions. Existing object,
atomic, and message tags retain their meanings. Protocol 2.1 already introduced casing tag 3;
the new object layout uses 2.2. Both header readers reject 2.0 and 2.1 before decoding their payloads.

The encoder and decoder use the existing union recursion and member-count limits. Exclusions stay
separate from positive intersection children, including unions and nested negative constraints.
Real PHP worker and public Analyzer controls cover ordinary objects, flow-narrowed exclusions,
nested provider round trips, and rejected over-depth, oversized, or empty union payloads. Rejected
responses retain the existing provider warning and native-analysis fallback.
Their semantic controls use PHPStan 2.3.1's retained `object-intersections` captures: joining
`mixed~A` with `C~A&C` yields `mixed~A&C`, whereas joining it with `C` or `A&C` yields `mixed`.

## Boolean operand definition certainty

Evaluated Boolean scopes retain variable state and possible-variable membership alongside their
local types. The post-expression join uses the incoming `VariableScope` snapshots before adding
RHS-only cached types. An output argument evaluated only on the RHS therefore remains possibly
defined when the LHS can short-circuit. Branch transfers restore the captured certainty state as
well as the evaluated types, including nested expressions and explicit absence after `unset`.
The object-exclusion transfer and the continuing `if` branch type join remain unchanged.

In 1.61, `analyze_logical_and_operation()` and `analyze_logical_or_operation()` restore the evaluated
scope (`restore_certainty()` and its locals) at their end, just before upstream 1.61's
`narrow_after_finishing_left_operand()` narrows after a `never` RHS, so that narrowing applies to
the restored scope. A `&&` RHS starts from upstream 1.61's `left_true_context` when the LHS is itself
a `&&`, and from the left operand's context otherwise.

The original public `variables` flow fixture retains both PHPStan 2.3.1 diagnostics for `$matches`
at lines 99 and 100. Fresh captures also confirm the unchanged transfer-fixture expectations.
The existing live-scope observer adds `&&`, `||`, post-expression, and nested-RHS output-argument
controls. Their expected certainty follows independent PHPStan 2.3.1 reads, not cached type presence.

All 51 tests pass across `variables`, `object_intersections`, `incoming_isset`, `closure_from_callable`,
`closure_freshness`, `never_calls`, and `never_identity`. The four original variable configurations
also match fresh PHPStan 2.3.1 captures without changing their expectations. Fresh profiles cover
**40/40 changed analyzer executable production lines** against `ea303bb457f6342e24d948076bfbca4ef785d0a1`,
without exclusions. The measurement intersects the changed lines with a direct LLVM LCOV export.
The analyzer dependency is explicitly instrumented:

```sh
cargo llvm-cov --offline --dep-coverage mago-analyzer --no-report -p punphp-analyse \
	--test variables --test object_intersections --test incoming_isset \
	--test closure_from_callable --test closure_freshness --test never_calls --test never_identity
```

## Nested variable-name observations

Read and assignment-target preparation analyze a nested variable's name through the expression
dispatcher. Inner indirect names therefore receive ordinary hooks even when the outer target
allows undefined variables, as in assignment, isset, empty, coalescing and unset.

Pun records a nested target's certainty before evaluating its name, matching DefinedVariableRule's
incoming scope. Indirect names retain their post-name observations, including assignment side
effects. The existing public variable fixture includes both forms, three-level nesting, defined
and maybe-defined names, and multiline name diagnostics. Expectations come from PHPStan 2.3.1
in all four existing variable configurations; the earlier fixture records remain unchanged.

## Numeric-string accessory retention

String assertion reconciliation transfers the independently retained non-empty accessory, not
nonemptiness implied by numericness. Numeric refinement still proves semantic nonemptiness.
Pun's type conversion reads the retained-accessory query, so bare numeric-string stays bare while
an explicitly intersected non-empty accessory survives assignments and branch merges.

The native float-to-string constructor marks nonemptiness as implied by numericness, matching
PHPStan 2.3.1's `FloatType::toString()` (`src/Type/FloatType.php:129–136`). Its numeric, uppercase,
and semantic nonempty guarantees are unchanged. The existing native-cast oracle stays unchanged.

String scalar snapshots retain the existing semantic flag at bit 2. Bit 4 records numeric-implied
nonemptiness without a separate accessory. The decoder reconstructs the constructor's accessory
argument from both flags. The existing casing wire matrix checks bare numeric flags 21 alongside
explicit numeric flags 5 for every casing state. Object layouts and message version headers are
not changed by this patch.

The source contract and public PHPStan 2.3.1 regression are documented in
`mago-codex/PATCHES.md`, under “Numeric-string nonempty accessories”.

## Literal string-offset reads

`src/utils/expression/array.rs::handle_array_access_on_string()` retains the byte selected by a
single inferred integer literal from a known literal string. Negative offsets count from the end.
The reference is PHPStan 2.3.1's `src/Type/Constant/ConstantStringType.php:440–484` at
`cb3b7e99489b2e3789ee2eec10501cb7a72580ea`. Its valid offsets are `-strlen` through `strlen - 1`,
where `strlen` counts PHP bytes, not Unicode characters.

An out-of-range read returns ErrorType, including reads from an empty string. Isset analysis uses
the existing absent-value placeholder so coalesce selects its fallback. Definitely noninteger
indexes still fail before literal extraction; numeric strings, booleans, floats, and null are not
coerced into integer indexes. The helper consumes the already inferred index without evaluating it again.

The public `variables` regression appends four-mode PHPStan captures to
`crates/pun-analyse/tests/fixtures/variables.json` without changing its 236 earlier records.
Controls cover positive and negative bounds, a large index, empty strings, noninteger indexes,
multibyte and binary receivers, defined and maybe-defined names, receiver and index reassignment,
an exact-offset write, union receivers, and coalesce fallbacks. The existing nested-name, multiline,
and array-offset controls remain intact.

This patch does not implement PHPStan's finite-range character unions for nonliteral integer indexes,
specialize template-bound indexes, or reconstruct a whole string after character writes. These paths
retain their existing inference; the exact-offset write control checks the existing stored offset only.
For example, fresh PHPStan yields `''|'f'|'o'` for `'foo'[$index]` when `$index` has general type `int`;
that range-based inference is not part of this correction. The patch does not establish complete
DefinedVariableRule or CompactVariablesRule parity.

## Failed static property reads

`expression/access/static_property_access.rs` emits `ErrorType` for an unresolved static property,
not null. A failed alternative in a finite name union contributes the same error type.
The existing union combiner preserves that identity alongside successful property alternatives.
Real null properties retain their declared value and decrement deprecation diagnostics.

This follows PHPStan 2.3.1's
[`StaticPropertyFetchHandler::composeResult()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/StaticPropertyFetchHandler.php#L170-L223).
`InvalidIncDecOperationRule` checks the completed operand read before the virtual property write.
Pun already captures that read through its expression hook. No diagnostic filter, inc/dec rule,
conversion, or shared combiner change is needed.

Pun's property checker also applies the virtual `PropertyAssignNode` check to direct static names.
Expression names already receive that check. Both paths reuse the same receiver and visibility checker,
matching `AccessStaticPropertiesInAssignRule` rather than omitting the direct name's second finding.

The public `statements` controls compare direct reads, finite dynamic reads, mixed successful and
failed alternatives, all four inc/dec forms, actual null and nullable properties, valid names,
unknown names, visibility, and instance-property access with fresh PHPStan captures at levels 2 and 8.
The original `static-property-names/boundaries.php:61` control retains its four primary property
findings without the spurious `preDec.type` on null. Existing receiver and visibility resolution,
null receiver handling, and the separate error-path fallback remain unchanged.

The level-2 operand capture matches all 52 diagnostics, including tips and ignorability.
The strict level-8 capture retains two separate missing `assign.propertyType` findings for `++`
of a property declared null. `types/properties.rs::increment()` checks write access and readonly
rules, but explicitly omits the assigned-value type check. That rule needs the written value,
which differs from a postfix expression's result. This patch does not duplicate that rule in
`inc_dec.rs` or change its expectation. The complete statements run therefore has 21 passing
tests and one failing new operand test. All original statements tests pass.

A supplemental level-10 oracle capture also exposes the unchanged error-path fallback for static
access to an instance property: PHPStan reports `preDec.type` on mixed, while the analyzer retains
never. The missing-property producer fix does not change this distinct resolver failure.
Neither remaining boundary requires a conversion change.

Fresh LLVM profiles from public `run()` calls cover all five added executable production lines,
without exclusions. The existing dispatch after removal of the direct-name restriction executes
101 times. The analyzer dependency is explicitly instrumented with `--dep-coverage mago-analyzer`.

## Increment and decrement virtual property writes

`expression/unary.rs` keeps a postfix expression's completed operand read before mutation.
The expression returns that old value. Its virtual property assignment uses the new value,
as a prefix expression does. The operator span carries the virtual assigned value through the
existing span-keyed expression observations. No source expression has that span.

Finite dynamic static names need a separate value for each reflected property.
`expression/access/static_property_access.rs` retains the resolved name and type pairs before
a broader alternative or `ErrorType` absorbs them. The selector is evaluated once.
The existing increment and decrement type operations compute each narrowed written value,
without another evaluation or assignment. Speculative collector recordings prevent those
type queries from repeating the operand's diagnostics. A keyed type at the operator span
transports the named virtual values. It does not describe a PHP array expression.

The shared type operations also preserve `IncDecTypeHelper`'s nonconstant string cases.
Literal-string stays literal-string. Numeric-string produces a benevolent integer and float
union. Other strings produce a benevolent string, integer, and float union. The existing
benevolent-type flags carry that contract through conversion, avoiding false assignment errors
for ordinary string properties. Constant numeric strings retain their exact arithmetic values.

Pun's existing `types/properties.rs` write checker reads these observations and calls its
existing assigned-value acceptance check. Direct names still use the ordinary written type.
Finite static names use the same property reflection, visibility, readonly, and acceptance
checks. Unknown names find no reflected property. Offset writes retain their existing checks.

`resolver/static_property.rs` treats static access to an instance property as a failed read,
using `ErrorType` rather than never. An inaccessible static property still has its reflected
value type. These contracts preserve real null deprecations and strict mixed operand checks
without filtering diagnostics or changing conversion.

The source contracts are PHPStan 2.3.1's
[`PostIncHandler`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/PostIncHandler.php#L55-L101),
[`IncDecTypeHelper`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/Helper/IncDecTypeHelper.php#L45-L145),
[`TypesAssignedToPropertiesRule`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Rules/Properties/TypesAssignedToPropertiesRule.php#L43-L125),
and `StaticPropertyFetchHandler` linked above. Public `statements` fixtures retain independent
PHPStan captures at levels 2, 8, and 10. They distinguish the expression result from the stored
value with null, literal integer, and numeric-string properties assigned from prefix and
postfix expressions. Other controls cover finite unions, failed and unknown names, visibility,
receiver errors, readonly properties, and multiline positions.

The retained level-8 operand fixture now reports both missing null-property assignment errors.
The level-10 fixture also reports the mixed operand error for static access to an instance property.
The complete `statements` suite passes with these unchanged expectations.

## For and while entry-scope pollution

`Settings::pollute_scope_with_loop_initial_assignments` defaults to true. Pun transports PHPStan's
`polluteScopeWithLoopInitialAssignments` from resolved parameters through `Project` and every inference
entry point. `checkMaybeUndefinedVariables` controls reporting independently.

The reference is PHPStan 2.3.1 at `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`:

- `src/Analyser/StmtHandler/ForHandler.php:306–322` selects or joins whole scopes. A false first condition
  or a terminating body selects the evaluated header scope when enabled, or the pre-loop scope when disabled.
  A possible first iteration joins the selected entry with the computed exit. A guaranteed first iteration
  joins the pre-loop scope only when pollution is disabled.
- `src/Analyser/StmtHandler/WhileHandler.php:215–221` joins the first falsey condition scope on a possible
  zero-iteration edge. Disabling pollution adds the pre-loop scope on that edge only. A definitely-entering
  while does not acquire the for loop's extra pre-loop edge.
- `ForHandler.php:175–190` evaluates all header expressions but uses only the last condition's truthiness.
  Upstream 1.61 now does this itself: `statement/loop/for.rs` treats the loop as infinite when its last
  condition is missing or an always-true literal (`is_always_true_literal()`), replacing Pun's
  empty-condition check, and `apply_pre_condition_to_loop_context()` takes upstream's `tested` flag for
  the last condition.
- `ForHandler.php:273–295` generalizes the final body's holders with the update scope before falsey
  condition reconciliation. `MutatingScope.php:5014–5129,5157–5245` retains the incoming holder set and
  certainty; differing constant-string buckets retain literal origin and common string accessories.

The existing shared loop owner captures actual variable scopes after header evaluation and before truthy
reconciliation. Its existing joins union types and combine variable certainty, including conditional holders.
No variable-name scan or diagnostic rewrite is involved. The existing break and continue scopes still route
local and outward exits. A dead back edge does not publish update writes or widen the next iteration. Updates
are still analyzed on a detached copy for diagnostics, as in PHPStan's final walk. An outward exit from a
guaranteed first iteration cannot fall through into an enclosing loop's update expressions.

`statement/loop/mod.rs::inherit_loop_block_context()` gives a known-infinite loop with a break only its
observed `break_locals` after the loop: an always-true condition has no normal exit in
WhileHandler or ForHandler. The merge keeps this in place of upstream 1.61's restore of
`possibly_redefined_loop_parent_variables` for such loops, and keeps upstream 1.61's `body_always_ends`
check, under which a loop whose body always ends cannot be left.

The public `variables` test compares resolved default, enabled, disabled, and quiet configs against fresh
PHPStan diagnostics and `dumpType()` output in `tests/fixtures/loop-pollution/expected.json`. The fixture includes
PHPStan's original `loop-initial-assignments.php` and `bug-11545.php`, plus entry writes, existing definite and
maybe-defined variables, zero and guaranteed iteration, comma conditions, update-only versus existing holders,
dead-update diagnostics, termination, nested exits, a conditional holder, and an update that invalidates a
dynamic-offset holder's parent. `capture.php` canonicalizes paths before configuring `pathRoutingParser` so
reflection does not discard the original fixture bodies. The disabled bug-11545 contract reports `$result`
as maybe defined at line 24. The existing dead-code fixture now also reports its original terminating-for
comparison at `src/conditions.php:602`, verified with fresh PHPStan; the test no longer masks that expectation.

This setting does not alter do-while, foreach, or standalone block pollution. Native loop transfers remain
unsupported and invalidate the native state on the existing path. This patch does not add a second flow engine
or claim complete DefinedVariableRule parity. Scalar, array, reference, and template generalization beyond the
constant-string update contract retain the existing inference engine's behavior; this is not a complete port
of `MutatingScope::generalizeType()`.

## Foreach body and exit-scope pollution

`Settings::pollute_scope_with_always_iterable_foreach` defaults to true. Pun transports PHPStan's
`polluteScopeWithAlwaysIterableForeach` from resolved parameters through `Project` and each inference entry
point. The setting is independent of `checkMaybeUndefinedVariables` and loop-initial pollution.

The reference is PHPStan 2.3.1 at `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`:

- [`ForeachHandler.php:157–184`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/StmtHandler/ForeachHandler.php#L157-L184)
  narrows the iterable against `[]` at body entry only when pollution is enabled. Pun uses the existing
  nonempty-countable reconciler, which retains non-array alternatives rather than asserting truthiness.
- [`ForeachHandler.php:285–335`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/StmtHandler/ForeachHandler.php#L285-L335)
  joins reachable body ends with local break and continue exits. The shared loop owner records these actual
  scopes separately from speculative back edges. Convergence comparisons include the new scope fields.
  Outward exits still reach their existing target loop.
- [`ForeachHandler.php:458–474`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/StmtHandler/ForeachHandler.php#L458-L474)
  merges a possible zero-iteration edge narrowed to `iteratee === [] || is_object(iteratee)`, regardless of
  the setting. A definitely empty iterable restores entry. Guaranteed iteration uses final holders when
  enabled, or projects them onto entry when disabled. Entry is captured after iterable evaluation, so
  assignments in the iterable expression remain unconditional. Guaranteed termination cannot fall through.
- [`MutatingScope.php:4960–5008`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/MutatingScope.php#L4960-L5008)
  retains final types, combines entry and final certainty with AND, makes new holders maybe-defined, and
  preserves entry-only holders. Pun aligns existing holder types before its existing scope join. This avoids
  unioning overwritten entry types or creating conditional implications from artificial type differences.
  The join intersects existing conditional holders. Projection restores entry's `after_extract_call` state.
  Projection follows the existing array refinements and unrolling, which supply final types but cannot
  make array-valued bindings or body assignments definite when pollution is disabled.

Public `variables` and `project` tests use resolved default, enabled, disabled, quiet, and independent configs.
`tests/fixtures/foreach-pollution/capture.php` regenerates full PHPStan diagnostics and `dumpType()` expectations.
Controls cover the original `foreach-always-iterable.php`, nonempty and possibly empty parameters, literal
arrays, key and value bindings, assignment and property iterables, empty-edge types, local and outward exits,
termination, definite and maybe-defined holders, conditional-holder invalidation, unset, and extract.
The do-while, standalone block, and loop-initial controls retain their separate behavior.

The `extract()` controls use `expression/call/function_call.rs::extract()`, Pun's port of
`FuncCallScopeEffectsHelper`: a constant array assigns its string keys, and any other argument sets
`variable_state.after_extract_call`, so `can_any_variable_exist()` holds. Upstream 1.61's
`has_extracted_variables` block flag is deliberately never set, and its checks in `expression/variable.rs`
are removed. After any `extract()`, that flag suppresses the possibly-undefined report and reads an
unknown variable as `mixed` without an undefined-variable error, whatever the argument. PHPStan lets
any variable exist only when the argument is not a constant array.

Native loop transfers still invalidate native state before the loop on the existing path. This patch does
not reconstruct paired native types, extend iterable reconciliation, or claim complete DefinedVariableRule parity.

## Finite integer string-offset reads

This follow-up implements the finite-range inference left open above. The owner remains
`src/utils/expression/array.rs::handle_array_access_on_string()`. Its reference is PHPStan 2.3.1 at
`cb3b7e99489b2e3789ee2eec10501cb7a72580ea`:

- `src/Type/Constant/ConstantStringType.php:440–486` intersects integer offsets with the valid byte interval.
- `src/Type/IntegerRangeType.php:725–743` enumerates only a bounded range whose maximum minus minimum is
  at most 128. This permits 129 indexes, regardless of how many distinct bytes they select.
- `src/Type/StringType.php:70–84` supplies ErrorType for wholly invalid integer reads and otherwise
  supplies the inherited `non-empty-string` fallback.

A single bounded range after intersection produces a deduplicated union of selected PHP bytes.
The union includes `''` only when the original offset is not wholly valid. Its absence flag preserves
coalesce fallbacks. Empty receivers and wholly invalid ordinary integer offsets produce ErrorType.
Singleton intersections, constant-integer unions, disjoint ranges, and ranges over the enumeration
limit retain the inherited fallback instead of approximating a character union.
Inherited fallbacks retain possible absence unless the ordinary integer offset is wholly valid.
An empty coalesce fallback therefore stays possible for partial ranges and uncertain indexes.

Integer templates also retain the fallback, including templates with finite or invalid bounds.
`IntegerRangeType::tryIntersect()` (`src/Type/IntegerRangeType.php:588–626`) does not simplify these
templates to a range. A template bounded by one constant integer inherits the literal read instead.

The existing public string-offset fixture covers bounded and unbounded ranges, negative indexes,
partial and invalid intervals, integer unions, duplicate bytes, empty and binary strings, the
enumeration boundaries, and noninteger and template controls. Four-mode variable-name captures
append to the earlier 318 records without changing them. Whole-string reconstruction after writes,
broader inference completeness, and whole-rule activation remain outside this correction.

A preceding failed read of the same variable-key expression can still leave a cached ErrorType
that `src/expression/array_access.rs` reuses inside coalesce without consulting this helper.
The empty-string coalesce control runs independently of earlier reads. Repairing that cache contract
requires its expression owner and is not part of this patch.

## Cached offset reads and absence

This follow-up repairs that cache boundary in `src/expression/array_access.rs`. Its reference is
PHPStan 2.3.1 at `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`:

- `src/Analyser/IssetabilityDescriptor.php:105–128` checks offset presence from the evaluated receiver and index.
- `src/Analyser/IssetabilityResolution.php:68–91` keeps offset presence separate from the cached value type.
- `src/Analyser/ExprHandler/ArrayDimFetchHandler.php:149–175` computes the read without evaluating its children again.

Failed reads no longer populate or satisfy the offset-value cache. Nullable cache entries use the
existing array-target helper, which also handles absence probes. The result retains valid narrowed
values with the helper's presence flags. A coalesce-only null placeholder cannot replace a failed read
or add null to a nonnullable array value. A present key containing ErrorType remains an error value,
not an absent key. Postfix indexes keep their saved narrowing and execute once.

The public fixtures retain the earlier 340 variable records and 78 string-offset dumps. Appended
PHPStan captures cover reads before and after coalesce, isset, and empty, literal and variable keys,
failed array and string reads, narrowed values, receiver and index changes, writes, and postfix indexes.
The existing input-state and failed-read cascade regressions remain unchanged.

Successful nonnullable cache entries retain their existing path. General dynamic-key presence after
value narrowing needs a coalesce scope-join correction outside this expression owner. In the appended
`validNarrowedCache()` control, PHPStan returns `'unusedNarrowedFallback'|int` and `bool`, while the
cache returns `int` and `true`. In `cachedValueNarrowing()`, PHPStan returns `string|false`, while the
cache returns `string`. The public dump regression retains these expectations without exemptions
and still fails on those three records.

Refreshing those entries' presence flags alone is insufficient: `src/expression/binary/null_coalesce.rs`
reconciles the false edge to null and joins that null into the successful cached value. Later ordinary
reads then change from `int` to `int|null`, or from `string` to `string|null`. A separate value-preserving
absence join is required before the nonnullable cache path can use the same presence refresh.

Whole-string reconstruction after literal-key writes remains outside this correction. The written-byte
cache control uses a variable key, which the existing assignment owner stores. No variable-rule flow
engine, diagnostic filter, selector, or pollution setting changes. These controls do not establish
complete inference or whole-rule parity.

## Coalesce absence and stored null values

This follow-up separates an absent offset from an existing null value in
`src/expression/binary/null_coalesce.rs`. The reference is PHPStan 2.3.1 at
`cb3b7e99489b2e3789ee2eec10501cb7a72580ea`:

- `src/Analyser/ExprHandler/CoalesceHandler.php:58–104` narrows the successful read and joins its scope
  with the RHS scope, including counterfactual RHS effects.
- `src/Analyser/ExprHandler/Helper/CoalesceCompositionHelper.php:53–71` obtains RHS narrowing from
  false isset rather than an unconditional null assertion.
- `src/Analyser/ExprHandler/Helper/DefaultNarrowingHelper.php:633–784` retains maybe-absent values,
  narrows required offsets to null, and filters top-level constant-array alternatives.

Isset probes refresh presence independently of a cached nonnullable value. Coalesce uses the evaluated
index without evaluating a postfix operand again. Its successful scope keeps the nonnullable cached
value. Its RHS scope retains a maybe-absent read without inventing a stored null, but a required offset
receives actual-null narrowing. Nested probes do not assert intermediate-key existence.

`src/reconciler/simple_negated_assertion_reconciler.rs` reuses the existing required-offset query and
filters sealed keyed-array and list alternatives. A required nonnullable entry excludes its alternative.
An optional nonnullable entry is absent only when no alternative permits null at that key.

The strict public regression now matches all 152 existing string-offset records, including both
cached-narrowing negative controls. All 352 variable records remain unchanged. Fresh PHPStan captures
extend the existing coalesce-scope fixture with nullable and optional entries, RHS writes, parent and
index overwrites, nested reads, constant alternatives, and evaluated postfix indexes.

The expanded coalesce-scope regression still has seven mismatches at lines 127, 153, 168, 202, 211, 265,
and 294, including loss of the empty-list alternative.
The shared `src/context/variable_scope.rs::merge_variable_scope_types()` join collapses distinct array
shapes and retains offset-expression caches found in only one continuing branch. PHPStan's
`src/Analyser/ScopeOps.php:204–256,278–290` discards such maybe-certain offset holders while retaining
maybe-defined direct variables. The needed shared interface is a coalesce join that preserves array
shapes and intersects offset-cache presence across continuing branches, without changing direct-variable
certainty or conditional holders. Value absence flags alone do not describe holder certainty.
This patch does not change that shared join, and the expanded test remains strict and failing.
It is not an integration-ready claim of complete coalesce or variable-rule parity.

## Coalesce continuing-scope join

`src/context/variable_scope.rs::merge_coalesce_scope_types()` selects a coalesce-specific mode of
the existing scope join. Closed array values use `combine_union_types_preserving_array_shapes()`,
including empty alternatives. Open arrays retain the existing generalizing union. Contained closed
alternatives are removed, so a stored ErrorType absorbs the counterfactual null alternative without
changing the offset reader. A pair of closed keyed shapes can combine one additional key into an
optional entry when every shared entry is identical and neither shape is empty.

Offset-expression cache entries survive only when every continuing branch stores that fact. The
holder check does not use the stored value's possibly-undefined flag. The coalesce RHS also skips
parent assertions for mixed reads, including failed reads. Otherwise, asserting an absent parent's
type can synthesize its definition and hide the next nested probe's undefined-root diagnostic.

The source contract is PHPStan 2.3.1's `src/Analyser/ScopeOps.php:204–256,278–290` at
`cb3b7e99489b2e3789ee2eec10501cb7a72580ea`. The array union follows
`src/Type/TypeCombinator.php:1147–1251,1602–1643` and the one-key subset of
`src/Type/Constant/ConstantArrayType.php:2987–3045`. The mixed-parent guard follows
`src/Analyser/ExprHandler/Helper/DefaultNarrowingHelper.php:722–725`.

Direct-variable certainty, conditional holders, and impossible-branch handling still use the existing
join. Only the coalesce caller selects the new mode. Loop and try/catch joins retain their existing
union behavior, and loop generalization is unchanged.

The 78-record scope fixture and the strict string-offset and variable expectations are unchanged.
The public scope test now compares every record, including the seven previously filtered coalesce
diagnostics. On the unchanged parent, seven scope records differ. The new join resolves those
differences, preserves the 152 strict failed-offset and 352 variable records, and keeps both cached-value
narrowing controls. The existing dead-code fixture checks repeated probes of an absent array root.

The array reduction is bounded. It does not port every `TypeCombinator` array-union optimization or
establish complete coalesce, string-offset, or variable-rule inference parity.

## Standalone block scope pollution

`Settings::pollute_scope_with_block` defaults to true. Pun passes `polluteScopeWithBlock` from resolved
parameters through `Project`, `Checks`, `Checker`, and every primary and secondary inference entry point.
The setting is independent of maybe-undefined reporting, loop-initial pollution, and foreach pollution.

The reference is PHPStan 2.3.1 at `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`:

- [`BlockHandler.php:48–69`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/StmtHandler/BlockHandler.php#L48-L69)
  evaluates the body once. Enabled pollution returns its actual scope. Disabled pollution joins incoming
  and final scopes but keeps the actual termination, exits, throws, and effects.
- [`MutatingScope.php:4514–4577`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/MutatingScope.php#L4514-L4577)
  joins holder types and certainty, combines conditional holders, joins native types, and ANDs extract state.
  Pun uses its existing variable-scope and native-scope joins. Only scope state changes after body analysis.
  Existing control-flow artifacts and other body effects remain intact.

Mago's CST also represents control-statement braces as `Statement::Block`. PHP-Parser exposes those bodies
as statement lists, so they must not receive standalone-block pollution. The statement dispatcher records
the spans of the actual braced bodies of `if`, `elseif`, `else`, `for`, `while`, `foreach`, and `do`.
These immutable body roles remain distinct from nested standalone blocks and blocks inside colon-delimited bodies.
The default-enabled path does not collect those spans. No parser or variable-scope implementation changes.

Public `variables` and `project` tests compare resolved default, enabled, disabled, quiet, and independent
configs with fresh PHPStan output in `tests/fixtures/block-pollution/expected.json`. `capture.php` regenerates
the diagnostics, full types, and scalar native types. Controls cover asymmetric holders, nested blocks,
conditionals, return, throw, local and outward exits, unset, extract, output arguments, expression effects,
include inference, exhaustive matches, body braces, colon syntax, and unchanged surrounding code.
The public Analyzer test checks native exit unions, unchanged full artifacts, and single visits to marked reads.
Plugin-error controls check that a failed body remains an error rather than a continuing optional branch.

This patch does not port PHPStan's separate `VariableFlow` liveness algebra or extend the existing scope joins.
Unsupported native transfers retain their existing invalidation behavior. This is not a complete variable-flow
or DefinedVariableRule port.

## Evaluated for and while condition formulas

`src/statement/loop/mod.rs::apply_pre_condition_to_loop_context` now derives each for or while
condition's formula after the existing expression evaluation. The formula therefore uses the operand
types from that pass, including assignments in earlier comma-separated conditions. Formula extraction
does not evaluate the expression again. The first-falsey snapshot uses the same evaluated formula.

Previously, the helper reconciled clauses cached before the first condition evaluation. For
`$n = strlen('./-'); for ($i = 0; $i < $n; $i++)`, those clauses lacked `$n`'s literal value.
The symbolic comparison alone did not narrow `$i`, leaving `int<0, max>`. Finite string-offset
inference then correctly included `''`, which caused an extra `argument.type` diagnostic for
`explode($chars[$i], 'Mercedes-Benz')`. The evaluated comparison supplies the existing integer
assertion with the upper bound `3`, restoring `int<0, 2>` and `'-'|'.'|'/'`.

Upstream 1.61 added the helper's `tested` parameter, true only for the last for condition, and a
first-application rebuild of the stored clauses from the evaluated formula when
`condition_needs_analyzed_types()` holds. The merge keeps both beside Pun's per-pass formula: only the
tested condition derives evaluated clauses, takes the first-falsey snapshot, and narrows the body.
Earlier comma-separated conditions are evaluated but contribute no clauses.

The reference is PHPStan 2.3.1 at `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`:

- [`ForHandler::processStmt()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/StmtHandler/ForHandler.php#L175-L194)
  takes the truthy scope from the evaluated condition result. Its later passes also use each
  evaluated condition's truthy scope.
- [`StrlenFunctionReturnTypeExtension::getTypeFromFunctionCall()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/Php/StrlenFunctionReturnTypeExtension.php#L35-L65)
  derives the literal byte length from constant scalar strings.

Do-while retains its cached post-condition formula: its body includes an unconditional first
iteration, which must not inherit a later iteration's evaluated upper bound. Cached exit formulas,
condition-complexity reporting, convergence, and exit generalization are unchanged. The patch does
not change string-offset inference or introduce a numeric relation engine.

The public `failed_string_offsets` target checks the original `testBug11506` through `run()` at
levels 5 and 9. PHPStan reports no diagnostics at either level. Its existing offset fixture adds
18 fresh PHPStan dump records for constant and parameter bounds, a zero-iteration exit, a bound
reset by the condition after a body write, comma-separated assignment and postfix results, while,
the unconditional do-while control, and a growing body bound that must still allow `''`.
All 152 earlier oracle records remain unchanged.

The oracle capture uses the pinned executable, the existing `failed-reads/phpstan.neon`, level 0,
and the explicit `string-offsets.php` path. Only absolute file keys are reduced to basenames.
Integer-union bound propagation and precise numeric writes from postfix expressions remain outside
this correction.

Fresh instrumentation covers **11/11 changed executable production lines**, with no exclusions.
The measurement uses direct `llvm-cov export` over the offset test executable and the fresh merged
profile. Cargo, Rayon, and the test harness each use one job, with incremental compilation disabled.
The offset, variable and loop-pollution, project, statement, dead-code, and native-lane controls pass.
The incoming-isset target retains its baseline certainty mismatch at `flow.php:228–229`, also
reproduced with main's pre-fix executable. Both 246-case Functions partitions at levels 5 and 9
have zero new mismatches. Their harness failures report only the existing stale `testBug1946` gap
at each level. No gap or earlier expectation changes are part of this patch.

## Foreach entry holder values and mixed-template identity

`src/context/variable_scope.rs::merge_scope_types()` skips values whose incoming scope explicitly
marks the holder absent. Reconciliation can leave a diagnostic-only null placeholder in `locals`
after an impossible positive `isset`. PHPStan has no incoming value to union on that edge.
Including the placeholder makes a later nonnullable foreach assignment appear nullable and prevents
a terminating positive `isset` from establishing absence on the remaining edge.
The source contract is PHPStan 2.3.1's `src/Analyser/ScopeOps.php:204–256` at
`cb3b7e99489b2e3789ee2eec10501cb7a72580ea`. The check uses explicit absence, not value nullability
or possibly-undefined flags.

`src/statement/loop/foreach.rs` retains a single mixed-bound template's identity when narrowing the
zero-iteration edge to the empty array. The empty array intersects that template instead of becoming
an independent union member. PHPStan's `src/Analyser/StmtHandler/ForeachHandler.php:459–474` joins
the body with the scope narrowed by `iteratee === [] || is_object(iteratee)`.
Concrete array bounds and non-template values keep their existing reconciliation.

The public `scope_joins` regression captures all 40 PHPStan records across maybe-variable reporting
and foreach and loop pollution settings. Controls retain actual nullable foreach values, plain mixed
iterators, and object-bound templates. Existing incoming-isset and strict-mixed expectations remain
unchanged. This prerequisite does not enable the shared array-shape join rollout, change loop
widening, or claim complete parity for concrete template-array intersections or null-context
assertion specifications.

### Shared continuing scopes and expression-statement specifications

Real continuing edges use the bounded shape-preserving union and offset-holder intersection that
previously applied only to coalescing. Foreach's pollution-off result remains a final-value and
entry-certainty projection. Loop widening, provisional inheritance, and coalesce result types
remain separate from the shared join.

Invocation assertions record walked null-context specifications instead of changing a skipped
operand's scope. Expression statements compose those specifications with the existing algebra
and reconciler. This follows PHPStan 2.3.1's `ExpressionHandler`, `BooleanNarrowingHelper`, and
`ExpressionResult` contracts. The builtin `assert` extension retains its truthy-argument
specifications in both boolean branches. Host assertion providers use the same deferred boundary.
`invocation/post_process.rs::record_null_context_assertions()` replaces upstream's
`apply_assertion_to_call_context()`. Upstream 1.61's new step there, which saturates the block's
clauses with the call's assertions and reconciles the implied assertions on other variables, is not
ported: the expression statement already composes the recorded specifications with those clauses.

The public `scope_joins` target retains 40 foreach-entry records and all original 123 asymmetric
join records. Fresh PHPStan captures extend the join matrix to 131 records and add 86 null-context
records. The latter cover independent and common offsets, conjunction and disjunction, assignment,
overwrite, negation, XOR, builtin assertions, and plugin-provider controls. A public Analyzer test
supplies the provider controls through a real host assertion provider, without duplicate PHPDoc
assertions, and compares the three observed values with the same PHPStan capture.

The shared PHPStan `reduce_arrays` prerequisite preserves non-plain empty intersections and
templates separately, matching `TypeCombinator::reduceArrays` at lines 1552–1560. Plain empty
shapes still participate in merging. Its existing template-array oracle capture retains all
104 earlier records and adds 24 input-order and strategy controls. These cover list and empty
templates, plain array bounds, impossible non-empty bounds, and optional and empty partners.
Before the correction, 14 controls fail and four public join records lose the list-template arm.
After the correction, both the standalone public-type discriminator and all strict records pass.
No foreach or converter workaround replaces the shared combiner correction.

All 121 tests in the 16 selected neighboring targets pass, including block, loop, foreach,
incoming-isset, strict-mixed, variable, failed-offset, coalesce, native, and try controls. All four
scope tests and all 257 captured records pass, as do all 79 PHPStan-crate tests. Fresh exact-source
instrumentation covers 169/169 changed analyser lines and 7/7 shared PHPStan lines without
exclusions. Cargo, Rayon, and the test harness each use one job, with incremental compilation disabled.

### Continuing if-branch union order

`src/statement/if.rs` joins continuing scopes in reverse branch order. PHPStan 2.3.1's
`IfHandler.php:112,136,149` merges each later branch into the accumulated earlier scopes, and
`ExpressionTypeHolder::and()` unions the receiver's type before the other holder's type.
Both PHPDoc and native holder joins retain that order. The pure-call collector exposes underlying
union order when it selects the last reflected method for a no-effect diagnostic. Sorting type
descriptions or changing the diagnostic would leave the shared scope contract wrong.

A fresh seven-function public oracle matrix distinguishes both assignment orders, explicit else,
elseif, and full else chains, with two terminating-branch controls. Before this correction five
diagnostics choose the wrong class. Afterward all seven complete diagnostics match. The original
level-4 DeadCode fixture supplies the maintained regression test.

### Conditional type holders on continuing branches

`context/variable_scope.rs` retains conditional consequences when branch types differ, even when
both branches definitely define the target. Guards use the representable difference between the
incoming types. Absorbed or overlapping guards follow PHPStan 2.3.1's target exclusions rather
than proving presence from a potentially shared value. Inherited consequences with the same guard
merge their target types across continuing branches.

Reconciliation supplies only explicitly specified expressions to holder matching. Exact matches
take precedence over supertype matches, absence consequences require an exact match, and matching
consequences intersect existing target types. Assignments and unsets invalidate holders that
reference the changed variable, including symbolic indexes. A completed branch join does not
specify all its expressions again.

Ordinary array reads no longer insert derived values into `locals`. Those values belong to
expression observations, not the specified expression holders used to create correlations.
Explicit offset refinements still participate in reads, including coalesce and postfix-index
controls. PHPStan keeps its derived `resolvedTypes` cache separate from `expressionTypes`.

The source contract is PHPStan 2.3.1 at
`cb3b7e99489b2e3789ee2eec10501cb7a72580ea`: `ScopeOps.php:371–592` creates holders,
`:689–810` invalidates them, and `:985–1066` matches specified guards.
`MutatingScope.php:4370–4409` intersects consequences, and `:4720–4775` merges same-guard holders.
`MutatingScope::getType()` records derived values in `resolvedTypes`, independently of those holders.

The public `conditional_type_correlation` target compares complete PHPStan captures in four
configurations. Controls cover literal receiver calls, unpack arrays, asymmetric equality,
overlapping and absorbed bounds, constant-array and interface guards, inherited consequences,
prior target narrowing, writes, unsets, symbolic indexes, and unrelated branches. This change
does not expose counterfactual scopes to named-argument selection or claim dynamic-name parity.

All 207 new oracle records and 106 tests across 18 selected public targets pass. Existing scope,
variable, native, loop, foreach, coalesce, failed-offset, and unset captures remain unchanged.
Fresh dependency instrumentation covers all 160 changed executable lines without exclusions.

### Requested method identity before storage selection

`resolver::method::ResolvedMethod` and `invocation::MethodTargetContext` retain `requested_name`,
the ASCII-case-folded lookup name before trait or ancestor storage selection. Trait aliases keep
their own lookup identity while `declaring_method_id` continues to identify the original storage.
Instance, static, callable, partial, constructor, attribute, magic and implicit invocations carry
the corresponding name without changing resolution, signatures, diagnostics or side effects.
Synthetic constructor and string-cast invocations retain `__construct` and `__toString`, even
when those methods are aliases of differently named trait declarations.

The public `requested_method_names` test observes real invocation hooks and return providers.
It distinguishes original and aliased trait calls, case folding, dynamic alternatives, inheritance,
constructors and implicit string casts. A fresh PHPStan 2.3.1 reflection probe at pinned revision
`cb3b7e99489b2e3789ee2eec10501cb7a72580ea` confirms why storage identity alone is insufficient:
the original `@phpstan-impure` trait method reflects maybe side effects, while its alias reflects
yes. This API only exposes the missing identity; purity consumption and isolated expression
observations remain separate changes.

### Receiver-local mutation invalidation

`invocation::post_process::clear_object_property_narrowings()` follows PHPStan's
`MethodCallHandler` receiver invalidation boundary: constructors, certainly side-effectful
instance methods, and unresolved methods invalidate mutable receiver descendants. Merely
possibly impure methods and static callees preserve receiver facts unless an argument escapes.
Readonly targets and private properties declared outside the callee's reflected class retain
their facts. Conditional guards invalidate without those target-only exemptions, matching
`ScopeOps::invalidateExpression()`. The merge deliberately leaves out upstream 1.61's
`call_may_write_static_property` filter, which forgets `Class::$prop` holders and clauses after a static
method call. PHPStan's `StaticCallHandler` invalidates only `$this` and the volatile expressions of
`MutatingScope::invalidateVolatileExpressions()`, so narrowed static property fetches survive the call.

The reflected requested name, rather than trait storage identity, selects the consuming class,
PHPDoc availability, native return fallback, and constructor classification. The public
`receiver_invalidation` target compares all 39 complete PHPStan 2.3.1 records and a two-record
scanned-stub purity control. It includes inherited aliases, fluent and void returns, readonly
guards, independent receivers, constructors, and private-parent properties. All 32 selected
public tests across twelve targets pass, as do seven instrumented tests. Whole-crate coverage
and the combined original-fixture gate remain separate checks.

### Sequential optional-array joins and offset order

`context/variable_scope.rs` reduces eligible sealed keyed-array pairs even when the union contains
other alternatives. The bounded reduction requires equal shared value types, ignoring holder
certainty flags, and permits at most one extra required key. Optional entries retain their separate
optionality metadata. This prevents independent nullable-property appends from accumulating an
exponential number of shapes without widening discriminators or unrelated alternatives.

Continuing-edge joins retain the incoming array order before reduction. A merged pair occupies the
primary superset's slot and starts with its value types. This includes equal-key pairs with different
optional entries. The shared codex combiner is unchanged. Loop widening and foreach projection keep
their existing paths.

`utils/expression/array.rs` consumes offset alternatives in forward order. Its stack stores the
initial alternatives, deferred intersection bases, and generic constraints in reverse so each pop
visits the next incoming alternative. No callable metadata or diagnostic selection changes here.

The source contract is PHPStan 2.3.1 at `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`:
`TypeCombinator.php:1525–1760`, `ConstantArrayType.php:2987–3114`, and `UnionType.php:978–996`.
This is not a complete `reduceArrays` port.

The public `sequential_scope_joins` target compares complete four-configuration captures for
sequential appends, tagged alternatives, required empty alternatives, and `list<never>` templates.
Its ordering controls cover both superset positions, unrelated alternatives, equal-key optionality,
and template bounds in both orders. A public analyzer hook also retains a deferred intersection
around the same template bounds and compares offset member order with PHPStan's scope API.
The unchanged `Methods/data/bug-12110.php` supplies the large sequential-join control.

The fixture's `capture.php` and `capture-offset-order.php` regenerate the diagnostics and scope
captures with the pinned PHPStan PHAR. Existing expectations remain unchanged.

### Owned call-scope type observations

`Settings::call_scope_observations` requests expression spans inside particular non-nullsafe
instance method calls. The one live expression walk retains each requested expression's own
entry scope. `AnalysisArtifacts::call_scope_observations` returns owned types for each literal
dynamic method name after its equality predicate, or unfiltered answers for identifier calls.
Unreached expressions have no answer. Ordinary analysis retains no scopes.

`observations.rs` follows PHPStan 2.3.1's `NodeCallbackScope`, `ExpressionResult` and
`ClosureCallContextMatcher` at `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`.
Derived arrays, unpack expressions and dependencies are priced on isolated copies when
their stored children cannot answer the asking position. Compatible children consume
their stored results without replaying effects. Variable certainty is checked independently
of cached types. An explicit absence holder cannot supply a cached literal.
Resolved argument parameter contexts, including inference from the stored argument, determine
closure compatibility rather than unconditional closure reuse or changes to captured variables.
Final reflection facts do not replace the retained pre-evaluation scopes.

The pricing fork owns its collector, scope and artifacts. A lexical observer-dispatch
boundary also covers fresh artifacts created inside closures and anonymous constructors.
Observer-marked hooks do not publish another evaluation. Semantic hooks and return,
signature, assertion and throw providers stay active. Raw callback gathering is not used
as an isolation flag. Public controls compare complete real hook counts, live expression
artifacts and diagnostics with observations disabled and enabled.

The public `call_scope_observations` fixtures retain full PHPStan analyser diagnostics
and independently captured precise scope observations. They distinguish per-name receiver,
array and unpack correlations, offset versus dynamic selectors, expression-position
writes and receiver replacements, purity, nested requests, semantic providers, closures
and resolved argument contexts. `closure-matcher.php` captures the extension/raw-context
compatibility guards separately through PHPStan's public matcher.
This facility does not change Pun's rule consumers or activate any named-argument mapping.
Conditional holders, shape correlation and live receiver invalidation are independent prerequisites.

Retained expression completion also runs after successful semantic-hook short circuits.
Public after-expression hooks keep their existing dispatch. A variable selector therefore
retains its position after a provider supplies the receiver type, without another event.
Unfiltered reads require a retained evaluated position instead of silently losing an answer.
Nonvariadic unpack expressions are evaluated before template inference. A provider that
leaves no type uses the existing mixed fallback, not a second evaluation during validation.
Public controls cover these boundaries, generic variadic unpacks, absent and unknown
dependencies, formula-budget exhaustion, and recovered calls with a missing selector.

### Unpacked operands retain written evaluation order

`invocation/analyzer.rs` evaluates unpacked operands alongside ordinary non-closure arguments
in their written order. Closures remain deferred for contextual specialization and raw callback
gathering. Parameter binding, template inference and validation consume the completed expression
types without evaluating an unpack again. A semantic hook that leaves no type keeps the existing
mixed fallback. Zero-parameter callees also evaluate their unpacked operands.

This follows PHPStan 2.3.1's
[`ArgumentsHandler::processArgs()` processing order](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ArgumentsHandler.php#L198-L230)
and its
[single evolving-scope expression walk](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ArgumentsHandler.php#L647-L695).
The existing variadic by-reference flag and callee argument context still reach the same argument
analyzer. The patch does not change named-parameter selection, providers or observation pricing.

The public `call_scope_observations` tests compare operand types and exact expression-hook counts
with fresh PHPStan captures. `unpack-boundaries.php` preserves the filtered named-argument fixture
byte for byte. Its controls distinguish earlier and later assignments, pure calls and impure calls,
for both identifier and dynamic method selectors. `unpack-order.php` adds ordinary, generic,
variadic, by-reference, consecutive-unpack and zero-parameter calls. Semantic-hook controls require
one evaluation even when no expression type is supplied. A failing unpack stops the walk before
later ordinary operands and propagates the plugin error.

From `crates/pun-analyse/tests/fixtures/call-scope-observations`, regenerate each new capture with
`php capture-unpack-order.php /absolute/path/to/phpstan-2.3.1.phar unpack-boundaries.php`
or the same command with `unpack-order.php`.
Assignment-derived conditional holders and Pun's filtered named-argument consumer are separate
changes. These operand captures do not claim to validate those consumers.

### Bounded finite offsets in live array literals

`expression/array.rs` retains bounded integer and string alternatives as constant slots.
The source is PHPStan 2.3.1 at `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`:

- [`ArrayHandler::processExpr`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/ArrayHandler.php#L173-L190)
  passes each key and value's evaluated type to the initializer resolver.
- [`ConstantArrayTypeBuilder::setOffsetValueType`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/Constant/ConstantArrayTypeBuilder.php#L130-L440)
  owns optional slots, matched-key overwrites, and the possible next automatic indexes.
- [`InitializerExprTypeResolver::getArrayType`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Reflection/InitializerExprTypeResolver.php#L644-L765)
  passes literal offsets and optional constant unpack slots to that builder.
- [`IntegerRangeType::getFiniteTypes`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/IntegerRangeType.php#L725-L744)
  bounds range enumeration at 129 values. A finite offset must contain fewer than 256
  alternatives. More than 256 accumulated slots degrade to generic key and value parameters.

A finite offset does not produce a union of singleton arrays. Existing required slots widen,
existing optional slots receive the replacement value, and unmatched keys become optional.
Append visits existing slots in insertion order before it adds the highest possible next index.
Numeric strings use `ArrayKey::from_string` before slot identity and duplicate conversion.
Constant unpacks preserve optional slots and feed integer slots through the append operation.
In 1.61 this state (`finite_key_indexes`, `property_order`, `degraded_finite_keys`, `has_general_unpack`)
sits in `ArrayCreationInfo` beside upstream 1.61's `unkeyed_minimum_count` and `push_unkeyed_int()`,
which count the required items whose integer key the literal cannot pin down and add that many
required elements to a resulting list.

`finite_array_literal_keys` compares the public analyzer's live constant slots, optionality,
nonempty and list flags, exact counts, and degraded key and value types with 50 fresh PHPStan
scope captures. These include 255 versus 256 finite alternatives, 129 versus 130 range values,
256 versus 257 accumulated slots, and exhausted automatic indexes. The test also compares all
five public Pun diagnostics with PHPStan's finalized level-5 analyser results, including the
message, identifier, tip, and ignorable flag. The capture retains PHPStan's precise descriptions
without rewriting them.
`fixtures/finite-array-literal-keys/capture.php` regenerates the capture from the pinned PHAR.

This patch does not add assignment-derived correlations, change filtered-scope observations,
or change Pun's type converter. The live artifact test does not claim byte-identical shape display
order, optional-shape nonempty display, list accessories, or the `oversized-array` display accessory.
Those require metadata outside this file. Constant-array union unpacks retain their existing path.
A finite key after a general or union unpack does not reseal that fallback's generic parameters.

### Nullable nested values in shared closed-array joins

`BlockContext::merge_variable_scope_types` extends its existing closed-array pair reduction
to same-key shapes with at least two slots. PHPStan 2.3.1's
[`ConstantArrayType::legacyIsKeysSupersetOf`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/Constant/ConstantArrayType.php#L2987-L3041)
allows one shared-value comparison to answer No. A nullable nested value instead answers
Yes/Maybe, following
[`ConstantArrayType::isSuperTypeOf`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/Constant/ConstantArrayType.php#L767-L879).

The added proof compares identical non-null alternatives and recursively checks plain keyed
shapes with the same keys. It removes only explicit null alternatives, not void, mixed exclusions
or template bounds. At most one remaining unproved value comparison is allowed: the pair is
eligible even if that comparison is No. Pairs needing broader trinary type relations retain their
existing alternatives. Mago's coercive Boolean containment and nonempty-array identity shortcut
are not substitutes for this proof. Existing superset slot order and optional-key reduction remain.
The new eligibility path excludes callable intersections and differing list metadata on the outer
shapes as well as the recursively compared values.

The public `call_scope_observations` regression compares all 16 frozen PHPStan observations for
overlapping and unrelated nested values in both branch orders. Both overlapping root observations
fail before the correction. Disjoint nested values plus a differing sibling remain separate shapes.
Observation-enabled and disabled walks retain identical live types and diagnostics.
Regenerate with `php capture.php /absolute/path/to/phpstan-2.3.1.phar nested-shared-joins.php`
from `crates/pun-analyse/tests/fixtures/call-scope-observations`.
This is a shared scope-join correction, not a nullsafe or assignment-specific rewrite.

### Constant method names follow union and template contracts

`observations.rs` extracts names from raw types using PHPStan 2.3.1's
[`UnionType::getConstantStrings()` and `pickFromTypes()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/UnionType.php#L1728-L1747).
An alternative without constant strings vetoes the whole union. Template parameters use their
bound, and intersections concatenate the constant strings supplied by their members, matching
[`IntersectionType::getConstantStrings()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Type/IntersectionType.php#L254-L264).
A literal class string (`Foo::class`) counts as a constant string, as PHPStan's `ConstantStringType` holds it, so
`$m = Foo::class; $this->$m()` reports `method.notFound`. A template bounded by a template that is bounded by a single
constant string has none: PHPStan's `TemplateTypeFactory::create()` makes it a `TemplateStringType`, while a union
bound stays a `TemplateUnionType` with its constant strings. `resolver/selector.rs`'s `name_bound()` holds that rule,
as `pun-phpstan`'s `Type::constant_strings()` does, and both `constant_strings()` and `resolve_selector_from_type()`
use it, so `@template U of T` with `T of 'name'` reads and calls through `$this->$name` as `mixed` and resolves no
method. The same name rule now decides every dynamic member name: `resolver/method.rs` and `resolver/static_method.rs`
call exactly the names `constant_strings()` gives a dynamic name (`selector.rs`'s `dynamic_constant_names()`), and a
mixed call when there are none (`U|'name'`, `'name'|null`), as MethodCallHandler and StaticCallHandler do; a static
first-class callable with a dynamic name (`C::$name(...)`) is a plain `Closure` before any resolution, as
`expression/partial_application/static_method_partial_application.rs` now mirrors the instance form's shortcut, while
Mago's own `{$name}(?)` partial application, which PHPStan does not parse, passes `constant_names_only: false` to
both resolvers and keeps the selector's names and invalid-target verdict as before (`'known'|null` resolves `known`;
`crates/pun-analyse/tests/failed_method_callables.rs` covers it), and `resolver/static_property.rs` resolves `self::${$name}` through
`constant_strings()` and reads any other name as `mixed`, as StaticPropertyFetchHandler::composeResult() does (the
string cast still runs for its own diagnostics). On Pun's side, `crates/pun-analyse/src/rules/names.rs`
(`classConstant.notFound`) and `include_file.rs` call `pun-phpstan`'s `Type::constant_strings()` instead of their own
copies, which followed template bounds without that rule (shipfastlabs/pun#34's `crates/pun-analyse/tests/fixtures/instance-property-reads` covers both against
PHPStan 2.3.5).
The public selector fixture covers literal unions, integer alternatives, unknown strings,
callable strings, class strings, literal-bound templates and template intersections.
From `crates/pun-analyse/tests/fixtures/call-scope-observations`, regenerate its capture with
`php capture.php /absolute/path/to/phpstan-2.3.1.phar selector-names.php --dependencies`.

### Requested historical dependencies retain their own evaluation scopes

`observations/history.rs` indexes explicitly requested expressions outside their asking call.
The real walk retains each reached expression's before-scope and its children's stored results.
Call entry imports those snapshots without importing unrelated expression types. An unreached
request still has no answer. Ordinary analysis does not build the index or retain scopes.

Filtered questions apply the future call's name predicate to the historical expression's own
before-scope, following PHPStan 2.3.1's
[`NodeCallbackScope::doGetType()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/NodeCallbackScope.php#L120-L147)
and [`preprocessScope()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/NodeCallbackScope.php#L254-L269).
Identifier calls keep the existing asking-position compatibility check. When a historical
expression needs pricing there, its indexed CST runs only in the isolated pricing context.
Published hooks, live artifacts and live diagnostics remain unchanged.

The public historical fixture checks all 15 PHPStan observations: earlier receivers,
derived arrays and their variable dependencies under two names, followed by an identifier call
after a later write. Its current receiver differs from its earlier receiver under one predicate.
The identifier question instead sees the later value in both the variable and the derived array.
From `crates/pun-analyse/tests/fixtures/call-scope-observations`, regenerate the complete capture with
`php capture-historical.php /absolute/path/to/phpstan-2.3.1.phar historical.php --dependencies --function-events`.

### Call results separate raw returns from value reads

`artifacts/expression_result.rs` ports PHPStan 2.3.1's
[`ExpressionResult` read contract](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExpressionResult.php#L351-L556).
The ordinary artifact map contains effective full values. A companion record retains the own
raw return, normal-resolution versus eager provenance, pre-evaluation holders, expression
overrides, and independent native returns. Normal call resolution publishes raw returns through
`set_resolved_expression_type`, including dynamic return providers. Syntax determines projection:
named function, method, nullsafe method, and static calls project direct `void` union alternatives to `null`.
Callable-value function syntax and first-class callable creation do not project.
`TUnion::clone_with_types` preserves metadata and does not visit nested array or callable types.

The effective read order is the cached answer, an expression override, an eager answer, a
definite pre-evaluation holder, and finally the projected own return. A holder does not skip
evaluation. Native answers never use the full type as a fallback and never project `void`.
The keep-void read uses the own raw return when PHPStan's `isVoid()` is yes or maybe, including
unconstrained mixed and template bounds. Otherwise, keep-void returns the effective value.
This is `ExpressionResult::getKeepVoidType`, not Scope's separate contains-null-gated wrapper.

`AnalysisArtifacts::get_expression_result` returns an owned `ExpressionResult` snapshot.
`set_expression_result` restores that snapshot without pricing the expression again or treating
the effective value as a new eager return. The snapshot includes raw and effective full types,
raw and effective native availability, projection eligibility, holders, and resolution and
override provenance. `ProviderContext` and `HookContext` expose the snapshot, raw, and keep-void
reads. Reinstalling a snapshot retains supplied native information even when the destination
had no native lane, including through detached nested checkpoints. It never creates a native
answer from a full type. Existing expression-type getters remain full value reads.

Foreign-position reads follow
[`getTypeOnScope`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExpressionResult.php#L651-L674)
and
[`atAskPosition`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExpressionResult.php#L807-L840).
Callers supply the asking scope's authoritative holder and freshly resolved expression override.
`get_type_on_scope` projects the holder or own fallback, even for an eager fallback, after the
override has declined. Its native counterpart does not project. `at_ask_position` makes a
scope-owned full/native pair eager. It drops the original position's holder and cached override,
then applies the supplied asking-position overrides. A missing native answer stays missing.

The companion record uses the existing nested expression checkpoints for rollback, merge, and
mutable-hook snapshots. Function artifact transfer retains the record alongside the full map.
Native-only changes do not affect full-lane convergence. A new call evaluation clears the prior
span's raw return, holders, overrides, native result, and call-termination observation.

The public Analyzer, hook, and provider tests compare against fresh, complete captures under
`tests/expression-result`. `capture.php` emits the value/raw/keep-void/native matrix, writes
factory controls to `controls.tsv`, and emits all level-0 diagnostics to stderr. The repeated
`$sink->read()?->foo([$sink->read()])` control installs the nullsafe ensure through a semantic
hook at the argument boundary. Both method evaluations still occur. This tests holder precedence,
not the separately owned nullsafe ensure implementation.

Observation storage must carry `Option<ExpressionResult>` and restore it with
`set_expression_result`, not clone the value map and call `set_expression_type`. Consumers must
retain their distinction between an evaluated expression without a type and an unevaluated one.
Checker void-use diagnostics must read keep-void results. Neither consumer integration is part
of this storage and producer patch.

Match construction is another keep-void consumer. PHPStan's
[`MatchHandler` arm union](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/MatchHandler.php#L557-L569)
uses each arm's `getKeepVoidType()`. The match expression itself cannot project `void`.
`match.php` and its complete captures distinguish the all-void match's ordinary `void` type
from each named call arm's ordinary `null`, raw `void`, and keep-void `void` types.
The match handler and Checker integration remain separate work. The broader comment near the
upstream arm union does not replace `ExpressionResult::projectsVoidToNull()`'s syntax predicate.

### Nullsafe calls restore shallow receiver devices

`context/non_nullability.rs` follows PHPStan 2.3.1's
[`NonNullabilityHelper::ensureShallowNonNullability` and `revertNonNullability`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/Helper/NonNullabilityHelper.php).
The nullsafe method handler evaluates the receiver once, then specifies its non-null scope view.
Method resolution consumes that view without replacing the receiver's stored expression type.
Nested devices retain the original receiver nullability for short-circuit decisions.

The device saves the immediate parent of an array offset. Reverting its specification updates
ancestor containers without discarding unrelated writes. Specification runs with alias and
conditional transfers detached. An assignment in the receiver spine does not alias its LHS.
Definitely null receivers restore the pre-call scope. Possibly null receivers join that scope
with the reverted call scope, as in
[`NullsafeMethodCallHandler::processExpr`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/NullsafeMethodCallHandler.php#L61-L148).
The expression's short-circuit null comes from the original receiver, not the temporary device.

`expression/call/method_call.rs` deliberately drops two upstream 1.61 additions in favour of this
device: the `merge_conditional_locals()` merge of assignments in a nullsafe call's arguments, and the
in-place non-null narrowing of the receiver's local while its arguments run. `analyze_method_call()`
takes upstream 1.61's new `operator_span` beside Pun's ensured `receiver`, and passes it to
`resolve_method_targets()` or, for an ensured receiver, `resolve_method_targets_after_receiver()`.

The nullsafe join drops fetch holders present on only one incoming edge, after it derives
conditional holders. This follows `ScopeOps::finishMerge` without changing ordinary property
memoization. This matters when a receiver assignment occurs only on the call edge.

The three `nullsafe-scope-*.php` public fixtures retain 57 PHPStan type observations and all
seven public diagnostics. The inference tests also compare observation-enabled and disabled
artifacts, diagnostics and published hooks, including the receiver function's single evaluation.
Regenerate each capture from its fixture directory with
`php capture.php /absolute/path/to/phpstan-2.3.1.phar nullsafe-scopes.php --function-events`,
substituting `nullsafe-scope-edges.php` or `nullsafe-scope-results.php` for the other captures.

This is the live scope prerequisite. Nullsafe call observation registration, historical selector
indexing and stored-consumption pricing remain separate work. These tests do not claim that the
unfinished nullsafe observation matrix passes or replace any of its frozen expectations.

## Derived assignment conditions

`expression/assignment/mod.rs` preserves existing conditional holders before a direct
variable assignment evaluates its RHS. `context/variable_scope.rs` derives the assigned
variable's type under each definite RHS-variable consequence and its guard, then installs
the new holders after ordinary target invalidation. This ports PHPStan 2.3.1's
[`AssignHandler::processDerivedConditionalExpressionsAfterAssign`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/AssignHandler.php#L2323-L2390),
including distinct reads in source order, the 16-evaluation limit, self-read exclusion,
and rejection of conditions on the overwritten target.

Pricing uses copied artifacts and detached control-flow sinks. It suppresses observer
events and diagnostics while retaining semantic return providers. Observation-enabled
analysis also forks the observation state, so argument settling cannot replace live
retained results. The ordinary assignment and its expression type remain unchanged.

Mago does not return PHPStan's general `ImpurePoint` list. This patch consequently prices
only RHS operations whose purity it can establish. Unknown calls, methods, property
accesses, superglobal reads, and effectful constructs do not produce derived holders.
Explicitly pure functions, local references, and local writes remain eligible. Conditional holders
retain Mago's existing single-guard representation. General impurity tracking and compound
condition holders are separate boundaries, not inferred by this patch.

String concatenation, casts, and interpolation also need PHPStan's
`ImplicitToStringCallHelper` guard: an object's `__toString()` can add an impure point
without an explicit method call in the RHS. These operations are eligible only when
their live operand types establish scalar or null inputs. Missing types, object inputs,
and unresolved template inputs do not imply purity.

The complete PHPStan records and capture script in
`crates/pun-analyse/tests/fixtures/assignment-derived-conditions/` cover array key/value
correlations, reversed associations, overwritten guards and targets, self-dependency,
undefined reads, pure and impure calls, local writes, the evaluation limit, and named
unpacks at levels 0, 4, and 5. The public regression uses `pun_analyse::run` without
identifier filtering. Literal arrays with multiple possible keys retain their existing
live producer behavior; singleton-key pricing supplies the derived consequences.

Combining partial closed-array consequences uses the separate definite constant-array
intersection port in `mago-codex`. The strict matrix also exercises the independent
`isset.variable` diagnostic consumer at levels 4 and 5. Assignment pricing does not
emit that diagnostic or replace the consumer's incoming-operand observation.

## Transporting call results and combining match arms

Observation storage now snapshots and restores `ExpressionResult`, preserving raw/value/native
answers and call-return provenance during compatible child consumption. An evaluated expression
without a result remains distinct from an expression not evaluated yet. Synthetic selector state
uses an eager non-call result without inventing a native answer.

Match construction reads arm keep-void results. Shared unions preserve void rather than
performing source-call projection, retaining both all-void and mixed void/non-void arms.
The public `call_scope_observations` result-transport regression compares fresh PHPStan captures
while forcing filtered parent-array repricing. Its semantic hook checks the consumed children's
raw/value/keep-void answers and native availability before and after repricing. The fixture also
distinguishes raw invocation-target unions from eligible call values and tests ordinary ternary,
coalescing and stored-variable void values.

Pun's Checker retains keep-void answers separately from ordinary value types. Call and match
consumers consult them only when the effective value contains explicit null, matching
`MutatingScope::getKeepVoidType()`. Ordinary argument conversion still reads value types.

## Constant dynamic method diagnostic scopes

Pun's `CallMethodsRule` consumer now checks each constant dynamic method name in its owned filtered
operand scope. Requests include positional and zero-argument dynamic calls, not just named or unpacked
calls. Receiver conversion, acceptor selection, unpack expansion, template inference, argument types,
and reference-return checks use the selected scope without recovery from the global type map.

The reference is `CallMethodsRule::processNode()` at PHPStan revision
`cb3b7e99489b2e3789ee2eec10501cb7a72580ea`. Literal identifier calls keep their existing path.
The logical call span still selects the independently retained keep-void result. Diagnostic locations
use the selector or argument span. A mixed void and non-void result does not become void merely because
one selected method declares void.

The public `dynamic_methods` regression compares complete diagnostics from the pinned PHPStan PHAR,
including correlated receivers and arguments, union vetoes, template selector bounds, void results,
and independent configuration switches. This consumer change does not add missing nullsafe observations.

## Integer-to-string precision

String casts use Codex's port of PHPStan 2.3.1 `IntegerType::toString()` and
`IntegerRangeType::toString()`, preserving decimal-integer strings rather than widening
them to general numeric strings. A single integer operand retains the source function's
inclusive finite expansion limit without a second, lower string-combination threshold.

The partial native lane uses the same pure conversion only for its own known integer
operand. It does not consult PHPDoc refinements or the full expression artifacts, and
unsupported native unions remain unavailable. The public `decimal_string_producers`
regression checks both native modes and the original full-result artifacts.

## Assignment preparation and cached property operands

`expression/assignment/mod.rs` registers each target's preparation position before the RHS.
A write-only variable has an entry position but no completed read. Array targets read the root and
dimensions once, inside out, and compose each offset's pre-write answer from those results.
Missing offsets retain their read error, not the writer's promotion into a new container.
An append target has `never` as its prepared read. Property targets compose their read from the
completed receiver and selector without installing a new property holder.

The reference is
[`AssignHandler::prepareTarget`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/AssignHandler.php#L623-L982).
Preparation diagnostics from the composed fetch are discarded. The existing write resolver still
validates the assignment, while the operand walks keep their effects and diagnostics.
Literal string selectors use their evaluated bytes to select the same holder as a named fetch.
A dynamic selector with a constant-string type keeps its own expression identity.
The merge deliberately removes upstream 1.61's `analyze_assignment_target_indices()` pre-pass, which
evaluates an array target's indices before the RHS. Preparation already evaluates the root and each
dimension once before the RHS, as `AssignHandler::prepareTarget()` does, so the pre-pass would only
repeat that walk outside the preparation positions and the operand handoff below.

`observations.rs` collects successful operand completions and passes their `ExpressionResult`
values to the write in a lexical handoff. The handoff preserves raw, value, native, and call-return
metadata. An evaluated operand without a type remains absent when consumed. The handoff ends on
success or error and does not recover operands from the global expression map or an earlier scope.

`expression/access/property_access.rs` evaluates the receiver and selector even when the property
has a memoized value, following
[`PropertyFetchHandler::processExpr`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/PropertyFetchHandler.php#L62-L72).
Editor reference gathering does not replace these evaluations.

The public `call_scope_observations` controls use the frozen `prepared-positions` and
`prepared-effects` captures. Both captures come from `capture.php` with `--dependencies` and
`--function-events`. They cover pre-write positions, cached receivers, and single operand evaluation.
The controls compare observation-enabled and disabled effects, diagnostics, and result metadata in
both native modes. Public semantic-hook controls also check that target errors precede RHS effects.
These changes do not fix multiple-target invocation replay or change nullsafe call logic.

## Conditional formal holders and reference-capture feedback

Function entry follows PHPStan 2.3.1's `MutatingScope::enterFunctionLike()` at
`cb3b7e99489b2e3789ee2eec10501cb7a72580ea`. It indexes every effective formal type before
preparing top-level conditional-parameter relationships. Positive guards intersect the referenced
formal with the target. Negative guards subtract the target. Negated conditionals swap consequences.
Relationships enter the existing conditional-holder store after parameter writes and before use.
Ordinary parameter unions and independent native parameter types retain their existing storage.

Closures retain a relationship only when both its guard and consequence are captured. Arrows inherit
relationships, with parameter writes and static `$this` invalidating shadows. Reference capture does
not widen an unchanged holder. Existing convergence still generalizes changing captures, following
`MutatingScope::processClosureScope()`. Feedback writes the selected full holder into an available
parent native scope, without copying a deferred body's narrower or unavailable native scope.

The public `parameter_conditions` and `capture_feedback` targets compare pinned PHPStan diagnostics
and full/native readings. This patch does not implement the complete local/escaped reference-invocation
machinery or the independent variable-value liveness producer for unused-capture diagnostics.

## Nullsafe call-return provenance retains declared null

Nullsafe return assembly distinguishes explicit null in a target's return type from null introduced
by a nullable receiver. The check includes generic-parameter constraints. `NULLSAFE_NULL` applies
only when every target lacks declared null, preserving raw `void|null` without treating its null
as exclusively short-circuit provenance. Ordinary call-value projection remains separate.
The public `nullsafe_call_provenance` target checks raw/value metadata in both native and observer modes.

## Original receiver types for nullsafe method diagnostics

`NullSafeMethodCall::analyze()` retains the processed receiver's full type separately from the ensured
operand consumed by the plain twin. Active enclosing non-nullability devices supply their original
types, following PHPStan 2.3.1's `NullsafeMethodCallHandler` and `NullsafeMethodCallExpressionNode`.
The per-call artifact is cleared before hooks and replaced by each real receiver evaluation. Selected
scope pricing clones artifacts, so its derived receiver answers cannot overwrite the real walk.

Upstream 1.61 added its own redundant-nullsafe report for method calls in `resolver/method.rs`.
`resolve_method_targets_after_receiver()` judges it on this artifact
(`AnalysisArtifacts::nullsafe_method_receiver_types`), falling back to the receiver's expression type,
not on the non-null device the twin resolves on.
Pun's `NullsafeMethodCallRule` consumes this artifact rather than the ensured operand. Nested calls on
the same nullable receiver remain nullable; independent non-null receivers and assignment expressions
still report redundant nullsafe access. The dynamic-method complete-record fixture covers these
distinctions. Native nullsafe receiver transfer remains outside the partial native lane; this patch
does not fabricate native answers or change the rule's existing bounded native-return lookup.

## Coalesce offset holders

`expression/binary/null_coalesce.rs` separates printed-expression holders from evaluated keys used
to refine parent arrays. String and array receivers keep distinct holders for `['0']` and `[0]`.
Variable, signed, postfix, boolean, null, and nested indexes retain their expression identities.
The producer does not publish absent-read placeholders as existing nullable fallback holders.
Required offsets retain counterfactual nullable holders, using the already-evaluated parent.
Synthetic array `??=` retains the written target holder while assignment commits its parent shape.

The references are PHPStan 2.3.1's `ScopeOps::nodeKey()`, `ArrayOffsetNormalizingVisitor`,
`MutatingScope::specifyExpressionTypeInPlace()`, `DefaultNarrowingHelper`, `CoalesceHandler`, and
`AssignOpHandler`, at source revision `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`.
The public `refined_isset_keys` regression compares complete diagnostics and live holder certainty
with pinned captures. Both native modes retain identical full artifacts. Postfix indexes run once.

Prepared `??=` targets retain failed-read ErrorType. Coalesce checks the evaluated array and key
separately: a missing sealed-array entry or list position selects the RHS, including a missing ancestor.
Optional entries, open arrays, and required error-valued entries do not prove absence. The read artifact
is unchanged, and the index is not evaluated again. This follows
[`IssetabilityDescriptor::resolve()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/IssetabilityDescriptor.php#L108-L127),
[`IssetabilityResolution::isSet()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/IssetabilityResolution.php#L68-L90),
and [`CoalesceCompositionHelper::composeType()`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/Helper/CoalesceCompositionHelper.php#L98-L139).
[`AssignOpHandler`](https://github.com/phpstan/phpstan-src/blob/cb3b7e99489b2e3789ee2eec10501cb7a72580ea/src/Analyser/ExprHandler/AssignOpHandler.php#L243-L272)
writes that composed value rather than the failed target read. The `prepared.php` regression captures
complete PHPStan records, prepared input errors, required error-valued holders, and a postfix index.

## Possibly absent variable reads

Direct-variable diagnostics consume the holder's possibly-undefined flag without requiring a second
legacy name set. Cast redundancy checks retain that uncertainty instead of treating a present-value
type as proof that the read exists. Neither change widens or replaces the value type.

The references are PHPStan 2.3.1's `DefinedVariableRule::processNode()` and `ForeachHandler`, at
source revision `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`. The existing empty/nonempty foreach
unit controls retain their assertions. Fresh oracle captures report exactly three possibly-undefined
variables for the possibly empty array and none for the nonempty array.

## Prepared property targets are not plain reads

Property-target preparation retains its composed pre-write type and the receiver and selector reads.
A direct assignment does not publish the composed property's read reference. Compound assignments
retain that reference because they consume the previous value.

This follows PHPStan 2.3.1's `AssignHandler::prepareTarget()` and `doPrepareTarget()` property branch,
which park a read result for type queries but mark the raw direct target as an assignment. The unchanged
intersection-template unit and an asymmetric direct/compound property control verify the distinction.

## Failed assignments and invalid interface calls retain their types

An ErrorType assignment does not emit `MixedAssignment`. It retains the failed value and its primary
offset diagnostic. Genuine mixed assignments retain their warning. The static-property units no
longer expect `NoValue` after a failed or inaccessible read, matching the pinned PHPStan captures.

Direct static interface calls retain the resolved method reflection after their primary abstract-call
diagnostic. Declared integer and void results remain available to ordinary result consumers, and unknown
methods remain ErrorType. Pun's frontend continues parameter checks after the abstract-call error.

The references are PHPStan 2.3.1's `AssignHandler`, `StaticPropertyFetchHandler`,
`AccessStaticPropertiesCheck`, and `StaticMethodCallCheck`, at source revision
`cb3b7e99489b2e3789ee2eec10501cb7a72580ea`. The `assignment_error_values` and `interface_static`
public targets retain independent type and complete diagnostic controls.

## Semantic closure capture value flow

`variable_flow` ports the `VariableFlowBuilder`, `VariableLivenessResolver`, and `VariableWritesNode`
contracts from the same pinned PHPStan source. Successful expression and statement evaluations publish
immutable fragments. Backward liveness distinguishes reading an imported value from overwriting it.
By-reference captures retain aliases rather than importing a value write. Matched catch edges use the
analyser's typed throw routing. Speculative callback gathers publish no flow fragments.

`Settings::track_variable_flow` defaults to false. Pun's unused-capture consumer requests the producer
and receives completed closure-body results through `AnalysisArtifacts::variable_writes`. It does not
use lexical reads when a semantic result is absent. The constructor consumer retains its existing walk.

The public `closure_capture_writes` target compares complete diagnostic records and independently
captured write identities, dependencies, reads, and uses in both native-type modes. Its semantic-hook
control verifies that a skipped operand does not become a fabricated read.

## Implicit never is not a diagnostic or an exit edge

`ClosureGetCurrentDynamicReturnTypeExtension` returns implicit never outside an anonymous function.
The provider retains that type without Mago's additional invalid-static-call diagnostic. Assigning a
never-valued expression does not add `ImpossibleAssignment`. Intrinsic call termination remains a
separate result of the resolved declaration, not a consequence of the provider-selected value type.

The existing closure units use fresh pinned PHPStan expectations. The extended `never_identity`
producer fixture records global, function, and method getCurrent calls, subsequent dynamic-call
ErrorType results, and continuing statement markers. Its capture script preserves the earlier records.

## Invocation operands have one physical evaluation

`EvaluatedArguments` separates the physical argument walk from each target's binding, validation,
template inference and return provider. Statically named calls combine parameter acceptors, including
reference, variadic and closure-this contracts. OUT writeback uses that single acceptor. Dynamic names
retain independent beforeScope type queries without publishing another live evaluation. Invalid dynamic
calls retain ErrorType, and implicit-never callees do not add an invalid-callable diagnostic.

Closure binding carries the runtime full and native `$this` unions independently of the class used for
member access. The existing capture-reference hook runs only after real operand analysis, never on a
cached argument. The `single_call_arguments` target checks asymmetric effects, beforeScope returns,
semantic providers, OUT writes and bound closure types with observations and native tracking on and off.

These contracts port PHPStan 2.3.1's `ArgumentsHandler`,
`ParametersAcceptorSelector::combineAcceptors`, `MethodCallReturnTypeHelper` and `FuncCallHandler`,
at source revision `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`.

## Mixed addition preserves benevolent result acceptance

`InitializerExprTypeResolver::getPlusType` returns a benevolent float, integer and general-array union
for mixed operands, including ErrorType. It omits the array only when both operands exclude every array.
Both operands still evaluate before this inference, and implicit-never propagation remains unchanged.

Both existing ignore-issue flags carry benevolence. The native return consumer follows
`BenevolentUnionType::isAcceptedBy`: any accepted member is sufficient. Unmarked strict unions still
require every member, and a disjoint declared return still fails. No global containment rule changes.
The `mixed_addition` target retains independently captured type and complete diagnostic controls.
The public Analyzer regression in `phpdoc_unions` independently checks int, float, string and bool
acceptance against real PHPStan Type API results in both native-tracking modes.

## Scope-aware callable acceptors and nested reference writes

Dynamic function calls use the codebase-aware callable-possibility query. Mixed and bare object
values retain a trivial mixed acceptor; definitely noncallable values retain ErrorType. Negative
callable assertions enter the existing mixed-exclusion store, so a later invocation does not recover
the possibility that the guard excluded.

Array and string method aliases use lexical visibility when selecting their return acceptor.
An inaccessible method contributes mixed rather than leaking its private or protected signature.
Forwarding through `call_user_func` and `call_user_func_array` uses that same acceptor. Accessible
aliases, existing closures and invokable objects retain their signatures. The references are
PHPStan 2.3.1's `FuncCallHandler`, `MixedType`, `ConstantArrayType` and `ConstantStringType` at
`cb3b7e99489b2e3789ee2eec10501cb7a72580ea`. The `callable_visibility` target compares complete
diagnostics and independent raw producer results against the pinned capture.

Input-reference writeback checks existence on the variable root of a derived offset. A composed
offset need not have a standalone certainty holder. The existing post-argument scope still owns
existence, and existing OUT assignment updates the offset and invalidates its parent without
replaying the key. The `nested_reference_writes` target retains the complete original bug-3387
fixture and asymmetric value, native-availability, event and selected-scope controls.

## First-class method callable fallback values

`MethodCallableNodeHandler` returns a bare `Closure` when a method name is dynamic or its reflection
is unavailable. Dynamic selectors do not enter `MethodCallableRule`'s ordinary name validation or
signature reflection. The receiver and selector still evaluate once, in that order. Named lookups
retain their primary method-access diagnostics, but their fallback value is not never.

`failed_method_callables` compares raw producer, post-write and continuation values with pinned
PHPStan 2.3.1 observations, and complete diagnostics across default and bleeding-edge configurations.
Observer and native-tracking controls preserve operand order and artifacts. Ordinary dynamic calls,
property selectors and non-first-class partial applications retain their independent behavior.

## Failed constants and instantiations retain value results

`ClassConstFetchHandler` returns genuine mixed for non-Identifier names, independently of selector
diagnostics. Unresolved named constant fetches retain ErrorType. Valid receiver-union alternatives
survive invalid alternatives. Resolver diagnostics, references and operand evaluation remain active.
In `expression/access/class_constant_access.rs` these values replace upstream's `never` for an invalid
path and feed upstream 1.61's memoized class-constant holders: a narrowed holder in `locals` answers
the read, and a conditional read stores its value there. The ErrorType path returns before that
memoization, so a failed fetch never becomes a holder.
`failed_class_constants` captures producer values, written holders, continuation and complete diagnostics
from PHPStan 2.3.1, including a genuinely terminating selector and fatal analysis-error propagation.

Named interface, trait, enum, abstract and unknown-class instantiations retain named object values.
Constructor arguments, references, OUT writes and return providers still execute. Invalid expression
targets retain ErrorType. Explicit-never constructor returns and dynamic-target asymmetry remain separate.
Out-of-class `self`, `static` and `parent` follow their distinct value paths. Missing-parent constructions
retain a nameless `NonexistentParent` leaf rather than a named object. `failed_instantiation` retains
independent raw/new, post-write and continuation controls without fabricating frontend types.

## Prepared compound reads survive writes

`AssignOpHandler` stores the completed target read separately from its subsequent write. After applyWrite,
the analyzer restores prepared ExpressionResult artifacts, including raw/native answers and genuine
unavailability, without replaying operands or semantic hooks. Written scope holders retain their new values.
Constant-array slot projection removes optionality from the value lookup while retaining it in the absence
flag. Genuine nullable values are unchanged. The private projection never replaces the written receiver.

`compound_assignment_reads` compares complete implemented-rule diagnostics and actual prepared reads with
the pinned PHPStan capture. The frozen capture also retains unported offset-rule diagnostics. Native and
observer controls check once-only key and RHS evaluation, unavailable values and independent written holders.

## Constant foreach entries produce conditional holders

`ForeachHandler` relates each constant key to its entry's value when the loop has direct key/value
variables, one constant-array alternative and no foreach doccomment. The same guard narrows the dynamic
offset of a direct iterable variable. These holders do not depend on the separate array write-back path:
by-reference targets and literal iterables retain their value correlations. Constant-list keys retain
their literal domain rather than an unknown integer tail.

`foreach_conditional_holders` compares complete Bug13054 diagnostics at levels 0 and 5, independent
generic unions, overwritten selectors and reference controls against PHPStan 2.3.1. Ordinary observations
match in both native modes; the partial native API still leaves foreach values unavailable.

## Nonexistent-parent values and class strings

PHPStan 2.3.1's `NonexistentParentClassType` is an object with no class names, member capabilities,
or generic-object containment. Instantiation produces that leaf for both missing class scope and an
unresolved inherited parent. Ordinary unknown class names and native named-parent hints stay named.
Copies, joins, array elements, and complete external-worker snapshots preserve the distinct leaf.

Integer, float, string, array and unary numeric conversions return ErrorType. Boolean conversion
retains object truthiness. Failed instance members and offsets return ErrorType; clone intersects
with generic object and returns implicit never. Failed static method and property reads keep mixed
full-type results. Foreach retains ErrorType keys and values for a lone sentinel, but preserves valid
array alternatives when the sentinel appears in a union. Operand writes and continuation still run.

`get_class` projects object arguments to their class-string types, keeping a nonspecific class-string
for the sentinel. Its `::class` projection is `TClassLikeString::LiteralAny`: an unnamed
`class-string&literal-string`, not the literal string `parent` or a bound generic class-string.
The provider leaves unsupported non-object and no-argument calls to existing inference.

Protocol 2.3 adds object tag 7 and class-string variant 5 without reusing existing tags. Both header
readers reject older minor versions before decoding. Pun's 2.3 also carries upstream 1.61's own MANA 2.1
(throw-type provider registrations) and MANA 2.2 (constant fallbacks), so Pun's minor numbers differ
from upstream's; upstream 1.61 itself is at 2.2. The real PHP worker round-trip control checks
the sentinel, its literal class string, an object/sentinel union, and a valid inherited-parent object.
The public fixture's observations and complete level-0, level-5 and level-9 diagnostics come from the
hash-pinned PHPStan capture under `tests/fixtures/failed-instantiation/`.

## Unresolved syntactic parent class constants

`InitializerExprTypeResolver::getClassConstFetchTypeByReflection` returns `ClassStringType` for
unresolved syntactic `parent::class`, including outside class scope. The reference is PHPStan 2.3.1,
source revision `cb3b7e99489b2e3789ee2eec10501cb7a72580ea`, lines 2687–2691.
The constant resolver retains that value after class-name resolution reports the invalid parent.
Upstream 1.61's memoized class-constant holders in `expression/access/class_constant_access.rs`
skip `::class` fetches, so this value is returned but never stored as a holder.
Ordinary missing constants still return ErrorType. Dynamic constant names still return mixed,
and a dynamic `NonexistentParent` holder still projects to `class-string&literal-string`.

`failed_class_constants` retains the original seven-record public boundary input and expectations.
Its additional hash-pinned fixture checks complete diagnostics at levels 0, 8, and 10, raw values,
assigned holders, continuation, and once-only receiver and selector assignments in both native modes.
The controls include outside-class and parentless access, uppercase keywords, dynamic selectors,
valid parents, inherited constants, and ordinary missing constants. Class-name validation, native
inference, and expression evaluation order stay unchanged.
The separate missing literal-string marker on bounded dynamic `class-string<T>` results remains
outside this syntactic-parent correction.

## Actual finally entries and abrupt-exit transfer

`TryCatchHandler::processStmt` in PHPStan 2.3.1 joins the actual branch ends, non-throw exits,
surviving throw points, and catch throw points before analyzing `finally`. The analyzer now records
those scopes on the live try body instead of combining synthetic pre-try and post-try locals.
Unmatched catches add no continuing edge. A try with no continuation retains its actual entry
scope for PHPStan's final-scope fallback.

`FinallyScope` records return, terminating-expression, break, and continue scopes. Break targets
inside the try do not leave through its finally. Nested finally blocks transfer their changed
holders to pending exits. `VariableScope::apply_finally` follows
`MutatingScope::processFinallyScopeVariableTypeHolders`: equal holders keep the incoming value,
while changed or new holders replace it. Loop and switch exit summaries are rebuilt from their
retained scopes. The do-loop projection uses actual finally-adjusted exits, not stale mutation
unions. Virtual property holders retain their existing throw observations and finally transfer.

The public `finally_entry_observation` target compares all 33 captured values in both native
tracking modes and complete level-0 diagnostics. Its fixtures include matching and impossible
catches, conditional returns, return-operand assignments, nested finally, equal holders, new
locals, terminating calls, switch breaks and continues, and mixed normal and abrupt loop exits.
The partial native-expression API remains unavailable after an unsupported try transfer.

The fixtures also capture Rector 2.6.1 with PHPStan 2.2.7 independently. That pinned version does
not apply finally changes to pending exits, unlike PHPStan 2.3.1. Eight marked records therefore
differ: nested return, loop break and continue, mixed breaks, foreach continue, switch break and
continue, and a possibly empty foreach. Their complete original values remain in the fixture
captures. This ordinary analyzer correction follows PHPStan 2.3.1. It does not activate a lint
producer or rule mapping.

## Isolated unmatched-catch observations

The default-off `analyze_dead_code` setting also walks unmatched catch bodies. Rector 2.6.1's
`PHPStanNodeScopeResolver` decorates each such catch from the pre-try scope with its exception
variable bound, even though PHPStan 2.2.7 adds no reachable catch edge. The analyzer performs
that real body walk with detached block and finally state, private artifacts, and recorded
diagnostics. Only expression types and expression results reach the caller. Context mutations,
diagnostics, variable flow, inferred returns and yields, and throw points remain isolated.

`unmatched_catch_observation` retains the unchanged 30-record Rector capture, both standalone
PHPStan captures, and their capture scripts. Every Rector value matches with native tracking
enabled and disabled, with and without PHPDoc. The controls distinguish pre-try from post-try
values, matching from nonmatching nested catches, sibling catches, repeated termination,
assignment-sensitive dead tails, live and isolated finally blocks, void, and native from PHPDoc
types. The original nested-finally `5` and live outer-finally `8` expectations are unchanged.
The default-mode 13 observations and complete level-0 diagnostics remain unchanged. Public
statement hooks also verify that isolated return and yield inference does not escape.

This patch does not enable the setting in a lint producer or activate a rule. The existing
partial native-expression API still returns unavailable after unsupported try transfer. The
separate PHPStan 2.2.7 versus 2.3.1 pending-exit differences above remain a version boundary,
not permission to synthesize types or claim general Rector finally parity.

## Repeated method specifications from assertions

PHPStan remembers a zero-argument method expression unless its method has known side effects.
Possible impurity alone does not prevent a specification. An impure invocation invalidates the
affected receiver or object arguments, not every remembered method expression.
`method_has_side_effects` now supplies the existing declared-effect decision to invocation
invalidation and method-result reconciliation. Static effects prevent result specifications
and invalidate dependent method expressions. PHPStan 2.3.1's `keepPropertyFetches` argument
preserves instance property observations for static calls, unlike PHPStan 2.2.7. This patch
retains the existing 2.3.1 property behavior. Unconditional assertions register method-expression
keys, as conditional assertions already do.

Strict equality specifies both operands. The typed-value assertion producer now retains both
specifications when both operands have a single non-mixed atomic type. This matters when an
assertion makes a parameter a string, then compares it with an integer-returning method.
Refining only the parameter leaves the repeated method expression at `int`. Refining both
operands lets the existing reconciler derive `never`. No rule supplies that value.

The pinned lint reference is Rector 2.6.1 with PHPStan 2.2.7:

- `TypeSpecifier::specifyTypesFromAsserts` recursively specifies a Boolean assertion argument.
- `TypeSpecifier::createForExpr` rejects known side effects, but retains possibly impure calls
  with the default `rememberPossiblyImpureFunctionValues` setting.
- `ExprHandler\MethodCallHandler::processExpr` invalidates a receiver for known side effects.
- `ScopeOps::invalidateExpressionEntries` removes observations dependent on that receiver.
- `ExprHandler\Helper\EqualityTypeSpecifyingHelper::specifyTypesForIdentical` specifies both
  operands, including both operands of an impossible comparison.

`repeated_assertion_expressions` compares every marked full-type observation with an original-AST
Rector capture: 31 records, including four dead-tail records. Its default-analysis control uses
a separate 27-record PHPStan 2.3.1 capture. Both native settings retain the same full types and
once-only visits. Method-call native observations remain
unavailable in the partial native lane. The captures retain PHPStan's native types separately.
The bootstrap selects the harness's PHPUnit 13.2.6 declarations before Rector loads its reduced
fallback TestCase. `runtime-phpunit-environment.json` records the selected sources and assertion
metadata. Assertion PHPDoc and `fail(): never` remain intact.

The static-mutation control distinguishes method-call invalidation from preserved instance
property fetches. `receiver_invalidation` retains the separate 2.3.1 property expectations.
The live `repeated_assertion_refinement` lint regression checks the complete output of
`MergeWithCallableAndWillReturnRector`, including its absent callback return declaration.
The existing lint Facts settings, analyser defaults, native producer, and rule mappings do not change.
Expressions with method arguments remain outside this memoization path.
Property-correlated receiver narrowing is also unresolved: a separate probe still produces
`int|string` for a call where PHPStan selects the `int`-returning class. This patch does not
substitute PHPStan's native type or activate lint dead-tail analysis to cover that difference.

Remembered method specifications also belong to control-flow scopes. Cached Boolean operands
restore those specifications with their variable state. Boolean and loop joins retain only
specifications common to both incoming edges, including their assertion clauses. Loop convergence
compares this state, and loop bodies receive the actual truthy operand scope after reconciliation.
Otherwise, a join can restore a specification that an impure call already invalidated.
These transfers follow PHPStan 2.3.1's `BooleanAndHandler::processExpr`,
`BooleanOrHandler::processExpr`, and `WhileHandler::processStmt`.

`method_specification_edges` compares eleven complete PHPStan records through the public Project
API. Its controls distinguish mutation inside Boolean operands and loop bodies from
stable repeated calls and mutations of unrelated receivers. The original scanner regressions
retain their exported expectations.

Pun's prelude projects canonical builtin `Function.side_effects` into the declaration's optional
`reflected_side_effects`. Invocation invalidation consumes Yes, No and Maybe independently of
source PHPDoc purity. Absent reflected metadata leaves Mago's existing source policy unchanged.
PHPStan's `NativeMethodReflection::hasSideEffects()` and `resources/functionMetadata.php`
supply the contract, including the known effect of `SplDoublyLinkedList::shift()`.
`builtin_method_effects` compares eleven complete PHPStan records, preserves possibly impure
user-method specifications, and checks that reflection metadata does not replace source PHPDoc.
Both original scanner cases and the queue case retain their existing expectations.
This patch does not repair the separate `int` versus `int<0, max>` builtin return-range difference.

The fixtures are under `crates/pun-analyse/tests/fixtures/repeated-assertion-expressions`.
`OUTPUT` selects an existing empty output directory. `RECTOR` selects the pinned installation,
and `PHPSTAN_PHAR` selects PHPStan 2.3.1. From the repository root, these commands recapture the scopes:

```sh
	: > "$OUTPUT/rector-types.jsonl"
	REPEATED_ASSERTION_CAPTURE="$OUTPUT/rector-types.jsonl" \
	REPEATED_ASSERTION_ENVIRONMENT="$OUTPUT/runtime-phpunit-environment.json" \
	REPEATED_ASSERTION_CACHE="$OUTPUT/rector-cache" \
	php "$RECTOR/vendor/bin/rector" process --clear-cache --no-progress-bar --output-format=json \
		--config crates/pun-analyse/tests/fixtures/repeated-assertion-expressions/rector.php \
		crates/pun-analyse/tests/fixtures/repeated-assertion-expressions/input.php
	php crates/pun-analyse/tests/fixtures/repeated-assertion-expressions/phpstan-capture.php \
		"$PHPSTAN_PHAR" > "$OUTPUT/phpstan-types.jsonl"
```

## Function, method and variable liveness

`variable_flow` completes a `VariableWritesNode` for every function, class-like method and
anonymous-class method, as well as for closures. By-reference and promoted parameters escape the body.
The resolver ports `compileOverwrites` markers, so a write reports whether another write replaces it
first. It also records the names read anywhere in the body.

The builder follows these PHPStan handlers:

- `BlockHandler`: a free `{ }` block stays optional. A control structure's braced body is its statement list.
- `NullsafeMethodCallHandler` and `NullsafePropertyFetchHandler`: the flow is the call or the receiver alone.
- `TernaryHandler`: the value-flow context is kept.
- `PreIncHandler` and `PreDecHandler`: a consumed value reads the variable after the write.
- `UnsetHandler::hasDestructionSideEffects()`: unsetting a value that may have a destructor reads it.
- `AssignHandler::hasArrayReference()`: assigning a literal with a by-reference item escapes the target.
- `writeSite()`: an undefined root (typed as an error) is not checked for an array or string type.

`TryCatchHandler`'s "previously removed throw points" is also ported. When no remaining throw point
matches, a catch of `Throwable` takes the try block's call throw points, including those an earlier catch
removed.

## Keyless yield keys

`src/expression/yield.rs` gives `yield $value` the inferred key type `int` instead of `int<0, max>`, as PHPStan's
`ClosureTypeResolver` does (`$yieldNode->key === null` gives `new IntegerType()`). A generator closure's inferred
type then prints `Generator<int, ...>` (InstantiationRuleTest::testBug3425).

## Declared closure parameters take a narrower callable parameter type

`statement/function_like/mod.rs` gives a closure or arrow function parameter with a declared type the parameter
type the called function's callable expects when that type is contained in the declared one (and not `mixed`). This
is the result of PHPStan 2.3.1's `MutatingScope::enterAnonymousFunctionWithoutReflection()`, which intersects every
parameter's type with the callable's (`intersectButNotNever()`): `fn (Builder $q) => ...` passed to
`callable(Builder<User>)` sees `Builder<User>`, `function (string $p)` passed to `callable(class-string<T>)` sees
`class-string<T>`.

## Declared closure return types and per-value callback pricing

`statement/function_like/mod.rs` combines a closure or arrow function's declared native return type with the type
its body infers, as PHPStan 2.3.1's `ClosureTypeResolver` does through `MutatingScope::intersectButNotNever()`: the
declared type when no inferred value can be part of it, otherwise their intersection, with the declared type's `null`
added unless the result is `never`. Mago kept the body's type alone, so `fn ($v): string => $v` over `1|2` returned
`1|2`, and `fn (int $v): int => $m` with a mixed `$m` returned `mixed`. Containment uses the comparator's assertion
mode, because `isSuperTypeOf()` does not accept an `int` as a `float` (`fn (): float => 1` returns `float`).
Generator closures keep their own path: PHPStan applies the native type only when the closure does not yield.
The inferred body type uses upstream 1.61's `has_bare_return`: a bare `return;` beside returned values adds
`null` to them. The merge does not take upstream 1.61's other changes to this block: its `fits_declared` check,
which keeps the inferred type only when it fits the declared return, is replaced by Pun's intersection, and its
`null` for a body that can end without returning is not added.

The declared `array` is compared as PHPStan's `ArrayType(mixed, mixed)`, which holds every array. Mago's native `array`
has `array-key` keys, so an array narrowed from a mixed value with a known offset (`array<mixed, mixed>` with
`hasOffsetValue('id', string)`) was not part of it, the intersection had no array either, and
`fn (mixed $v): ?array => is_array($v) && isset($v['id']) ? $v : null` always returned `null` (shipfastlabs/pun#503).
`crates/pun-analyse/tests/fixtures/coverage/closure-narrowed-array-returns` covers it against PHPStan 2.3.5.

`invocation/callback.rs` prices an inline closure or arrow function callback as
`ArrayMapFunctionReturnTypeExtension::resolveCallbackReturnType()` does: the closure is walked again inside the
callback gather with its parameters taking the supplied values, and its resulting return type answers. Other
callbacks are still priced as a call on their type. Mago's `ArrayMapProvider` is the only provider that requests
callback invocations; with this change `array_map(fn ($v): int => $v, [1, 2])` maps to `array{1, 2}`, not
`array{1|2, 1|2}`.

The declared-parameter narrowing above still keeps a declared type against a literal value, so
`array_map(fn (int $v) => $v + 1, [1, 2])` is `array{int, int}` where PHPStan has `array{2, 3}`.

`crates/pun-analyse/tests/fixtures/coverage/types4/closure-returns.php` holds PHPStan's dumped types for these cases,
and `closure_freshness` checks that an edited declaration reaches `array_map`'s result.

## Laravel-framework level max parity

These changes follow PHPStan 2.3.1 where laravel-framework at level max showed Mago's result differing.
`crates/pun-analyse/tests/fixtures/coverage/laravel-max` holds PHPStan's output for a reduced case of each.

- `statement/class_like/method.rs` analyses a trait method with the using class (`trait_context_class`) as its scope
  class, so `self`, `static` and `$this` are that class, as in NodeScopeResolver. `statement/function_like/mod.rs`
  `trait_context_parameter_type()` finds the trait through the scope's reference origin instead.
- `statement/loop/mod.rs` keeps a variable that only the loop body defines after the loop, possibly undefined and with
  the back edge's type, instead of removing it. The merge folds this into upstream 1.61's seeding of the next pass
  (`seeded_loop_variables`, `get_unseeded_variables()`): the variable is seeded with its body-end type joined with the
  continue edges' types, without upstream's plain-variable, condition-variable and reference filters. A variable the
  body assigns before reading it is still removed, as upstream does.
- `context/variable_scope.rs` keeps a remembered call's type (an id ending in `)`) after a branch join only when every
  live branch has it, as `MutatingScope::mergeWith()` keeps only `Yes`-certainty expressions.
  `expression/binary/null_coalesce.rs` also joins the isset-success scope's remembered calls after the right side.
- `assertion.rs` and `formula.rs`: `TypeSpecifier::create()` specifies both the variable and the assigned expression
  of an assignment argument (`is_string($a = $b)`, along a chain). The falsey side negates each variable's clauses on
  their own, so both sides are narrowed, not just one of them. An assigned expression that reads the variable itself
  (`$name = $name->value`) is left out.
- `reconciler/negated_assertion_reconciler.rs` removes a subclass from a class that lists no allowed subtypes as
  `ObjectType::subtract()` does: `ReflectionType` without `ReflectionUnionType` is `ReflectionType~ReflectionUnionType`,
  not the union of the other known children.
- `utils/expression/mod.rs` and `expression/call/mod.rs` remember a method call whose arguments are all literal strings
  or integers, as MethodCallHandler remembers calls with arguments: `$this->option('x')` keeps the narrowed type of an
  earlier `if ($this->option('x'))`. The arguments are hashed into the id (`$this->option#<hash>()`).
- `expression/binary/concat.rs` also types each inner concat node of a flattened chain, as PHPStan types every
  `Concat` node: in `$s.'@'.$m` the left operand `$s.'@'` has a type, so InvalidBinaryOperationRule sees
  `non-falsy-string` and `mixed`.
- `reconciler/simple_negated_assertion_reconciler.rs` `reconcile_falsy_or_empty()`: a falsey or `empty()` context
  intersects a mixed with `StaticTypeFactory::falsey()`, so `!$m` makes `$m` the finite union
  `0|0.0|''|'0'|array{}|false|null` (minus what the mixed already excludes), with its members in `falsey()`'s order.
  A template's mixed bound keeps Mago's falsy mixed.
- `reconciler/mod.rs` `adjust_array_offset()` and `simple_assertion_reconciler.rs` `reconcile_has_nonnull_entry_for_key()`:
  `MutatingScope::specifyExpressionType()` never specifies a `MixedType` holder of a narrowed offset. After
  `empty($m['a'])` or `isset($m['a'])` the holder stays mixed (only `null` is removed by `isset`), so later reads of
  other offsets are still checked. `get_value_for_key()` gives the narrowed offset of a mixed holder its own holder
  (`MixedType::getOffsetValueType()`), so the narrowed offset itself has an expression type.
- `invocation/template_inference.rs` `infer_templates_from_input_and_container_types()`: as
  `UnionType::inferTemplateTypes()`, an input member another (non-template) container member definitely accepts is
  absorbed by it and is not inferred for a naked template beside it: `TValue|Closure(): TValue` receiving
  `TDefault|Closure(): TDefault` infers `TValue = TDefault`, not `TDefault|Closure`.
- `resolver/method.rs` resolves an instance method on a template receiver (`TModel of Model`) with
  `StaticClassType::Generic(TModel)`, as `static_method.rs` already does for `TModel::method()`: the method's `static`
  and `$this` are the template, as PHPStan's TemplateObjectType gives them, not its bound (`$model->newQuery()` is
  `Builder<TModel>`). `invocation/template_result.rs` reads the bound's type arguments for such a receiver, and
  `invocation/resolver.rs` resolves `$this` to the template.
- `resolver/class_name.rs` `get_class_name_from_atomic()`: `class-string<T>` of an unbounded template resolves to
  that class-string, so `new $class()` is `T` (as with an object bound) and not `object`.
- `expression/call/static_method_call.rs` (with `invocation/post_process.rs` `clear_object_property_narrowings()` made
  `pub(crate)`): as StaticCallHandler, a `Name::method()` / `self::`/`parent::`/`static::` call with side effects to a
  method the scope's class inherits or declares invalidates `$this`, so narrowed `$this->prop` types are forgotten after
  `parent::populate()`. A static method keeps the property fetches.

## Closure parameters of a callee's uninferred templates

`invocation/analyzer.rs` `closure_parameter_bounds()`: a closure argument's parameters are typed with the callee's
templates that no other argument inferred replaced by their default, else their bound. PHPStan's
GenericParametersAcceptorResolver::resolve() maps such a template to an ErrorType, which
TemplateTypeHelper::resolveTemplateTypes() turns into `getDefault() ?? getBound()`. Laravel's
`$query->has('posts', '>=', 1, 'and', function (Builder $q) {})` types `$q` as `Builder<Model>`, not as
`Builder<TRelatedModel>`. Only the closure's parameter types change; the call's template inference is unchanged.

## Generalized template arguments of a call's return type

`invocation/return_type_fetcher.rs` `generalize_template_arguments()`: a function or method template that the return
type references in a position that is not covariant (an invariant class template's argument, as in
`static<TValue, TCombineValue>`) resolves to its inferred type generalized, as
ResolvedFunctionVariantWithOriginal::resolveResolvableTemplateTypes() calls
TemplateTypeHelper::generalizeInferredTemplateType(). A constant value is generalized unless the template's bound is
scalar, and any scalar is generalized for an `array-key` bound; a constant array keeps its shape with its values
generalized. `collect([1])->combine([1])` is `Collection<int, int>`, while `wrap(1)` returning `list<T>` (covariant)
stays `list<1>`.

## Naked templates of a union parameter

`invocation/template_inference.rs` `infer_templates_from_input_and_container_types()`: a union parameter type's bare
template members (`T` in `iterable<array-key, T>|T`) infer from the argument only when its other generic members
inferred nothing, as UnionType::inferTemplateTypes() does. `Collection::wrap([1, 2, 3])` binds `TWrapValue` to `int`,
not to `array{1, 2, 3}|int`. A union with a `class-string<T>` member keeps Mago's inference.

## Else assertions keep derived offsets

`statement/if.rs`: after `if (! isset($a[$k]) || ! is_array($a[$k])) { return; }`, a derived access path (`$a[$k]`)
that the else branch's assertions specify is no longer dropped when its parent changes, so it stays an array.

## array_filter() narrowed by its callback

`invocation/array_filter.rs` (new), called from `invocation/return_type_fetcher.rs`
`fetch_invocation_provider_return_type()`: a port of PHPStan's ArrayFilterFunctionReturnTypeHelper for an arrow
function, a closure whose only statement is `return <expr>;`, or a constant-string function name, with the
ARRAY_FILTER_USE_KEY and ARRAY_FILTER_USE_BOTH modes. Each key and value is assigned to the callback's parameters and
narrowed by the expression's truthy specification. `statement/function_like/mod.rs` passes the body's
`if_true_assertions`/`if_false_assertions` to the parent artifacts so the helper reads them by span.

## Conditional expression holders of a falsey conjunction

`utils/conditional.rs` `conjunction_holders()` and `context/variable_scope.rs`
`VariableState::add_expression_condition()`: BooleanNarrowingHelper::specifyConjunction()'s holders in the falsey
scope of `A && B`. While A's single specified expression keeps a type that proves A true, B's specified expressions
keep their B-false types, and the other way round. After `if ($n >= 10 && ! $u->v) { return; }`, `$n >= 20` proves
`$u->v`. As buildConditionalHolderRecipe(), the condition is the side's falsey narrowing: a side whose falsey narrowing
names several expressions (a disjunction such as `($a && $b) || $c`) builds no holder. As
ConditionalExpressionHolderRecipe::evaluate() inverts that falsey narrowing (a sure type removed, a sure-not type
intersected), the guard type is the expression's type reconciled with the negation of its falsey assertions
(`negate_assertion_set()`), not the side's truthy narrowing, and a guard equal to the scope type builds no holder: the
truthy narrowing of `! is_numeric($a) || (float) $a === 0.0` leaves `$a` mixed, so a holder guarded by it fired on
every value (#202). Subtracting the falsey type instead loses precision where the reconciler cannot write the
complement (`string` without `''|'0'`, `mixed` without `int`). Repeated falsey clauses are dropped first
(`and_assertion_sets()`), as PHPStan keeps one sure type per expression, and a negation whose distribution exceeds
`negation_complexity` builds no holder: `p($a) || p($a) || ...` would otherwise give 2^n clauses. The scope type the guard
is compared with is read through `get_scope_type_for_key()`, so an offset or property guard (`$spec[1] !== '1'`) that
no local holds yet still counts as a no-op when it changes nothing.

A magic property (a model's column or accessor, a `__get()`) has no local and no declared type before its first read, so
the scope type was unknown when the right side read it first: the guard was `mixed`, which every later value is, and
after `if ($step !== null && $model->column !== $hash) { throw ...; }` `$step` was always `null`. `first_read_type()`
takes the type that read got, as `Scope::getType()` gives it (shipfastlabs/pun#507). A false `isset()` leaves such a
property's type alone (`createIssetSingleSubjectNonTrueTypes()` makes only a natively typed one null), and a holder whose
target type would be `never` is not built, as in `evaluate()`. The migration columns are covered by
`Type/PunConjunctionColumnGuardsTest` in `crates/pun-analyse/tests/fixtures/larastan-types`, a plain `__get()` by
`crates/pun-analyse/tests/fixtures/coverage/conjunction-magic-property-guard`.

## array_key_exists() of mixed

`reconciler/simple_assertion_reconciler.rs` `reconcile_has_array_key()` and
`reconciler/simple_negated_assertion_reconciler.rs` `reconcile_no_array_key()`: as
ArrayKeyExistsFunctionTypeSpecifyingExtension, a constant key specifies a mixed array as
`array<mixed, mixed>&hasOffset(key)` when true, and as `array<mixed, mixed>` when false (PHP 8 throws for any other
value). `context/non_nullability.rs` no longer asserts a key on a mixed parent of an `isset()` or `??` offset, so those
parents stay mixed as in PHPStan. In 1.61 the mixed branch of `reconcile_has_array_key()` uses upstream's normalized
`key_name` (`normalize_array_key()`), so a decimal-integer string key becomes the integer offset, as PHP casts it.

## Superglobals

`common/global.rs`: `$GLOBALS`, `$_SERVER`, `$_GET`, `$_POST`, `$_FILES`, `$_COOKIE`, `$_SESSION`, `$_REQUEST` and
`$_ENV` are `array<array-key, mixed>` with an explicit mixed value (Pun reads `array-key` as the benevolent
`(int|string)`), as MutatingScope types them, not Mago's shapes.

## Conditional return types of a mixed excluding the target

`invocation/resolver.rs` `resolve_conditional()`: a subject that is a mixed excluding the whole target (`mixed~null`
against `null`) is disjoint from it, so `str($_SERVER['X'])` after `isset()` takes the non-null branch.

## Arithmetic with a mixed operand

`expression/binary/arithmetic.rs` `common_math_with_mixed()`: as InitializerExprTypeResolver::resolveCommonMath(),
`+`, `-`, `*` and `/` with a mixed operand give the benevolent `(float|int)`, or `float` beside a float. As
getPlusType(), `+` of an array and a mixed is `array<mixed, mixed>`, of two mixed the benevolent `(array|float|int)`,
and of a mixed and a type that may be an array but is otherwise only scalars that type.

## An asserting call of a coalesce

`invocation/post_process.rs` `coalesce_argument_assertions()`: as TypeSpecifier::create() in a true context, a
`$left ?? $right` argument of a function with `@phpstan-assert-if-true` whose right side the asserted type can never be
specifies `$left`. `isArray($options['multipart'] ?? null)` narrows `$options['multipart']` to an array.
A negative assertion counts too when the right side is all it rules out: `!=null` (Larastan's `filled($a['k'] ?? null)`,
`IsNotIdentical(null)`) or `!null`. Narrowing an offset fetch sets the offset, as setExistingOffsetValueType(): each
constant key of the left side's fetch chain is a `HasNonnullEntryForKey` on its array, so `is_string($a['n']['s'] ??
null)` makes `$a` have `n`. Only a shape gets the key: on an `array<K, V>` the `hasOffsetValue()` it would add does not
survive two such calls remembered in variables (`$h = is_string($a['h'] ?? null) ? ... : null;` twice, then
`$h === null || $b === null` returning) and the array turns `never`, so that level keeps its type. This also applies when `get_argument_for_parameter()` already
resolves the argument to the left side's id, which resolve_invocation_assertion() narrows but whose offsets it does not
set; in that case only the offsets are added.

## foreach over $this

`statement/loop/mod.rs`: `foreach ($this as $k => $v)` in a generic class keeps the class's own templates (`TKey`,
`TValue`) as ThisType's class reflection does, through mago-codex's `get_iterable_parameters_keeping_templates()`.

## Iterable templates of a non-iterable argument

`invocation/template_inference.rs` `infer_templates_from_input_and_container_types()`: an argument member that is not
iterable infers nothing from an `iterable<K, V>` container member and moves on to the next argument member, as
IterableType::inferTemplateTypes() returns an empty map, instead of ending the whole union's inference. LazyCollection's
`new static(function () { yield 1; })` against `iterable<TKey, TValue>|(Closure(): Generator<TKey, TValue, mixed,
void>)` infers `static<int, int>`, not `static<mixed, mixed>`.

## Closures in an array argument

`invocation/analyzer.rs` `analyze_invocation_with_arguments()`, `invocation/arguments.rs`
`analyze_and_store_argument_type()` and `expression/array.rs` `analyze_array_elements()`:
as ArgumentsHandler passes an array literal argument its parameter type (`enterPassedToType()`) and ArrayHandler passes
each closure or array item the expected value type, a closure item of an array argument takes its parameter types
from the callables of the parameter's array value type. Laravel's `->with(['posts' => fn ($query) => ...])` types
`$query` as `Relation<*, *, *>` from `array<array|(Closure(Relation<*, *, *>): mixed)|string>`. The shared
`callable_parameter_types()` and `expected_value_type()` helpers live in `invocation/arguments.rs`.
A direct closure argument's parameter and return hints now come from upstream 1.61's `closure_signature_hints()`;
`analyze_and_store_argument_type()` skips that call for an array literal argument and passes the literal
`expected_value_type()` instead.

## Implicit throw point of a method call without reflection

`expression/call/method_call.rs` `analyze_method_call()`: as MethodCallHandler, an instance method call that resolves
no method (an unknown method, a dynamic name, a mixed receiver) is an implicit `Throwable` throw point on the
post-argument scope, so the catch of `try { $object->{$method}(); } catch (Error $e) {}` is reachable and analysed.

## Variadic parameter keys

`statement/function_like/mod.rs`: a variadic parameter that named arguments can fill is `array<int<0, max>|string, T>`
inside the body, as MutatingScope::enterFunctionLike() types it, not `array<array-key, T>`. Only a natively variadic
parameter is an array in the body: `@param mixed ...$tags` on a plain `$tags` leaves it `mixed`.

## Larastan type-test parity (inline `@var`, `offsetGet()`, `__call()`, try clauses)

- `utils/docblock.rs` `insert_variable_from_docblock()`: an inline `@var` drops the clauses that mention the
  variable, as MutatingScope::assignVariable() forgets the variable's earlier specifications. A narrowing made before
  `/** @var User $user */` no longer applies to the annotated type.
- `utils/expression/array.rs` `get_primary_array_access_parameters()`: reading `$object[...]` on an `ArrayAccess`
  object uses `offsetGet()`'s return type (assignment keeps `offsetSet()`'s value parameter), as
  ObjectType::getOffsetValueType() does. A paginator's `$users[0]` is `User|null` from its `offsetGet()`.
  Upstream 1.61 now reads both methods through `get_array_access_method_value_type()`; Pun only removes upstream's
  filter that ignores a `mixed` `offsetGet()` return on reads, since PHPStan uses that `mixed`.
- `expression/call/method_call.rs`: a call that only an undocumented `__call()` handles, with no method type provider,
  returns an ErrorType (`*ERROR*`), as MethodCallHandler resolves no method reflection for it.
- `statement/try.rs`: when a catch does not leave, the clauses after the try statement are those that held before it.
  PHPStan merges the try body's end scope with each catch's scope, so what the body asserted (`throw_if()`) does not
  narrow the code after the statement.
- `expression/call/static_method_call.rs` and `expression/call/method_call.rs`
  `analyze_undocumented_method_return_type()`: inside a try, a call that reflects no method (an instance method
  called statically, an unknown method, a call only `__call()` or `__callStatic()` handles) is an implicit throw
  point, as MethodCallHandler and StaticCallHandler add one when they find no method reflection. A variable assigned
  in the catch after `Request::validate([])` might be defined, not undefined.
- `invocation/template_inference.rs` `infer_templates_from_input_and_container_types()`: only a container member with
  no template absorbs the input members it accepts, as UnionType::inferTemplateTypes() infers from the rest. A
  template-bearing member (`array<TKey, TValue>` beside `TValue`) no longer absorbs the input, so an
  `AccountCollection<int|string, ...>` key infers from the argument.
- `invocation/return_type_fetcher.rs` `generalize_template_arguments()`: the walk also enters a conditional return
  type's branches, as they are in the return's position. Laravel 12.20's `Collection::pluck()` generalizes its key.

## Template mixins

`resolver/method.rs` `collect_mixin_types_into()` and `resolve_method_targets()`: a `@mixin TValue` whose carrier
argument is itself a template (`@property-read Proxy<TModel> $each`) resolves to that template's bound, and the method's
`$this`/`static` bind to the template (`StaticClassType::Generic`), as MixinMethodsClassReflectionExtension returns
`TemplateObjectType::getMethod()`. `$this->each->makeHidden()` on a `Collection<TModel>` returns `TModel of Model`, not
mixed. A named mixin's method binds to the mixin object too, unless `Settings::mixin_receiver_binding` (Pun sets it with
Larastan, whose forwarding extensions answer for the receiver) keeps Mago's receiver binding.
`Settings::mixin_receiver_classes`, when not empty, limits that binding, for a method found on a `@mixin`
(`MethodCandidate::from_mixin`), to receivers that are instances of the listed classes (the ones Larastan's extensions
forward: Eloquent builders, relations, models, facades and managers); any other receiver's named mixin binds to the
mixin object, so `Http\Client\Factory`'s `@mixin PendingRequest` methods return `PendingRequest`. Without the binding,
`static_to_receiver()` replaces `static` in the mixin's type arguments with the calling object (`@mixin Foo<static>` on
`ChildUsages` is `Foo<ChildUsages>`), as `getMethodCallType()` maps each StaticType in the result to the called-on type.
Upstream 1.61 added a mixin depth to each collected entry, so Pun's entries are 4-tuples `(Word, TObject,
Option<TGenericParameter>, usize)`: the template the mixin came from sits beside upstream's depth, in
`collect_mixin_types()`, `collect_mixin_types_into()` and their `resolver/property.rs` caller.

## Property values after an offset write

`artifacts.rs` `property_offset_writes`, `expression/assignment/array_assignment.rs` `analyze()`,
`statement/unset.rs` `write_back()` and `statement/function_like/mod.rs`: the root property fetch of an offset
write (`$this->p[] = $v`, `static::$p[$k] = $v`) or of `unset($this->p[$k])` records the property's whole new value
by the fetch's span, and nested function-likes pass it up. TypesAssignedToPropertiesRule checks it, as AssignHandler
and UnsetHandler emit a PropertyAssignNode for these writes.

## Callback pricing for method providers

`plugin/provider/method.rs` adds `MethodReturnTypeProvider::callback_invocations()` (default: none), as
FunctionReturnTypeProvider has. `plugin/registry.rs` `callback_invocations()` takes the identifier and asks the
method providers of a `Method` identifier too. `invocation/return_type_fetcher.rs` moves the pricing loop into
`price_callbacks()`, and `expression/call/method_call.rs` `analyze_undocumented_method_return_type()` prices the
requested method's callbacks before asking its providers. A model's `User::chunkMap(fn ($model) => ...)`, which only
`__callStatic()` handles, then types the closure against `callable(TModel): TReturn` of the model's builder, as
ArgumentsHandler does for the method reflection Larastan's ModelForwardsCallsExtension supplies
(`Collection<int, string>`, not `Collection<int, mixed>`). Providers that ask for nothing are unchanged.

## Mixed values at level max (laravel-framework round 5)

- `plugin/libraries/stdlib/object/get_class.rs`: `get_class()` of mixed is `class-string|false`
  (MixedType::toGetClassResultType()), and of a non-object (`null`, a scalar, an array) `false`
  (NonObjectTypeTrait). `new` on that type instantiates the `false` member as an ErrorType, so
  `(new $class)->loadMissing()` after `$class = get_class($mixed)` is a call on mixed (`method.nonObject`), not an
  undefined method of `object`.
- `statement/if.rs` (the `if` and `elseif` conditions) and `expression/conditional.rs`: the Psalm filter that drops
  a truthy clause on a path below a mixed variable keeps a path of array offsets only
  (`utils/expression/mod.rs` `is_offset_access_path()`). MutatingScope::specifyExpressionType() records the narrowed
  `$t['a']` of a mixed `$t`, so after `if ($t['a'])` or `$t['a'] ? $t['a'] : ''` the second fetch has an expression
  type and NonexistentOffsetInArrayDimFetchRule does not report it again. The holder itself stays mixed (see
  `adjust_array_offset()` above). Property paths (`$t->p`) keep the filter, as PHPStan still reports their fetches.
- `expression/assignment/array_assignment.rs` `normalize_key_type()`: a written key goes through `toArrayKey()` for
  bools and floats too, not only `null`: `$a[get_class($mixed)] = 1` has the key `0|class-string`, not
  `false|class-string`. Upstream 1.61's `normalize_key_type()` now converts floats and literal bools itself; Pun only
  makes a general `bool` key `0|1` (BooleanType::toArrayKey()) where upstream gives `int`.
- `invocation/template_inference.rs` `infer_templates_from_input_and_container_types()`: a union input its naked
  template's bound only maybe accepts infers the members the bound accepts (TemplateTypeTrait::inferTemplateTypes()):
  a closure returning `class-string|false` for `callable(): TKey` with `TKey of array-key` infers `class-string`,
  not the bound.

## Regex array shapes (preg_match)

Pun's `rules/regex_shapes` ports PHPStan 2.3.1's RegexArrayShapeMatcher and its extensions as Mago providers. The
analyzer gains the extension points and the comparison forms PHPStan narrows through.

- `plugin/provider/function.rs`: `FunctionReturnTypeProvider::get_parameter_out_type()` (PHPStan's
  FunctionParameterOutTypeExtension) and `get_parameter_closure_type()` (FunctionParameterClosureTypeExtension),
  both defaulting to `None`. `plugin/registry.rs` `get_function_parameter_type()` asks the call's function providers
  for either.
- `invocation/post_process.rs`: a by-reference argument's write-back takes a provider's out type before the declared
  one (after the `openssl_encrypt()` tag case). PregMatchParameterOutTypeExtension types `$matches`.
- `invocation/analyzer.rs`: a closure argument's parameter type is a provider's closure type when it has one.
  PregReplaceCallbackClosureTypeExtension types the callback's `$matches`.
- `plugin/registry.rs` `has_function_assertion_providers_for()` and `expression/call/function_call.rs`: a registered
  function assertion provider invalidates native call tracking only for the functions it targets, not every call.
  Previously the preg_match() provider turned off `assertNativeType()` checks across the whole file.
- `formula.rs` `get_preg_match_comparison_formula()`: IdenticalNarrowingHelper reads `preg_match() === 1` and `== 1`
  in the truthy context as the call itself. BinaryOpHandler rewrites `0 < preg_match()`, `1 <= preg_match()` and
  their mirrors the same way (with at least 3 arguments). A synthetic clause on the comparison keeps its negation a
  disjunction, so the other branch is not narrowed.
- `formula.rs` `get_preg_match_comparison_formula()` and `collect_conditional_assertions_inner()`:
  `preg_match() === false` is PregMatchTypeSpecifyingExtension's falsey context (`$matches` is `array{}`). Its other
  branch, `!== false`, is the maybe-matched context, which keeps the declared `$matches`. So the comparison takes the
  call's falsy narrowing with the synthetic clause, and the conditional assertions skip the `!== false` side. Mago
  would otherwise read that side as the call's truthiness and narrow `$matches` to the matched shape.
- `formula.rs` `preg_match_bool_cast()`: CastHandler narrows `(bool) preg_match(...)` as the call's truthiness, in
  `collect_conditional_assertions_inner()`. Upstream 1.61's `get_base_formula()` now reads any `(bool)` cast as its
  operand, so the formula side of this bullet is upstream code. Also, a loose comparison of a preg call with a bool
  literal (`preg_match() == true`, `!= false`) compares the call's truthiness.
- `formula.rs` `get_coalesce_literal_comparison_formula()`: CoalesceHandler's `createTypesCallback()` for
  `($a ?? V) !== V` with a constant string or integer `V`. The left side is narrowed `!== V` in the branch where the
  type rules the right side out, and the other branch is not narrowed (synthetic clause); `=== V` is the negation.
  For an offset fetch with a literal key, the array also gets `HasNonnullEntryForKey`, as narrowing an offset's type
  sets the offset (`setExistingOffsetValueType()`). That clause goes before the offset's clause, so `array{}` drops
  out before the offset's narrowing writes into it. `negate_formula()` takes clauses from the end, so for `=== V` it
  goes last. `($matches[2] ?? '') !== '' ? (int) $matches[2] : null` reads an existing offset.

## Library plugins outside PHPStan removed

`plugin/libraries/`: the `psl`, `flow_php` and `psr_container` plugins are deleted, and `ALL_PLUGINS` holds only
`StdlibPlugin`. PHPStan has no built-in types for azjezz/psl, Flow-PHP or PSR-11 containers, so those providers gave
types PHPStan does not infer. The stdlib providers no longer target the `Psl\` functions (`max`, `min`, `abs`,
`array_merge`), and `assertion.rs` drops its `Psl\Iter\contains_key`/`contains` assertions and `Psl\Iter\count` in
the count checks. The removal also covers upstream 1.61's additions there: the `Psl\Iter\contains` branch's new
`get_in_array_assertions()` call, and `Psl\Iter\count` in the `COUNT_FUNCTIONS` list that now also serves the
count-mode check.

## Keyed array key order (ConstantArrayType)

The analyzer side of mago-codex's "Keyed array key order" patch: every keyed array's `known_items` is a
`KnownItems` in insertion order.

- Writers keep the order: array literals and their unpacks (`expression/array.rs`), offset writes
  (`expression/assignment/array_assignment.rs`, an existing key keeps its slot), `+` (`expression/binary/arithmetic.rs`
  `compose_keyed_plus()`, the left keys, then the right ones; `list_as_keyed()` also builds a `KnownItems`),
  `array_filter()`, `array_map()`, `array_flip()`, `array_merge()`, `compact()`, `get_object_vars()` and the PSL and
  Flow plugins, which already build their maps in argument or source order. An append (`update_array_assignment_child_type()`)
  drops only the alternatives it extended (`extended_shapes`); upstream 1.61's `extended_lists` does the same for lists,
  but its `extended_shape` flag drops every keyed alternative.
- Removals keep the others' slots, as ConstantArrayType::unsetOffset() does: `statement/unset.rs`,
  `reconciler/mod.rs` and `reconciler/simple_negated_assertion_reconciler.rs` use `shift_remove()`.
- `context/variable_scope.rs`: the nullable-shape and shared-key joins compare key sets, not sequences.
- `plugin/libraries/stdlib/url/parse_url.rs`: the components in ParseUrlFunctionDynamicReturnTypeExtension's
  `componentTypesPairedStrings` order. `get_full_array_return_type()` builds that order with upstream 1.61's
  component types: `non-empty-string` for `scheme` and `host`, `string` for the components that may be empty.
  `common/global.rs` `sorted()`: the superglobal shapes, which PHPStan does not have, keep their sorted order.

## Overwriting assertions and count narrowing on list shapes

- `reconciler/assertion_reconciler.rs` `reconcile()`: an `Assertion::Overwrite` is its type, whatever the variable
  was (SpecifiedTypes::setAlwaysOverwriteTypes()). `assertion.rs` `process_custom_assertions()` does not negate an
  overwrite into the truthy formula, as it has no negation; the falsey branch reads it from the call's if-false
  assertions. `external/metadata.rs` and `external/protocol.rs` encode it as kind 47.
- `reconciler/simple_assertion_reconciler.rs` `reconcile_countable_with_bound()`: `count($a) === N` and `>= N` on a
  list shape (a closed list, or a keyed array whose keys are 0, 1, ... in order with only the last one optional, so
  inferIsListFromShape() is yes) is
  ConstantArrayType::truncateListToSize(): the first N values become required, and for an exact count the rest are
  dropped. A shape too small for N, or with a required key past an exact N, is removed. Previously the closed list
  `array{0: non-falsy-string, 1?: non-empty-string}` was dropped (`*NEVER*` after `count($m) === 2`), and a keyed
  list shape kept its optional keys. Another sealed shape whose size can never be N goes too (CountNarrowingHelper
  skips an array whose getArraySize() N is no for), so `count($a) === 2` on `array{short: string}|array{long: string,
  details: string}` keeps the two-key shape.

## Parity fixes for the pun-analyse tests outside the gate

- `common/global.rs` `phpstan_superglobal()`: `$_SESSION` is possibly undefined, as it exists only after
  session_start(). PHPStan types `$_SESSION ?? 0` as `0|array<mixed>`.
- `utils/expression/mod.rs` `get_remembered_function_call_id()`: a built-in function is remembered unless PHPStan's
  reflection says it has side effects (FuncCallHandler::isFuncCallNarrowable()). Pun's prelude now projects
  NativeFunctionReflection's `hasSideEffects()` into `reflected_side_effects` for functions too. `defined()` has side
  effects in functionMetadata.php, so `defined('X') || defined('X')` no longer reports its right side as always false.
- `expression/call/method_call.rs` `analyze_undocumented_method_return_type()`: a union member that only `__call()` or
  `__callStatic()` handles adds nothing to the call's type, as UnionType::getMethod() keeps only the members that have
  the method. The call is an ErrorType only when no member has it. `(P|O)->magic()` is `int` when only `P` declares
  `magic(): int`.
- `statement/loop/mod.rs`: a variable that only a for loop's update expressions assign is removed before the next
  pass, not kept as maybe defined. ForHandler's post-loop scope is the body's back edge, before the update
  expressions, so PHPStan reports `Undefined variable` for it after the loop. In 1.61 this removal (`update_only`)
  runs first inside upstream's seeding loop, so such a variable is never seeded.
- `expression/assignment/array_assignment.rs` `analyze()`: before an offset write, a container that is neither mixed
  nor only an array loses its bool, int and float members, as produceArrayDimFetchAssignValueToWrite() intersects it
  with `array|ArrayAccess|null`. `$data['foo'] = 'a'` on `array|bool|int` is `non-empty-array&hasOffsetValue(...)`.
- `statement/unset.rs` `write_back()`: unsetting an offset of a function call writes nothing back. AssignHandler's
  virtual assignment has no function-call target, so a remembered `listResult()` keeps its type for the next unset.
- `expression/call/function_call.rs`: `clearstatcache()` and `unlink()` forget the remembered results of the stat-cache
  functions (`filesize()`, `file_exists()`, `stat()` and the others in MutatingScope::afterClearstatcacheCall()), so a
  second `filesize('f') > 50` after them is not always true.

## Closure::call()

`expression/call/method_call.rs`: `(function () {...})->call($newThis, ...)` and the arrow-function form analyse the
inline closure with `$this` as the first argument's type, as MethodCallHandler does with enterClosureCall(). The
argument is analysed first on a scratch scope and artifacts inside `gather_callback()`, so it reports nothing and
keeps no state (PHPStan's NoopNodeCallback pass), then again as call()'s argument. `call()` on any closure type
returns the closure's return type (ClosureCallMethodReflection).

## Inference at level max on an application

Each case is in `crates/pun-analyse/tests/fixtures/inference-parity/` with PHPStan 2.3.5's output.

- `artifacts.rs` `late_expression_types`: the type an expression takes after its own analysis, by span.
  `statement/function_like/mod.rs` carries it out of a function body. `statement/return.rs` writes it: a returned
  expression under a `@var` tag has the tag's type, as PHPStan gives it in the statement's scope.
- `invocation/analyzer.rs` `analyze_invocation()`: an array literal sent to a parameter with templates is analysed
  once on a scratch scope to infer the templates from its own keys, so `array<TKey, Closure(relation-of<TModel,
  TKey>)>` types each closure by its literal key (ParametersAcceptorSelector::selectFromArgs()). While the closures
  are typed, an omitted argument reads as its parameter's default, so a conditional `($operator is null ? ... : ...)`
  inside a `Closure(...)` parameter resolves.
- `invocation/analyzer.rs` `unconstrained_instantiation()`: `new Collection()` sent to a parameter that is a bare
  template (`TGetDefault|(Closure(): TGetDefault)`), or to `mixed` on an impure callee, takes its templates' defaults
  or bounds, so `->get($id, new Collection())` has no unresolvable type. A generic object that only contains templates
  (`EventCollection<WrittenEvent<ID>>`) keeps the unconstrained argument, as PHPStan's
  `testTemplateArgumentNestedCollection` expects.
- `invocation/arguments.rs`: array_reduce()'s callback does not take a literal initial value as its carry's type; the
  carry is also what the callback returns. This replaces the wider rule in `statement/function_like/mod.rs` that kept
  the declared type of every closure parameter whose inferred type held a literal.
- `invocation/array_filter.rs`: a missing or `null` callback removes the falsey values
  (`filterArrayRemovingFalsey()`), and a first-class callable of a named function narrows through that function's
  assertions like a constant string (`createDummyArgs()`).
- `expression/binary/arithmetic.rs` `integer_division()`: a division of two integer types that
  integerRangeMath() does not take is the benevolent `(float|int)`
  (InitializerExprTypeResolver::resolveCommonMath()).
- `expression/binary/null_coalesce.rs`: an always-null variable on the left has no isset-success scope, except for a
  `static` variable that is not a by-reference capture. An always-null offset is still specified.
- `expression/binary/logical.rs`, `formula.rs` `preg_match_matches_variables()`: the left side of `&&` keeps its
  assertion on a matches variable that its own `preg_match()` call wrote, so `preg_match(...) === 1 && $x` narrows
  `$matches` in the body.
- `assertion.rs` `get_coalesced_count_argument_id()`: `count($a ?? [])` compared with a number other than 0 is the
  count of `$a` (CoalesceHandler's `createTypesCallback()`). `reconciler/simple_assertion_reconciler.rs`: null has
  no size above 0, and a list of an exact size below ConstantArrayTypeBuilder::ARRAY_COUNT_LIMIT becomes the shape of
  its offsets (TypeSpecifier::specifyTypesForCountFuncCall()).
- `statement/if.rs`: the replay of a condition that carries its assignments past the `if` runs with observers off, so
  its reads are not taken for the condition's own.

## Bleeding edge: unresolved template arguments

`template_arguments.rs` ports PHPStan 2.3.5's bleeding-edge `featureToggles.unresolvedTemplateArguments`
(src/Analyser/Generics). `settings.rs` `template_arguments` is the mode: `Off` (PHPStan without the toggle),
`Observe` (the first pass) or `Resolve` (the second pass, with the first pass's resolutions). Pun walks a file twice,
as StatementsHandler walks a body twice.

- A marker is a `TGenericParameter` whose defining entity names the call site; its constraint is its delegate. It
  flows through variables, unions and method calls like the template it stands for.
- `invocation/return_type_fetcher.rs` `template_argument_sites()` (getReturnTypeWithUnresolvedTemplateArguments()):
  in a function-like body, the call's own templates inside an object of its return type are site arguments. A
  conditional return type's branches are visited. A template only in covariant positions that something was inferred
  for gets no marker. A template a parameter's unpassed default mentions is inferred from that default.
- `expression/instantiation.rs` does the same for `new` (NewHandler).
- Observers (TemplateArgumentObserver): `invocation/analyzer.rs` `observe_template_argument()` (collectArgument(),
  with the receiver's class-level arguments in place, the call's own templates left open and the callee's
  `isPure()->yes()`; each unpacked value goes to the variadic parameter), `statement/return.rs` (the returned value
  against the declared return type) and `expression/assignment/mod.rs` (the assigned value against a `@var` type).
  `context/mod.rs` holds the pass's constraints; `lib.rs` hands them to `artifacts.rs` `template_arguments`, and
  `Observed::solve()` is TemplateArgumentSolver.
- closureSignaturesFromUsages, simplified: a closure written outside of a call's arguments
  (`expression/closure.rs`, `expression/arrow_function.rs`) has marker parameters in the observation pass, and the
  callable signatures it is sent to give their lower bounds. The second pass types the parameters with the
  resolutions. Invocation return inference is not ported, so `$g(1); $g(2)` types `$x` as `1|2` in both calls where
  PHPStan gives `1` and `2`.
- `statement/function_like/mod.rs`: a marker inferred for a parameter with a declared type is unwrapped to its
  delegate, and the declared type is intersected with an inferred union member by member
  (`intersectButNotNever()`).

## Inference on a Larastan application

Each case was compared with PHPStan 2.3.5 on dev-null.sh, with and without bleeding edge.

- `expression/call/method_call.rs`: the inline callbacks a provider forwards to another method
  (`plugin_registry.callback_invocations()`) take that method's parameter types while the arguments are analysed
  (`artifacts.rs` `callback_parameter_types`, read by `expression/closure.rs` and `expression/arrow_function.rs`).
- `invocation/post_process.rs`: a method's `@phpstan-this-out` type, resolved for the call, becomes the receiver's
  type (MethodCallHandler).
- `expression/assignment/mod.rs`: AssignHandler's ternary sure types. After `$x = $c ? null : $y`, `$x` being the
  part only one arm produces brings that arm's narrowing of `$c`. Only a trackable expression and a one-atomic
  remainder are recorded.
- `expression/assignment/mod.rs`, `expression/closure.rs`: ClosureProcessor's in-assign-right-side seed. In
  `$v = RHS`, a closure inside RHS that uses `&$v` enters with `$v` before the assignment (null when undefined)
  joined with RHS's type. A by-ref use undefined where the closure is created is null (processClosureScope()).
- `expression/array.rs`: unpacking an array of unknown keys degrades the literal to a general array of every item's
  keys and values (ConstantArrayTypeBuilder), so `[...$a, 'x' => 1]` is `non-empty-array<mixed>`. The flag is
  `ArrayCreationInfo::has_general_unpack`, beside upstream 1.61's `unkeyed_minimum_count`.
- `expression/binary/null_coalesce.rs`: the result stays benevolent when every member is a member of a benevolent
  side (`?string ?? __()` stays `(array|string)`), as TypeCombinator::union() keeps it.
- `formula.rs`: `[]` is a constant value for CoalesceHandler's `($a ?? V) !== V`. A right side the left cannot be
  narrows the left to `V` in the true context of `=== V`. `V` need not be constant, as TypeSpecifier::create() takes
  any compared type: `($a['k'] ?? null) === $string` narrows `$a` to the members with `'k'`.
  `crates/pun-analyse/tests/coalesce_typed_comparison.rs` covers it, with the false branch, a nullable compared
  value and a spread without a required key as controls, against PHPStan 2.3.5 and 2.4.0.
- `reconciler/mod.rs` `add_negated_isset_parent_assertions()`: the falsey context of `isset($a['k'])` on a defined
  `$a` removes the alternatives of `$a` that surely have a non-null `'k'` (IssetHandler).
  `reconciler/simple_negated_assertion_reconciler.rs` drops an alternative whose key is not optional instead of
  keeping it.
- `statement/if.rs`: the replay of a condition keeps the condition's own boolean operand scopes.
- `statement/loop/mod.rs`: a do-while's condition evaluated at the loop's head runs with observers off; PHPStan only
  evaluates it after the body.
- `statement/loop/foreach.rs`: an empty array's key and value stay `never` (`getIterableValueType()` of `array{}`).
  The merge drops upstream 1.61's early return for an empty-array iterator when dead-code analysis is off, so the
  body is still walked with those `never` bindings.

## Callback parameters of a call on a union receiver

`invocation/analyzer.rs` `combine_walk_reflection()`: each candidate's parameter types have its own receiver's class
template arguments before they are combined, as UnionTypeUnresolvedMethodPrototypeReflection resolves every member's
method on its own called-on type before ParametersAcceptorSelector::combineAcceptors(). The method resolution's shared
template result binds a class template to one receiver member only, so a closure passed to
`Collection<int, A>|Collection<int, B>` took `A` for its `TValue` parameter instead of `A|B`.

## Native types of method calls (varTag.nativeType)

VarTagTypeRuleHelper compares a `@var` type with the assigned expression's native type, so a method call needs one.
The references are PHPStan 2.3.5's `MutatingScope::addTypeToExpression()` (the specified native type of an expression
is `TypeCombinator::intersect($type, $nativeType)`) and MethodCallHandler's native return (the declared return on the
native receiver, without PHPDoc).

- `native.rs` `method_type()`: an argument-less call returns the declared native return of a method from analysed or
  scanned source (`supported_method()`: not a stub, patch or external declaration) whose parameters are all optional.
  A class return (`Foo`, `?Foo`, `self`) is its plain ObjectType; `static` is the receiver's class. A method's
  conditional assertions no longer exclude it; a plain `@phpstan-assert` still does.
- `native.rs` `parameter_types()`: a generic class hint drops the template parameters the expansion fills, as a native
  ObjectType has none, so a function with such a parameter keeps its native scope.
- `native.rs` `condition_shape()` / `branch()`: an argument-less method call on a local is a supported condition.
  Its branches keep the locals: the call's own truthiness and its method-call assertions are read back by the calls
  they narrow (below). When the call's if-true, if-false or true-branch-only assertions name anything else (a
  variable, a property, an argument), the branch's native scope is unavailable.
- `expression/call/mod.rs` `apply_method_call_assertions()` records the stable and active method-call assertions it
  applies, with whether every target declares no native return (`artifacts.rs` `native_method_call_assertions`).
  `native.rs` `after_expression()` consumes them and reconciles the call's native type with them. When the native
  scope is unavailable but no target declares a native return, the native type is still `mixed` on whatever native
  receiver the full one narrows (returns are covariant), so the narrowed native type is published; the scope stays
  unavailable. `after_expression()` takes `&mut Context` for the reconciler.

Checked against PHPStan 2.3.5 on pinkary: a `Collection::first()` after `isNotEmpty()` (`app/Jobs/IncrementViews.php`),
calls returning classes, `self` and `static`, and truthy and falsy call conditions. pinkary, laravel-framework and
dev-null report the same errors as before apart from IncrementViews.php:79.

## Receiver types for strict-rules' dynamic static calls

Checked against PHPStan 2.3.5 with Larastan and strict-rules on dev-null, where `staticMethod.dynamicCall` now reports
the same errors as PHPStan.

- `statement/function_like/mod.rs`: a closure parameter with a native class hint also takes a callable parameter type
  whose template arguments the hint omits. PHPStan keeps a native hint a non-generic ObjectType, so `Relation`
  contains `Relation<*, *, *>`, and `function (Builder|Relation $q)` passed to `loadExists()`'s
  `callable(Relation<*, *, *>)` sees the relation. The containment uses
  `is_contained_by_with_erased_template_arguments()`, which erases only arguments the hint left out.
- `expression/call/method_call.rs`: a call that only an extension answers (an undocumented method, such as a call
  Larastan forwards from a relation to its builder) is nullable when its receiver carries a nullsafe `null`, as
  `analyze_invocation_targets()` already makes a reflected method's result. MethodCallHandler::resolveReturnType()
  adds the null to every result. `$a?->rel()->where()->value()` then calls `value()` on a nullable receiver.
- `template_arguments.rs` `is_callable_send_target()`: a closure written where nothing types it, sent to a union, takes
  the union's callable parameter types only when no member may be another kind of callable.
  TemplateArgumentObserver::observeClosureSendToCallable() keeps the members whose isCallable() is not no, and lets the
  closure escape when they are not all callable. A `string` or an array beside `Closure(static): mixed`, as in
  Builder::where()'s `$column`, may be a callable too, so a stored closure passed to `where()` keeps its declared type.

## Closure::fromCallable provider backport

Pun's `rules/return_types.rs` registers the return provider from Mago 1.59.0 commit
[`3ea59634580e5986c267d99e7fb3ccbf6ee26587`](https://github.com/carthage-software/mago/commit/3ea59634580e5986c267d99e7fb3ccbf6ee26587).
The provider uses the callable cast and parameter-dependent signature APIs already present in 1.57.0.
It resolves positional or named `callback`, clones each resolved signature, and changes only
`is_closure`. An unresolved alternative leaves the whole call on its declared Closure fallback.
No vendored analyzer source or dependency version changes for this backport.

`crates/pun-analyse/tests/closure_from_callable.rs` checks public analyser output against PHPStan 2.3.1. Its fixtures
cover immediate and assigned closures, invocation, strings, arrays, invokable objects, typed callbacks,
named arguments, optional and variadic parameters, references, generic and conditional targets,
inheritance, visibility, staticness, and unresolved alternatives. The two `phpstan*.neon` files
under `crates/pun-analyse/tests/fixtures/closure-from-callable/` describe the oracle runs at levels zero and five.

## Mago 1.61.0 merge adaptations

These merge changes keep Pun's patches consistent with upstream 1.61.0 code. Each one either changes no behaviour or
keeps the pre-merge behaviour.

- `statement/loop/memo.rs`: upstream 1.61's loop memo, its fix for slow nested loops, is disabled. `supports()`
  returns false through `const ENABLED: bool = false`. A memo hit replays only issues, expression types and
  assignment targets, and its key is `locals`. Pun's native lane, `variable_state` and observation artifacts (throw
  scopes, abrupt property scopes, variable flow, call terminations) would come back stale. The memo's
  `BlockContext::with_scope()` still carries `native_locals` and `variable_state`.
- `utils/expression/mod.rs`: upstream 1.61's `has_assignment()` and `merge_conditional_locals()` helpers are deleted.
  Their only callers, the nullsafe-argument and coalesce-RHS merges, are replaced by Pun's joins ("Nullsafe calls
  restore shallow receiver devices" and "Assignment certainty and null-coalesce scopes").
- `expression/variable.rs`: upstream 1.61's `has_extracted_variables()` checks are removed, because
  `expression/call/function_call.rs` never sets that flag (see "Foreach body and exit-scope pollution").
- `statement/unset.rs`: `set_existing()` passes `definite = true` to `update_type_with_key_values()`, which keeps
  the pre-1.61 write (see "Virtual offset-unset write-back").
- `reconciler/assertion_reconciler.rs`: `intersect_atomic_with_atomic()` strips a value's intersection parts before it
  intersects the bare type. An array's only intersection part is its `callable` conjunct, which
  `get_intersection_types_mut()` cannot clear, so the bare array kept it and the function recursed until the stack
  overflowed (Symfony `src`, laravel-framework `src`). The bare Keyed or List array now also drops `callable`.

## Unpacked keys that may be strings

`expression/array.rs` `handle_variadic_array_element()` makes an array literal a non-list when an unpacked
iterable's key type is not only integers. Upstream kept the list when the key was not certainly a string, so
`[...$array]` with a plain `array` (keys `array-key`) was `list<mixed>`. PHPStan 2.3.5's
`InitializerExprTypeResolver::getArrayType()` keeps the keys when `getIterableKeyType()->isString()` is not `no`
(`crates/pun-analyse/tests/unpacked_keys.rs`).

## method_exists() in the false context

`reconciler/simple_negated_assertion_reconciler.rs` `reconcile()`: MethodExistsTypeSpecifyingExtension supports only
the true context, so a false `method_exists($o, 'm')` leaves `$o` as it was. Upstream's `subtract_has_method()`
removed every class that declares `m`, so `$p` of an abstract class declaring `fold()` became `never` after
`if (method_exists($p, 'fold')) { return ...; }` (doctrine-orm `SQLResultCasing`), with false
`instanceof.alwaysTrue` and `deadCode.unreachable` after it. The negated `HasMethod` assertion now keeps the type,
as the negated `HasProperty` one already did (`crates/pun-analyse/tests/method_exists_false.rs`).

## constant()

`plugin/libraries/stdlib/constant.rs`: PHPStan's ConstantFunctionReturnTypeExtension, registered in pun-analyse's
registry (`rules/return_types.rs`), not in `StdlibPlugin`. `constant('NAME')` and
`constant('Class::NAME')` with literal names have the union of those constants' types, read by the fully qualified
name, as `ConstantAccess` reads a global constant. An unknown name, or a name that is not a literal string, keeps
the declared `mixed` (PHPStan gives `*ERROR*` for an unknown literal name). Guzzle's
`(int) \constant('CURLOPT_SHARE')` is no `cast.int` at level 9 (`crates/pun-analyse/tests/constant_function.rs`).

## (int) on an integer template

`expression/unary.rs` `cast_type_to_int()` keeps a template whose bound is one integer type (`int`, a range or a
literal), without intersections and not an unresolved template argument. TemplateIntegerType and
TemplateConstantIntegerType inherit IntegerType::toInteger(), which returns `$this`; upstream made every template
`int`. A `@template T of int|array<string, int>` method returning `is_array($v) ? $v : (int) $v` for `@return T` no
longer reports `return.type` (dev-null `FathomAnalyticsProvider::count()`,
`crates/pun-analyse/tests/int_cast_templates.rs`).

## A marker argument in observeLowerBound()

`template_arguments.rs` `observe_lower_bound()` matches an argument that is a marker by its delegate, as
UnresolvedTemplateArgumentType answers getObjectClassReflections(), isIterable() and getIterableValueType() with
its delegate. A `list<string>` read out of one `mapWithKeys()` result and passed to `only()` of another left the
latter's `lowercase-string` keys unbounded, so they stayed `lowercase-string` and `only()` reported
`argument.type`; PHPStan widens them to `string` (dev-null `backfill_commit_mentions.php`,
`crates/pun-analyse/tests/template_argument_marker_bounds.rs`).

## Mago 1.61.0 changes rejected for PHPStan parity

- `plugin/libraries/stdlib/closure/`: upstream's `ClosureFromCallableProvider` (1.59.0) is not registered, and its
  file is deleted. With Pun's codex it resolves every `Closure::fromCallable()` call to a bare `Closure`, while
  Pun's backport in `crates/pun-analyse/src/rules/return_types.rs` (see "Closure::fromCallable provider
  backport") gives PHPStan's `Closure(string): string`. `tests/closure_from_callable.rs` checks that.

- `resolver/property.rs`: upstream 1.61 types an undocumented property of a class with `__get` or `__set` as the
  magic method's return or value type. PHPStan reports `property.notFound` there and reads the fetch as an error
  type, so the property type stays `mixed`, as in 1.57.0. This is visible on Pest's `TestCall`, whose `__get()`
  returns `self`: `$this->question` inside a test closure read as `TestCall` instead of `mixed`.
- `resolver/static_method.rs`: upstream 1.61 searches nested mixins for a static call, which Pun keeps, but binds
  `static` and `$this` to the host class. PHPStan's `MixinMethodsClassReflectionExtension` binds them to the mixin
  class. `find_static_method_in_single_mixin()` binds them to the mixin object, after `expand_union()` fills a bare
  generic mixin's template defaults. So `Http::withHeader()` (Larastan's stub declares `Http` with
  `@mixin Factory`, and `Factory` declares `@mixin PendingRequest`) is `PendingRequest`, and `Http::head()` resolves
  `TAsync is false ? Response : ...` to `Response`.
- `resolver/method.rs`: upstream 1.61's `get_method_candidates_from_object()` drops an inaccessible declared method
  when the class has `__call`, so the call resolves through `__call` and reads as an error type. PHPStan keeps the
  declared method: it reports `method.protected` or `method.private` and returns the method's declared type. The
  filter is removed and visibility is checked on every target, as in 1.57.0. Upstream's private-scope lookup
  (`private_member_scope()`) stays. This is visible on Livewire's `Component::getListeners()` passed to Pest's
  `expect()`, which reported a false `argument.templateType`.
- `expression/array.rs`: upstream 1.61 clears `can_create_objectlike` when a literal spreads a keyed array with
  generic parameters. Pun's general-unpack degrade (see "`ArrayCreationInfo::has_general_unpack`" above) ran only
  while that flag was still set, so `[...$a, 'x' => 1]` with `array<mixed> $a` kept the `'x'` slot and dumped as
  `non-empty-array<mixed>&hasOffsetValue('x', 1)`. PHPStan's `ConstantArrayTypeBuilder` degrades to
  `non-empty-array<mixed>`. The degrade now depends only on `has_general_unpack`. `tests/inference_parity.rs`
  (`bleeding_edge_inference`) checks this.
- `assertion.rs` (`Construct::Isset`): upstream 1.61 adds `$key: InArray(<possible keys>)` to `isset($a[$key])`, in the
  same clause as the offset's `IsIsset`. PHPStan narrows the key only in the true branch, and its false branch never
  narrows the key. The negation of the two assertions is a disjunction, so `$key = 'first'; if (!isset($a[$key]))` no
  longer removed `'first'` from `$a` (PHPStan: `array{second: int}` for `array{first?: int, second: int}`, and `first`
  is `null` for `array{first: int|null, ...}`). Pun leaves out the `InArray` assertion when the key is a single
  literal. It narrows nothing there, and `$a[$key]`'s own isset assertion then negates cleanly. A union or general key
  keeps upstream's assertion. `tests/coalesce_scope.rs` (`false_isset_offset_probes_do_not_invent_nullable_entries`)
  and `tests/constant_foreach.rs` (`literal_selector_scope_refines_only_the_selected_offset`) check this.
- `expression/assignment/mod.rs`: upstream 1.61 re-reads the target's holder after the right side
  (`existing_target_type.or_else(...)`) and removes it with its descendants. For `$a['k'] ??= V`, the `??` read itself
  creates `$a['k']`, so the write deleted it. PHPStan keeps the holder after `??=`: `$value['0']` is defined after
  `$value['0'] ??= 'written'`, and `$items['foo'] ??= 5` on `mixed $items` leaves `$items['foo']` as `mixed~null`.
  `??=` skips the re-read, as in 1.57.0. Other assignments keep upstream's invalidation.
  `tests/refined_isset_keys.rs` (`coalesce_produces_expression_holders_without_replaying_indexes`,
  `written_offset_holders_do_not_require_array_receivers`) checks this.
- `reconciler/mod.rs` `get_value_for_key()`: upstream 1.61 reads a missing literal offset of an unsealed keyed array
  as the array's raw value parameter. For a callable array (`is_array($callable)`: `non-empty-array&callable`), that
  is `mixed` rather than the callable view's `class-string|object|non-falsy-string`. So `is_string($callback[1])`
  recorded `hasOffsetValue(1, string)`, where PHPStan intersects the offset with its existing `non-falsy-string`
  (`hasOffsetValue(1, non-falsy-string)`). Callable arrays keep `get_iterable_value_parameter()`, as in 1.57.0.
  `tests/callable_branches.rs` (`narrowing_projections_copies_mutations_and_replacement_negatives`) checks this.
- `invocation/template_inference.rs`: upstream 1.61's naked-template loop in
  `infer_templates_from_input_and_container_types()` rebuilds the residual input with `TUnion::from_vec()` even when no
  member is absorbed by a sibling, which drops the input's never kind and its other flags. PHPStan's
  `TemplateTypeTrait::inferTemplateTypes()` binds the received type itself, so `call_user_func(fn () => exit())` binds
  `R` to the closure's non-accepting `never`, and the call is a terminating statement (`deadCode.unreachable` after
  it). The residual is now the input unchanged when nothing is absorbed, and a smaller union keeps the input's never
  kind, as the residual a few lines above already does. `tests/never_identity.rs`, `tests/clone_inference.rs` and
  `tests/never_calls.rs` check that.
- `statement/loop/mod.rs`: upstream 1.61's `apply_pre_condition_to_loop_context()` returns before reconciling a
  `for` condition that is not the last one (`!tested`), and `analyze()` then writes each condition assignment's raw
  value type into the loop's exit context. PHPStan's `ForHandler` walks every condition on the previous condition's
  truthy scope, so `$discarded = false, $condition = true` makes `$discarded` `*NEVER*` in the body and after a
  `break`. Its exit scope keeps the narrowed break-scope types: with `polluteScopeWithLoopInitialAssignments: false`,
  `$condition = $enter` with a `break` is `true` after the loop, not `bool`. Every condition is now reconciled into
  the body context again, and the raw-assignment write-back is removed. Only the last condition still decides
  whether the loop is entered (`set_inside_conditional`, the entry-falsey scope), as upstream does.
  `tests/variables.rs` (`loop-pollution/matrix.php` lines 142, 206 and 232) checks that.
- `expression/binary/logical.rs` `analyze_logical_or_operation()`: upstream 1.61 analyzes the never-evaluated right
  operand of `true || ...` in a throwaway copy of the scope, so its assignments are lost. PHPStan's BooleanOrHandler
  keeps them: after `$query = 1; true || ($query = 2);` it dumps `1|2`, and after a further `false && ($query = 3);`
  `1|2|3`. The right operand is analyzed in the right-hand scope again, as in 1.57.0, so the merge sees its
  assignments. `tests/object_intersections.rs` (`transfer.php`) checks that.
- `expression/variable.rs` `analyze_variable()`: upstream 1.61 reads an undefined variable passed by reference as
  `null`, the value PHP creates it with. PHPStan's ArgumentsHandler marks the operand as an allowed-undefined
  expression and reads it as `mixed`: `$scan = sscanf(...); $scan('29', $format, $output);` observes `$output` as
  `mixed`. The variable is still assigned `null` before the call's write-back, but the read is `mixed` again, as in
  1.57.0. `tests/dynamic_callable_references.rs` checks that.
- `statement/switch.rs`: upstream 1.61's `all_options_exit` skips the cases it finds unreachable or never matching.
  When every case is skipped, the flag stays `true`, the negated cases leave the subject `never`, and the switch
  ends the scope: the code after `switch ($object) { case true: break; case 1: break; }` read as dead. PHPStan's
  `SwitchHandler` walks each case's statements and a `break` makes the switch non-terminating, so every case
  counts, as in 1.57.0. Visible as the missing `switch.alwaysFalse`/`alwaysTrue` errors and the false
  `function.unusedParameter` errors in the dead_code fixture's `switch-loose.php`.
- `reconciler/assertion_reconciler.rs` `intersect_atomic_with_atomic()`: upstream 1.61 asserts `instanceof self`
  as the plain class instead of `$this`, which Pun keeps for the negation. But intersecting `$this(Child)` with
  `Child` then kept `Child`, because the first containment check finds `Child` inside `$this(Child)`. PHPStan keeps
  `$this(Child)` (and `static(Child)`), so a later `$this instanceof static` is still `instanceof.alwaysTrue`. A
  `$this`/`static` object contained by a plain class now takes the second check's direction first.
- `formula.rs` `get_base_formula()`: upstream 1.61 reads `$lhs ?? false` (any always-falsy right side) as the
  formula of `$lhs`, narrowing the falsy branch too and giving `isset()` a definite offset. PHPStan narrows only the
  truthy branch, to `hasOffsetValue('k', <declared>)`: after `if ($a['k']['u'] ?? false) {}`, `$a` is the declared
  `array<string, array{u: bool}>` again. The shortcut is removed (`Variables/IssetRuleTest::testBug7318` and its
  Empty and NullCoalesce copies).
- `resolver/property.rs` `resolve_declared_property()`: upstream 1.61 falls back to the scope class's private
  property on an instance of a subclass, which does not inherit it. PHPStan's reflection of the subclass has no
  such property, so `$this->root->root` (Bug2435, `root` private in the parent, typed as the child) reads as an
  error type, not the parent's declared type. The fallback is removed, as in 1.57.0. Methods and static members
  keep `private_member_scope()`.
- `statement/function_like/mod.rs`, `statement/return.rs`: upstream 1.61's `hint_returned_closure()` types a
  returned closure's parameters from the enclosing function's declared `callable(...)`/`Closure(...)` return type.
  PHPStan infers closure parameter types only from a call's parameter, so `return function (array $array) {...}`
  keeps `array` (`Methods/CallMethodsRuleTest::testBug11317`'s `argument.type`). The hint and its two callers are
  removed.
- `reconciler/simple_assertion_reconciler.rs`: upstream 1.61's `intersect_iterable()` narrows a non-final class `X`
  asserted iterable (`is_iterable($x)`) to `X&Traversable` and a bare `object` to `Traversable`. PHPStan's
  `TypeCombinator::intersect()` keeps `X&iterable` (`Countable&iterable`) and `iterable&object`. A named class now
  gets an `iterable` intersection part; a bare `object` keeps 1.57.0's removal. Pun's
  `ClosureReturnTypeRector` port would otherwise add `\Countable&\Traversable`, which Rector, reading PHPStan's
  type, cannot write and leaves out
  (`crates/pun-lint/tests/rector/ClosureReturnTypeRector/Pun/iterable_member.php.inc`).

## Trait method copies in static calls

`resolver/static_method.rs` `resolve_method_from_metadata()`: a static call takes the method metadata stored under the
called class before its declaring class, as the instance method resolver already does. mago-codex's populator stores
a trait method's per-class copy there when the class inherits a PHPDoc for it (mago-codex's PATCHES.md, "Trait
methods inheriting the using class's PHPDoc"), so `PostData::collect($rows)` takes the `BaseData` contract's
conditional return type. A class without a copy still resolves to the declaring method.

## Property fetches after `??`

`expression/binary/null_coalesce.rs`: upstream 1.61 specifies only the root variable on the isset-success edge of
`$o->p ?? $b`, while the right-hand edge pins `$o->p` to `null`, so after the join the fetch's only value is `null`.
PHPStan's CoalesceHandler specifies the fetch on the isset-success edge too, and the join keeps its read type: after
`$row->item_id ?? 'none'` on a `mixed` `$row`, `$row->item_id` stays `mixed`. Pun's `no-always-true-if` port read
`!($row->item_id !== null)` in a loop as always true from the leftover `null`
(`crates/pun-lint/tests/rector/RemoveAlwaysTrueIfConditionRector/Oracle/skip_coalesced_property_in_loop.php.inc`).

## `collection-of` returns that hold a template

`invocation/resolver.rs` `resolve_union()`: a `collection-of` atom left in a call's resolved return type because its
model is still a template (`HasMany<TRow, User>::get()` inside a method templated on `TRow of Model`) resolves through
mago-codex's `expander::collection_of_unresolvable()`, as PHPStan's `ResolvedFunctionVariantWithOriginal` resolves
late-resolvable types. Without it the return type was the unknown class `collection-of` (shipfastlabs/pun#38, item
5). `pun-analyse/tests/fixtures/larastan-types/Type/PunTemplateRelationCollectionsTest.json` covers it.

## `$this` returns take the `@phpstan-this-out` type

`invocation/return_type_fetcher.rs`: a method whose return type is exactly `$this` and that declares a
`@phpstan-this-out` type returns the this-out type, as PHPStan's
`CalledOnTypeUnresolvedMethodPrototypeReflection` does. `LengthAwarePaginator<int, User>::through(fn ($user) =>
$user->name)` then types as `LengthAwarePaginator<int, string>`, as Larastan's stub declares (shipfastlabs/pun#38,
item 4). `generalize_template_arguments()` now generalizes a method template referenced anywhere
inside a generic object of the return type (`Box<U>`, `static<TKey, TMapValue>`), covariant positions included, as
ResolvedFunctionVariantWithOriginal's object callback does without a template argument frame; only under the template
argument toggle does a covariant position keep the exact type. `through(fn (User $user): array => ['id' => $user->id])`
is `LengthAwarePaginator<int, array{id: int}>` and `Box<covariant T>::map(fn () => 5)` is `Box<int>`.
`pun-analyse/tests/fixtures/larastan-types/Type/PunPaginatorThroughTest.json` covers it.

## Contract forwards find no properties

`resolver/property.rs`: pun-analyse forwards a Laravel contract to its concrete class, and the auth contracts
(`Authenticatable`, `CanResetPassword`, `Authorizable`) to the auth models, by adding them as mixins with the class's
own span (`crates/pun-analyse/src/larastan/app.rs` `contract_mixins()`). Larastan's ContractsMethodsExtension and
AuthsMethodsExtension find methods only, so a property lookup skips those mixins: `Authenticatable $user` has
`$user->can()` from `App\User` but `$user->email` stays `property.notFound` (shipfastlabs/pun#57). A docblock
`@mixin` carries its tag's span and is unaffected.
`pun-analyse/tests/fixtures/larastan-types/Type/PunAuthContractsTest.json` covers it.

## Match subjects that hold a synthetic variable

`variable_flow/builder.rs` `expression()`: a `match` whose subject has no expression id (`$order?->kind`,
`$order->kind ?? null`) compares a synthetic `$-tmp-match-` variable in its arms, and that variable carries the
subject's span. Its flow was recorded under that span, replacing the subject's, so the subject's reads were lost and
`$order` was reported `variable.unused`, where PHPStan's VariableFlowBuilder reads the subject expression
(shipfastlabs/pun#48). The synthetic variable records no flow. `crates/pun-analyse/tests/match_subject_reads.rs`
covers it.

## Trait templates bound by the using class's `@use`

`statement/function_like/mod.rs` `trait_context_templates()`, called from `expand_type_union()`: a trait method
analysed in the context of its using class (`trait_context_class`) kept the trait's own templates, so with
`@use HoldsRows<Apple>` a `list<TRow>` parameter stayed `list<TRow of object>` and the method template
`TPicked of TRow` kept the trait template as its bound. PHPStan resolves the trait's PHPDoc with the using class's
template type map. The expanded signature types now replace the trait's templates with the class's `@use` arguments
(from `template_extended_parameters`), also inside the constraint of the method's own templates
(shipfastlabs/pun#50). `crates/pun-analyse/tests/trait_use_templates.rs` covers it.

## Trait overrides between a parameter and its documented ancestor

`statement/function_like/mod.rs` `trait_context_parameter_type()`: a trait method analysed in its using class takes
an untyped parameter's PHPDoc type from the method it overrides in the class's parents. When the nearest parent's
method is itself an untyped trait override (`AppInvoice extends VendorInvoice`, each using a trait that overrides
`Model::fireModelEvent()`), the walk stopped there and `$event` was `mixed`. PhpDocInheritanceResolver walks on to
the original declaration, so the walk now continues past a parent whose method a trait declares without a PHPDoc type
(shipfastlabs/pun#60). `crates/pun-analyse/tests/trait_override_chains.rs` covers it.

## Instanceof narrowing of subtracted objects

`reconciler/assertion_reconciler.rs` `intersect_atomic_with_atomic()`: two named classes that cannot form an
interface intersection now go through mago-codex's `intersect_union_types()` when either carries a subtracted type
(and neither is an object intersection), so
`File~RemoteDocument` asserted `instanceof Document` becomes `Document~RemoteDocument` instead of never (laravel/ai
`Mistral/Concerns/MapsAttachments.php` and `OpenRouter/Concerns/MapsAttachments.php`, whose `match (true)` arm
`$a instanceof Document && $a instanceof StorableFile` follows `$a instanceof RemoteDocument`). mago-codex's PATCHES.md
("Objects inside a subtracted object's class") holds the type operation and its PHPStan source.
`crates/pun-analyse/tests/fixtures/object-intersections/subtraction.php` covers it.

## PHPDoc union resolver for inline `@var`

`settings.rs` adds `Settings::phpdoc_union_resolver` (`Option<PhpDocUnionResolver>`, a function pointer compared by
address; `None` by default). `utils/docblock.rs`, where an inline `@var` tag's type is built: when the tag's PHPDoc type
is a union of exactly two members that are not unions themselves, the resolver gets the built type before population
and may return the type to use instead. Pun's mockery extension sets it to phpstan-mockery 2.0.0's
TypeNodeResolverExtension, so `/** @var MockInterface|Foo $m */` is `MockInterface&Foo` as in PHPStan; property,
parameter and return PHPDoc types are rewritten in the codebase instead. `crates/pun-analyse/tests/mockery.rs` (Probe.php
line 93) covers it against PHPStan 2.3.5 with the extension.

## Nullsafe short circuit through a nullable property

`expression/access/property_access.rs` and `expression/call/method_call.rs`: PHPStan's PropertyFetchHandler and
MethodCallHandler::resolveReturnType() add null to a fetch or call only when the chain holds a `?->` and the receiver
can be null (`containsNullsafe() && containsNull($receiverType)`). A plain fetch on a nullable receiver
(`$h->maybe->n`, `?Box $maybe`) now reads the property type without adding null (the error is still reported), and a
fetch or call after a `?->` link on a nullable receiver (`$h?->maybe->n`, `$h?->maybe->count()`) adds the null and marks
it nullsafe, which the receiver checks remove before reporting `Cannot access property $n on Box|null`
(shipfastlabs/pun#92). `crates/pun-analyse/tests/nullsafe_nullable_chains.rs` covers it.

## Method invocation kind is public

`lib.rs` re-exports `invocation::MethodInvocationKind`, the kind `MethodTargetContext::invocation_kind` already carries
publicly, so a provider can tell `$object->method()` from `Class::method()`. Pun's Larastan config provider types
`get()` only on a repository instance, as ConfigRepositoryDynamicMethodReturnTypeExtension does, and leaves the
`Config::get()` facade call `mixed`.

## Coalesce assignment on an offset of an empty array

`expression/binary/null_coalesce.rs` `offset_is_absent()`: an offset of `array{}` (or an empty list) is absent for any
key, not only a literal one, so `$seen[$id] ??= $value` on `[]` is the right side's type, as PHPStan's CoalesceHandler
joins it with an isset-success scope that is never. `statement/loop/assignment_map_visitor.rs` `walk_assignment()`
also walks an assignment nested in the right side (`$r[] = $seen[$k] ??= $v`), so the loop analysis sees its target
assigned. Without both, `$first[$key] ??= $box` in a loop typed the array's values as `mixed`
(shipfastlabs/pun#113). `crates/pun-analyse/tests/coalesce_offset_values.rs` covers it against PHPStan 2.3.5.

## Fluent methods keep their arguments' narrowings

`invocation/post_process.rs` `clear_object_property_narrowings()`: a method whose declared return type is `static` or
`$this` of its declaring class, and that is not `@phpstan-impure`, no longer invalidates the narrowings of its object
arguments, as ArgumentsHandler checks `ThisType($declaringClass)->isSuperTypeOf($returnType)` and `isPure()->no()`
before invalidating one. So `$order->box !== null` survives `$shipment->add($order)` (shipfastlabs/pun#109).
`crates/pun-analyse/tests/fluent_arguments.rs` covers it against PHPStan 2.3.5.

## Plugin assertions through a null coalesce

`invocation/post_process.rs` `resolve_invocation_assertion()`: a plugin assertion whose argument is `$a ?? $b` and has
no expression ID now targets `$a` when every assertion is a type that `$b` can never be, as TypeSpecifier's
`createForExpr()` does in a true context. So `str_starts_with($a ?? '', 'sk_')` makes `$a` a `non-falsy-string`
(shipfastlabs/pun#110). `crates/pun-analyse/tests/str_containing.rs` covers it against PHPStan 2.3.5.

## Ternary arm remainders of mixed and possibly empty arrays

`expression/assignment/mod.rs` `ternary_assignment_conditions()`: an arm typed `mixed` against a `null` arm now
leaves `mixed~null` (`TMixed::subtract()`, so the guard does not contain `null`), and a possibly empty array that is not a shape against an empty-array arm leaves the non-empty
array, as `TypeCombinator::remove()` does in AssignHandler. Before, any `mixed` arm skipped the holders, and the array
overlapped `[]`. So after `$end = is_array($ends) ? ($ends[$k] ?? null) : null`, `is_array($end)` makes `$ends` an array,
and after `$verbs = is_array($body) ? array_keys($body) : []`, `count($verbs) !== 1` returning does too
(shipfastlabs/pun#111). `crates/pun-analyse/tests/ternary_arm_remainders.rs` covers it against PHPStan 2.3.5.

## array_map() prices a template callback with the array's values

`plugin/libraries/stdlib/array/array_map.rs`: for an array without known items, a callback whose return type names
templates (`$basket->get(...)` returning `Apple|TDefault`) is invoked with the array's value type, as
ArrayMapFunctionReturnTypeExtension does for every array, so an omitted parameter's default resolves the template
(`list<Apple|null>`); the declared `array_map()` signature left `TDefault` open (shipfastlabs/pun#115). Other
callbacks keep the declared signature. Pun's `ConstantArrayMap` (`crates/pun-analyse/src/rules/return_types.rs`) runs the
provider for such callbacks as it does for constant arrays. `crates/pun-analyse/tests/first_class_template_defaults.rs` covers a list and a
keyed array against PHPStan 2.3.5.

## Closure parameters inferred from their call sites (bleeding edge)

`template_arguments.rs` `Solver::resolve_observation()`: a closure parameter's marker now resolves through
`resolve_closure_signature_observation()`, a port of PHPStan's `resolveClosureSignatureObservation()`. The parameter
is contravariant: what the closure is invoked with and the parameter types of the callables it is sent to are joined,
and the result applies only when the declared type accepts it (else the declared type). `closure_signature_markers()`
takes the parameter defaults, which `expression/closure.rs` and `expression/arrow_function.rs` pass, and sends an
optional parameter's default as a contravariant observation, as `collectSites()` does; an argument read from a
possibly-missing offset no longer leaves the parameter possibly undefined (shipfastlabs/pun#123).
`crates/pun-analyse/tests/bleeding_edge_closure_parameters.rs` covers it against PHPStan 2.3.5 with `bleedingEdge.neon`.

## A raw declared class is no template-argument send target

`template_arguments.rs` `Observed::observe_send()`: a declared object's argument that type expansion filled in for a
raw class name (`from_template_fallback()`, as in a closure's `: Models` return type) is skipped for returns,
assignments and `@var` sends. PHPStan's declared type there is an ObjectType without arguments, so the observation
pass learns nothing from it; Mago sent the markers to the template bounds and resolved
`fn (): Models => new Models([new Apple])` to `Models<int|string, object>` when `Models` inherits its constructor
(shipfastlabs/pun#124). `crates/pun-analyse/tests/bleeding_edge_inherited_constructors.rs` covers it against PHPStan
2.3.5 with `bleedingEdge.neon`.

## Array pointer functions read their array

`invocation/arguments.rs` `is_argument_mutated_by_reference()`: `end()`, `reset()`, `next()` and `prev()` take their
array by reference only to move its internal pointer. PHPStan's function map marks it `&rw_array_arg`
(PassedByReference::readsArgument()), so ArgumentsHandler writes nothing back and the array keeps its type; Mago
widened a `non-empty-list<string>` back to `list<string>` after `end($columns)` (shipfastlabs/pun#126). `crates/pun-analyse/tests/array_pointer_functions.rs`
covers it against PHPStan 2.3.5.

## Offsets of a nullsafe chain keep its short-circuit null

`expression/array_access.rs`: reading an offset of a value whose `null` comes only from a nullsafe short-circuit
(`$message?->envelope()->recipients()[0]`) keeps that `null` marked as the short-circuit's when every array's value
type is non-nullable, so the next `->` link skips it as PHPStan's chain does; Mago made the next call's result
nullable (shipfastlabs/pun#129). An
array whose values may be null still reports. `crates/pun-analyse/tests/nullsafe_offset_chains.rs` covers both against
PHPStan 2.3.5.

## array_find() narrows through its callback

`invocation/array_filter.rs`: the array_filter() helper also serves `array_find()`, as PHPStan's
ArrayFindFunctionReturnTypeExtension runs ArrayFilterFunctionReturnTypeHelper without a mode. The result is the
filtered arrays' value type, plus `null` unless the filtered array is non-empty, so `array_find($rows, fn (mixed
$row): bool => is_array($row))` is `array|null`, not `mixed` (shipfastlabs/pun#130). `crates/pun-analyse/tests/array_find_narrowing.rs` covers it
against PHPStan 2.3.5.

## A strict in_array() narrows its needle beside a provider

`assertion.rs`: a strict `in_array()` call still gets Mago's needle assertion when an assertion provider also
narrows its haystack (Pun's port of InArrayFunctionTypeSpecifyingExtension, shipfastlabs/pun#101); Mago skipped the
special-function assertions whenever a provider returned any. `formula.rs`: `!in_array(...)` whose truthy assertions
name several variables becomes the negated formula of those assertions, as `!isset($a, $b)` already did, instead of
no assertions, so `if (!in_array($level, $this->levels, true)) { $level = ...; }` keeps the narrowed `$level` after the
`if`. PHPStan's `Methods/data/bug-12884.php` level fixture and `crates/pun-analyse/tests/in_array_haystack.rs` cover it.

## Instanceof of `$this` in a trait is not constant

`expression/binary/mod.rs` `compute_instanceof_type()`: in a method of a trait (the scope's reference origin names a
trait, also while it is analysed in the context of a using class), `instanceof` on an expression whose type holds
`$this`, in a union or an intersection, is `bool`, as PHPStan's InstanceofHandler gives it
(`$isInTrait && TypeUtils::findThisType()`). Mago made `$this instanceof Publishable` constant for each using class,
so Pun reported `instanceof.alwaysTrue`, `instanceof.alwaysFalse` and `booleanOr.alwaysTrue` where PHPStan reports
nothing (shipfastlabs/pun#134). Narrowing by the check is unchanged. `crates/pun-analyse/tests/fixtures/coverage/trait-this-instanceof`
covers it against PHPStan 2.3.5.

## Instanceof narrowing by an interface that requires the class

`reconciler/assertion_reconciler.rs` `intersect_atomic_with_atomic()`: a named object narrowed by another that is its
instance only through `@phpstan-require-extends` / `@phpstan-require-implements` (Mago's `is_instance_of()` counts
those, PHPStan's ObjectType::isSuperTypeOf() does not) is the intersection of both, so `Model $record` narrowed by
`instanceof Seoable`, an interface requiring `Model`, is `Model&Seoable`, not `Seoable` alone, in either direction
(shipfastlabs/pun#137). Narrowing that intersection again does not let the asserted type replace it when the
asserted type is contained by it only through a requirement: `contained_only_through_requirement()`, for objects and
class strings, asks `only_required_by()` whether the asserted type requires a member of the intersection. So
`instanceof Seoable` on `Model&Seoable`, `is_a($class, SubSeoable::class, true)` on `class-string<Model&Seoable>`,
and the code after `if (!$record instanceof Seoable || $id === null) return;` keep `Model`, and
`$record::query()->find($id)` keeps the model (shipfastlabs/pun#197). The loop that narrows an intersection member
by member still drops a member implied only through a requirement, because Mago's expander adds every required class
and interface to such a type as hidden lowercase members: `Seoable&Model` narrowed by `instanceof SubSeoable` still
loses `Model`.
`crates/pun-analyse/tests/fixtures/larastan-types/Type/PunRequireExtendsNarrowingTest.json` and
`PunRequireExtendsIntersectionsTest.json` cover it against PHPStan 2.3.7 with Larastan 3.15.0.

## The root of a nullsafe isset path

`reconciler/mod.rs` `reconcile_keyed_types()`: the absence check of an isset or `!isset` assertion reads the root
variable of a nullsafe path without its `?`. The path splitter cuts `$item?->names` into `$item?` and `->names`, and
`$item?` is never defined, so after `if (empty($item?->names)) return;` the continuing edge was marked impossible
and the join after the `if` dropped every variable, parameters included (shipfastlabs/pun#140). PHPStan's
IssetHandler specifies `$item` itself. `formula.rs` `negate_or_synthesize()`: the negation of an `empty()` condition
gets the access's base clauses, as `get_formula()` already gives a `!empty()`, so the continuing edge has `$item`
an `Item` and `$item->names` a `non-empty-list<string>`, not `Item|null` and `list<string>`.
`crates/pun-analyse/tests/nullsafe_empty.rs` covers `empty()` and `!isset()` on a nullsafe property against PHPStan
2.3.5.

## Every method of a `SoapClient`

`expression/call/method_call.rs` `analyze_undocumented_method_return_type()`: a call that only `__call()` handles,
on a `SoapClient` or a subclass, returns an explicit `mixed` instead of adding nothing to the call's type (an
`ErrorType`). PHPStan's
[`SoapClientMethodsClassReflectionExtension`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Reflection/Php/Soap/SoapClientMethodReflection.php)
reflects every method of such a class as public, not static, variadic and returning `mixed` (shipfastlabs/pun#141);
a user class's `__call()` still gives no method. Pun's `rules/class_reflection.rs` `SoapClientMethods` makes the
method exist for `method.notFound`. `crates/pun-analyse/tests/soap_client.rs` covers it against PHPStan 2.3.5.

## Properties of an unknown class

`resolver/property.rs` `find_property_in_class()`: a property fetch on an object of an unknown class reads as
`ErrorType`, not `null`. The resolver returned no property, so the fetch took the invalid-path `null`, and after
`if (! $post instanceof \WP_Post || 'publish' !== $post->post_status) { return; }` with `WP_Post` unknown the
comparison was always true and the rest of the file unreachable (shipfastlabs/pun#144). PHPStan's
[`PropertyFetchHandler`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Analyser/ExprHandler/PropertyFetchHandler.php#L167)
finds no property reflection on an unknown class and gives `ErrorType`. Pun's `rules/types/access.rs`
`property_fetch()` reports `Access to property $x on an unknown class X.`, as PHPStan's `AccessPropertiesCheck` does.
`crates/pun-analyse/tests/unknown_class_property.rs` covers it against PHPStan 2.3.5 at level max.

## A coalesce on a property of a nullable receiver keeps its right side

`expression/binary/null_coalesce.rs`: the left side of `??` is not surely set when it fetches a property, at any link,
from a receiver that may be null. IssetabilityResolution::isSet() finds no property reflection on `Inner|null`, so the
link is maybe set whatever the property's own type, and `$inner->key ?? $fallback` is `string|null`, not `string`
(shipfastlabs/pun#145, shipfastlabs/pun#174). `crates/pun-analyse/tests/coalesce_nullable_receiver.rs` covers it against
PHPStan 2.3.5.

## Plugin assertions through a null coalesce accept `InArray`

`invocation/post_process.rs` `resolve_invocation_assertion()`: the coalesce rule above also moves an `InArray`
assertion to `$a` when `$b` can never be one of its types. Pun's port of StrContainingTypeSpecifyingExtension asserts
`InArray`, which the false branch does not negate, as PHPStan narrows the haystack only in a true context
(shipfastlabs/pun#147, shipfastlabs/pun#188). `crates/pun-analyse/tests/str_containing.rs` and
`crates/pun-analyse/tests/str_containing_false.rs` cover it against PHPStan 2.3.5.

## A `@property` narrowing a parent's templated property

`resolver/property.rs` `DeclaredProperty::declared_type_impl()`: the annotation of a real property comes with the
class whose docblock carries the tag, and the parent's declared type is resolved in that class, its class templates
replaced by the class's `@extends` arguments or their defaults, before the check that the annotation narrows it.
Filament's `CreateRecord` declares `/** @var ?TModel */ public ?Model $record` with `TModel of Model = Model`, so a
subclass's `@property Product $record` narrows `?Model` and governs the read, as PHPStan's resolved property does
(shipfastlabs/pun#155). `crates/pun-analyse/tests/fixtures/larastan-types/Type/PunPropertyWriteTest.json` covers it
against PHPStan 2.3.7 with Larastan 3.15.0.

## Forwarded callbacks of an undocumented call on a union

`expression/call/method_call.rs` `analyze_undocumented_method_return_type()`: when a receiver is a union with more than
one undocumented method, the inline callbacks each member's provider forwards are combined, every parameter the union
of the members' types, before the arguments are analysed once. The arguments were analysed with the first member's
callback types only, so in `'reports.reviews' => fn ($reviews) => $reviews->when(..., fn ($query) => ...)` the inner
closure took `Builder<Report>` alone where PHPStan's
[`UnionTypeUnresolvedMethodPrototypeReflection`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Reflection/Type/UnionTypeUnresolvedMethodPrototypeReflection.php)
gives `Builder<Report>|Builder<Review>` (shipfastlabs/pun#172). The magic method's target is built by the new
`undocumented_target()`. `crates/pun-analyse/tests/fixtures/larastan-types/Type/PunNestedEagerLoadTest.json` covers it
against PHPStan 2.3.7 with Larastan 3.15.0.

## Class-string narrowing by an interface that requires the class

`reconciler/assertion_reconciler.rs` `intersect_atomic_with_atomic()`: as for objects (shipfastlabs/pun#137), `class-string<Model>`
narrowed by `class-string<Commentable>`, an interface marked `@phpstan-require-extends Model`, is
`class-string<Model&Commentable>`, not `class-string<Commentable>` alone, so two `is_a($class, ..., true)` checks keep
both classes (shipfastlabs/pun#166).

## A property without a native type compared with `null`

`expression/binary/comparison.rs` `compares_untyped_property_with_null()`: `$object->property === null` (and `!==`)
is `bool` when the property is declared without a native type, whatever its PHPDoc says, as in PHPStan's
[`RicherScopeGetTypeHelper::getIdenticalResult()`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Analyser/RicherScopeGetTypeHelper.php#L56).
A promoted `public $user` documented `@param \Stringable $user` gave `identical.alwaysFalse` (shipfastlabs/pun#170).
PHPStan's static property fetches are not covered.

## A for loop's update expressions on the last pass

`statement/loop/mod.rs` `analyze()`: when a pass leaves the loop's types unchanged, the loop stops without walking
the update expressions again. Upstream walked them once more on the scope after the previous pass's own updates,
where the condition no longer narrows (`$failure = $failure->getPrevious()` read `$failure` as `Throwable|null`).
The previous pass already walked them on its body's back edge, entered through the last condition's truthy scope,
and recorded its issues. That is PHPStan's
[`ForHandler`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Analyser/StmtHandler/ForHandler.php)
final walk (shipfastlabs/pun#104). `crates/pun-analyse/tests/for_update_narrowing.rs` covers it against PHPStan 2.3.5.

## Remembered calls with variable arguments

`utils/expression/mod.rs` `remembered_arguments()`: a remembered function or method call may also take plain
variables as arguments, and `get_remembered_function_call_id()` remembers a call of a variable (`$box()`) and of a
function with by-reference parameters, as MutatingScope::specifyExpressionType() keeps the type of any FuncCall or
MethodCall a condition narrowed (`$this->get($name) instanceof Box && $this->get($name)->open`, `reset($items)`,
shipfastlabs/pun#106). The id lists each variable it reads after the arguments' hash (`$this->get#<hash>@name()`, a
variable callee last: `#<hash>@box()`). `expression/assignment/mod.rs` `forget_stable_method_results()` forgets the
calls that read a written variable, or a variable bound to it by reference (`remembered_call_reads()`), as
MutatingScope::invalidateExpression() drops every expression that holds the assigned one. A by-reference argument
write (`usort($items, ...)`) goes through the same assignment. Other argument expressions (`f($o->name)`) and static
calls are still not remembered. `assertion.rs` `scrape_assertions()` and `formula.rs`
`get_boolean_literal_comparison_formula()` keep such a call's own truthiness only when it asserts nothing else, so
`!is_callable($v)` and `is_string($v) === false` still narrow `$v`.

## Templates of the calling scope are not inferred by a call

`invocation/template_inference.rs` `is_calling_scope_template()`: a call binds no bound to a template of the calling scope
(one in `Context::type_resolution_context`) that is not one of the callee's own templates. Such a template reaches a
parameter type through the receiver: `callable($this)` of `Conditionable::when()` called on a `Builder<TRow>` is
`callable(Builder<TRow>)`, and a closure taking a native `Builder $rows` (`Builder<Model>`) bound `TRow` to `Model`,
so the `$this` branch of `when()`'s conditional return became `Builder<Model>` (shipfastlabs/pun#125). PHPStan types
such a template with TemplateTypeArgumentStrategy, and TemplateTypeHelper::resolveTemplateTypes() never resolves an
argument template. A recursive call still infers its own templates.

## The deferred PHPDoc iterable union

`external/protocol.rs` (derived kind 10) and `invocation/resolver.rs` carry mago-codex's `TDerived::IterableUnion`, a
PHPDoc union with `X[]` members (see mago-codex's PATCHES.md, shipfastlabs/pun#99).

`plugin/libraries/stdlib/spl/iterator_to_array.rs`: as
[`IteratorToArrayFunctionReturnTypeExtension`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Type/Php/IteratorToArrayFunctionReturnTypeExtension.php),
only a `false` `$preserve_keys` makes a list; a flag of unknown value keeps the iterator's key type. Pun registers
the provider, so `iterator_to_array(\Generator|Order[], false)` is `list<Order>`, read from the intersection's
`iterable<Order>` that template inference misses.

## Static variables typed from their usages only with bleeding edge

`settings.rs` `static_variables_from_usages`, `statement/static.rs` and `expression/binary/null_coalesce.rs`
(`is_static_var`): a `static` statement's variables take the types inferred from their usages only with PHPStan's
bleeding-edge `staticVariablesFromUsages` (Pun's bleeding-edge switch), and one without a default starts as `null`,
as in
[`StaticVariableHandler`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Analyser/StmtHandler/StaticVariableHandler.php);
without it every `static` variable not typed by `@var` is `mixed`, default or not. `??` keeps a `static` variable's
`mixed` only without it; with it the variable is coalesced as any other. A closure's by-reference captures, which
the same inference types, are typed from their usages either way, as PHPStan's `processClosureScope()` does. `static $box; return $box ??=
Box::make();` returned `mixed` with bleeding edge (shipfastlabs/pun#112). PHPStan's exclusions (generators, `$$name`,
`extract()`, `include`, `eval`, by-reference and `global` variables keep `mixed`) are not ported.
`crates/pun-analyse/tests/bleeding_edge_static_variables.rs` covers it against PHPStan 2.3.5.

## A function another file declares too

`statement/function_like/function.rs` `Function::analyze()`: a declaration that lost its name to another file's
analyses its body with its own metadata from mago-codex's `shadowed_functions` instead of reporting
`DuplicateDefinition` and skipping it (shipfastlabs/pun#194). A duplicate in one file is still reported and skipped.

## Object shapes built without template keys

`reconciler/assertion_reconciler.rs` and `external/protocol.rs` build their `TObjectWithProperties` with an empty
`template_keys`, the field mago-codex's "Object shape keys that name a template" patch adds (shipfastlabs/pun#148):
an intersected shape and a decoded one carry no keys that name a template.

## Conjunction holders drop a no-op guard

`utils/conditional.rs` `conjunction_holders()`: a holder is not built when its guard's type after its side is true is
the type it had before (`$count` stays `mixed` while `!is_numeric($count) || ...` is true), as
ConditionalExpressionHolderRecipe::evaluate() drops a condition that does not change its expression's type. Such a
guard held on every path, so after a false `(A || B) && (C || D)` the holder narrowed the other group as if it were
false too (shipfastlabs/pun#202). `crates/pun-analyse/tests/conjunction_falsey_disjunctions.rs` covers it against
PHPStan 2.3.5.

## Loop passes keep only the entry's conditional holders

`statement/loop/mod.rs` analyzes each later pass of a loop body from the previous pass's end, and
`BlockContext::forget_iteration_conditions()` in `context/variable_scope.rs` now drops, at the start of each pass,
the conditional holders the loop's entry did not have. PHPStan starts each pass from the entry scope joined with the
back edge, and ScopeOps::mergeVariableHolders() keeps only the holders both edges have. The pass kept the holders its
body built: `if ($piece === '(') { $depth++; }` left "`$depth` is 0 where `$piece` is not `'('`", which the next
pass's else branch applied again, so `$depth` stayed 0 and `$piece === ')' && $depth > 0` was always false. A foreach
assigns its value once, before the passes, so the holder survived every pass; a guard the loop never assigns kept it
too. The foreach's own key-value holders come from the entry and stay.
`crates/pun-analyse/tests/foreach_iteration_conditions.rs` covers it against PHPStan 2.3.5.

## A property's PHPDoc type that does not fit its native type

`resolver/property.rs` `decide_property_type()`: a real property's PHPDoc type governs its reads and writes only when
it is a subtype of the native type, after null is removed from the PHPDoc type of a property whose native type cannot
hold it; otherwise the native type does, as PHPStan's
[`TypehintHelper::decideType()`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Type/TypehintHelper.php#L78)
decides. It replaces `object_phpdoc_outside_native()`, which did so only for object PHPDoc types on a named-object
native type. Upstream fell back to the native type only for a few shapes (a native object type with no object in the
PHPDoc type, a native `void` or `array`), so Lunar's `/** @var null|Collection<TaxBreakdown> */ public ?TaxBreakdown
$taxBreakdown` read as the collection, also right after a `TaxBreakdown` was assigned (shipfastlabs/pun#198). As in
`decideType()`, null is also removed from the bound of a PHPDoc that is a lone template, through a chain of templates
(`TypeCombinator::containsNull()`), an explicit PHPDoc `never` governs, a PHPDoc that was only `null` (also `T of null`)
gives the native type, and the PHPDoc
governs when both types are callable (callables, callable strings, arrays with a callable conjunct, `Closure`, objects
whose class has `__invoke`). The comparison resolves a template to its bound (the comparator does), resolves a native
`parent` in the declaring class first, and rejects an integer (alone, in `numeric` or as a template bound) where only a
float is native, a coercion the comparator accepts and `FloatType::isSuperTypeOf()` does not (`fits_native()`). `DeclaredProperty::declared_type_impl()` and
`resolver/static_property.rs` `find_static_property_in_class()` use it. A PHPDoc type with aliases, references, conditional or derived types
still governs uncompared, and so does one on a native `parent` that has no parent class where it is declared (a
trait). Not ported: PHPStan's widening of a native union with its members that do not overlap the PHPDoc type (`/**
@var int */ public int|string $x` reads as `int|string`), a PHPDoc `callable-array` on a native callable, which
Mago builds as a list shape without the callable conjunct, and a template bounded by `null` inside a union (`T of
string|TNull`, `TNull of null`), which `containsNull()` counts as null member by member.
`crates/pun-analyse/tests/property_phpdoc_native.rs` and `phpdoc_outside_native.rs` cover it against PHPStan 2.3.5.

## A property fetch one branch lacks after the join

`context/variable_scope.rs` `merge_variable_scope_types()` drops a property fetch holder (`$a->b`, `$a?->b`) that some
continuing branch lacks, as it already drops offset holders. A method call that invalidates the receiver removes the
holder in that branch, and
[`MutatingScope::mergeWith()`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Analyser/MutatingScope.php)
keeps it with Maybe certainty, which `getType()` does not read, so the property's declared type applies. The join kept
the other branch's narrowing instead: after `if ($job->status !== 'failed') { $job->finish(); }`, `$job->status` stayed
`'failed'` and the next `=== 'failed'` was always true (shipfastlabs/pun#163). A property assigned in only one branch
is read from its declaration too, as PHPStan does.
`crates/pun-analyse/tests/branch_property_invalidation.rs` covers it against PHPStan 2.3.5.

## array_key_exists() narrowing of the key

`assertion.rs` `add_possible_key_argument_type()`: as ArrayKeyExistsFunctionTypeSpecifyingExtension, a non-constant
key is narrowed to the array's key type, with its string form when the key may be a string (`int` adds a numeric
string). Upstream also added `float` and `bool`, since PHP casts them to an offset, so a mixed key read the array back
with `bool|float|int|string` and `$byCode[$row['code']]` was a possibly invalid key (shipfastlabs/pun#241).

## A remembered function call narrowed by a disjunction

`expression/call/function_call.rs`: the assertions remembered for a function call are applied clause by clause, each
clause the union of its alternatives' narrowings, as `apply_method_call_assertions()` already does for a method call.
The loop flattened the clauses, so `in_array(strtolower($scheme), ['http', 'https'], true)` narrowed the call to
`'http'` and then to `*NEVER*`, and a later `strtolower($scheme) === 'https'` was always false
(shipfastlabs/pun#259). PHPStan keeps the narrowed call's type (`'http'|'https'` for `trim()`).
`crates/pun-analyse/tests/remembered_call_in_array.rs` covers it against PHPStan 2.3.5.

## A false file check is not remembered

`expression/call/function_call.rs`: a remembered `is_dir()`, `is_file()` or `file_exists()` call that an earlier
condition narrowed to `false` keeps its declared `bool`, as PHPStan's `MutatingScope::isSpecifyExpressionTypeNoop()`
does not specify these calls as `false` (the path may be created in between). In the race-safe
`! is_dir($d) && ! @mkdir($d, 0700, true) && ! is_dir($d)`, the second `! is_dir($d)` was always true
(shipfastlabs/pun#261). A `true` result and any other function's `false` are still remembered.
`crates/pun-analyse/tests/file_check_false_noop.rs` covers it against PHPStan 2.3.5.

## The falsey side of `preg_match()` keeps its subject

`formula.rs` `get_base_formula()`: the formula of a `preg_match()` or `preg_match_all()` call carries a synthetic
clause, as `get_preg_match_comparison_formula()` gives `preg_match() === 1`, so its negation is a disjunction.
PHPStan's `PregMatchTypeSpecifyingExtension` specifies the subject (`non-empty-string` for a pattern that cannot match
an empty string) only in the truthy context. The negated `IsType(non-empty-string)` subtracted nothing from a
`string`, but on the false branch of `$value === '' || preg_match('/x/', $value)` the subject was already
`non-empty-string` there and became `*NEVER*` (shipfastlabs/pun#260). The `$matches` of the falsey context still come
from the call's falsy assertions.
`crates/pun-analyse/tests/preg_match_falsey_subject.rs` covers it against PHPStan 2.3.5.

## array_filter() with a function's disjunctive assertion

`invocation/array_filter.rs`: a function callback's assertions on one parameter (`@assert-if-true
=non-empty-string|Stringable $filename`) form one disjunction, unless all are negations, as
`invocation/post_process.rs` `resolve_invocation_assertion()` builds them for a call. Each member became its own clause
before, so `array_filter($paths, is_readable(...))` asserted `non-empty-string` and `Stringable` together and gave
`array{}`. `crates/pun-analyse/tests/fixtures/coverage/array-filter-function-callbacks` covers it against PHPStan 2.3.5
(shipfastlabs/pun#263).

## Arithmetic with a benevolent union operand

`expression/binary/arithmetic.rs` `benevolent_operand()`: `+`, `-`, `*` and `/` with an operand that is a benevolent
union (`strtotime()`'s `(int|false)`, `hrtime(true)`'s `(float|int<1, max>)`) give a benevolent union, as
`InitializerExprTypeResolver::resolveCommonMath()` returns `TypeUtils::toBenevolentUnion()` of the result when either
side is a `BenevolentUnionType`. `strtotime($entry['start']) + ($entry['days'] * 86400)` was the plain `float|int`, so
passing it to `date()` was reported (shipfastlabs/pun#245).
`crates/pun-analyse/tests/fixtures/coverage/benevolent-mixed-builtins` covers it against PHPStan 2.3.5.

## Finally forgets what only the try body asserted

`statement/try.rs`: the finally block's context is cloned from the try body's end, and the throw-point, catch and exit
scopes merged into it carry only variable types. Its clauses and remembered call results
(`stable_method_call_assertions`) therefore stayed those of the try body's end, so after
`if (! is_file($image)) { throw ...; }` a later `is_file($image)` in finally was `true` and `if (is_file($image))`
always true, where PHPStan's finally scope joins every throw point's scope and reads `bool`. When anything besides the
try body's end enters finally, it now keeps only the clauses and remembered calls the statement's entry already had
(shipfastlabs/pun#264). `crates/pun-analyse/tests/finally_throw_points.rs` covers it against PHPStan 2.3.5.

## A branch assignment unties a variable from the statement's entry

`statement/if.rs`: after an `if`, a variable that a branch assigned but whose merged type did not change (`?int`
assigned an `int` stays `int|null`) loses the clauses the statement's entry knew about it. They were dropped only
through `remove_descendants()` when the type changed, so `$isFallback = $isFallbackAllowed && $stored === null;
if ($isFallback) { $stored = 60; }` still tied `$isFallback` to `$stored === null`, and after `if ($stored === null)
{ return 0; }` `! $isFallback` was reported as always true (shipfastlabs/pun#262). PHPStan's
`MutatingScope::assignVariable()` drops a conditional expression that depends on the assigned variable.
`crates/pun-analyse/tests/reassigned_dependency.rs` covers it against PHPStan 2.3.5.

## A union of keys written into a constant shape in a foreach

`expression/assignment/array_assignment.rs` `writes_every_key()`: upstream counts a write through a foreach variable as
writing every key of its union. As ConstantArrayType::setOffsetValueType(), a union of keys written into a constant
shape leaves each key optional, so `$v = []; foreach ($ks as $k) { $v[$k] = 1; }` with `$k` `'a'|'b'` is
`array{}|array{a?: 1, b?: 1}`, and a foreach over a constant list too long to unroll (17 entries or more) gives optional
keys, not required ones. Into an array that is not a constant shape (`array<string, mixed>`), a foreach variable's keys
still count as written, which the constant-foreach boundary fixtures rely on.
`crates/pun-analyse/tests/fixtures/coverage/foreach-union-key-writes/` compares the types with PHPStan 2.3.5.
`statement/loop/foreach.rs` `unroll_array_mutations()` unrolls a sealed keyed constant array too, not only a list, as
tryProcessUnrolledConstantArrayForeach does for any constant array of up to 16 entries: `foreach (['category' => ...,
'plan' => ...] as $param => $allowed) { $selected[$param] = ...; }` sets both keys.

## Ternary remainder of a string without the empty string

`expression/assignment/mod.rs` `ternary_assignment_conditions()`: as TypeCombinator::remove(), a possibly empty string
arm minus the other arm's `''` is `non-empty-string`. `$n = is_array($s) ? $s['name'] : ''` with `name: string` then
records that `$n` being a `non-empty-string` proves the truthy arm, so `if ($n === '') { continue; }` leaves `$s` an
array, as in PHPStan. `crates/pun-analyse/tests/fixtures/coverage/ternary-empty-string-remainder/` compares the types.

## Template bounds that are array shapes

`invocation/template_inference.rs` `open_shapes()`: TemplateTypeTrait::inferTemplateTypes() infers the input when the
bound's isSuperTypeOf() is not `no`, and a PHPDoc shape bound is maybe a supertype of a shape with more keys. Both bound
checks of `infer_templates_from_input_and_container_types()` compare the input against the bound with each sealed shape
given an open `array-key => mixed` tail, so `@template T of array{id: int}` called with `array{id: 1, name: 'x'}` infers
that input instead of falling back to the bound, and `list<T>` keeps the argument's rows. A missing or mistyped bound key
still fails the check. `crates/pun-analyse/tests/fixtures/coverage/template-shape-bounds/` compares the inferred types
and the errors of a missing and a mistyped key with PHPStan 2.3.5.

## Remembered static calls

`utils/expression/mod.rs` `get_remembered_static_method_call_id()` gives a `Name::method()`, `self::`, `static::` or
`parent::` call an id, the class as written (its resolved name, or the keyword), `::`, the method and the arguments'
part of `remembered_arguments()`, and `expression/call/static_method_call.rs` remembers the call under it when every
method it calls is without side effects, as TypeSpecifier::callIsNotPure() treats a StaticCall like a MethodCall, an
instance method's `parent::method()` too. A check on such a call narrowed only that expression before: `Html::to($c) !== null` left a later
`Html::to($c)` `string|null`. A write to an argument forgets it through `remembered_call_reads()`, as for function
calls; a call on a class-string variable keeps no id, and PHPStan does not remember it either.
`narrow_remembered_call()` in `expression/call/mod.rs` is the narrowing by the remembered assertions that function
calls, method calls and static calls share. `crates/pun-analyse/tests/remembered_static_calls.rs` covers it against
PHPStan 2.3.5, and `StrictComparisonOfDifferentTypesRuleTest::testRememberedPossiblyImpureValues` at level 4 leaves
`gaps.txt`.

## Benevolent template bounds

`invocation/template_inference.rs` `infer_templates_from_input_and_container_types()` builds the bound of a bare
template from the input's members that no member of the container absorbed, with `TUnion::from_vec()`, which drops
the benevolent flags. PHPStan's `TemplateTypeTrait::inferTemplateTypes()` binds the template to the received type
itself, so the bound keeps both ignore flags when the input is benevolent and every member is left: `max(0, $a + $b)`
with mixed operands is `(array|float|int)`, which passes to an `int` parameter, where it was `array|float|int`. A bound
of only some members stays a plain union, as PHPStan's filtered `TypeCombinator::union()` is.
`crates/pun-analyse/tests/benevolent_template_bounds.rs` covers it against PHPStan 2.3.5.

## Templates inferred from an empty array

`invocation/template_inference.rs` `infer_templates_from_input_and_container_types()` infers a template from an empty
array input (an `array<TValue>` or `iterable<TValue>` container) as PHPStan's explicit never, where it was Mago's
implicit never. PHPStan's `ConstantArrayType::getIterableKeyType()` and `getIterableValueType()` return
`new NeverType(true)` for `[]`, and `UnresolvableTypeHelper` only reports an implicit never. `new Box()` with an
optional `iterable<TValue> $items = []`, like Laravel's `new Collection`, is `Box<*NEVER*>`, and passing
`[3 => new Box()]` to `array_values()` or a `@template` function no longer reports `argument.unresolvableType`.
A user function's template return resolved to that explicit never ends the statement, as in PHPStan
(`firstKey([])` with `@return K`). `invocation/return_type_fetcher.rs` keeps a built-in function's resolved return
the implicit never it was when that never is the accepting explicit kind and the built-in's own declared return is
not `never` (a callback's nonaccepting `exit()` through `call_user_func()` still terminates): PHPStan reads built-ins from `functionMap.php`,
which is not generic where Mago's prelude is, so `array_rand([])`, `max([])` and `array_reduce([], ...)` stay
reachable.
`crates/pun-analyse/tests/empty_generic_arguments.rs` covers it, with `value-of<T>` controls that still report and a
user function and `array_rand([])` for reachability, against PHPStan 2.3.5.

## A string function's literal result narrows its argument

`assertion.rs` `string_function_argument_assertions()`: as IdenticalNarrowingHelper does for `substr()`, `strtolower()`,
`ucfirst()`, their `mb_` forms and the other functions it lists, `f($x) === 'literal'` with a non-empty literal and a
string argument narrows `$x` to `non-empty-string`, or `non-falsy-string` when the literal is. A strict `in_array()`
over a literal array specifies `$needle === $item` per item (InArrayFunctionTypeSpecifyingExtension), so
`in_array(strtolower($x), ['http', 'https'], true)` narrows `$x` the same way. An argument `$a['k'] ?? ''` narrows its
left side and sets the key on a shape, when the right side is ruled out (TypeSpecifier::create() for a coalesce).
`crates/pun-analyse/tests/fixtures/coverage/string-function-literal-narrowing/` compares the types with PHPStan 2.3.5.

## `@var` docblock expansion resolves `$this` and `static` in class scope

`utils/docblock.rs` `get_docblock_variables()` expanded `@var` types with `self_class` set and
`static_class_type: StaticClassType::None`, so `$this` and `static` inside `@var` tags such as
`/** @var MorphTo<Model, $this> */` stayed unexpanded (`$this($this)`) instead of resolving to the enclosing class's
`$this` (`$this(Application)`). That caused return-type mismatches against `@return MorphTo<Model, $this>` and left
an unexpanded `$this` inside the receiver's type parameters on subsequent chained calls (`shipfastlabs/pun#325`).
`get_docblock_variables()` now passes `StaticClassType::Object(get_this_type(...))` when inside a class-like scope,
matching PHPStan and preserving class template parameters and `$this` identity even on final classes.
`crates/pun-analyse/tests/morph_to_this.rs` covers it against PHPStan 2.3.7.

## A foreach key over an array with a mixed key parameter

`statement/loop/mod.rs` `analyze_iterator()`: an array whose key parameter is mixed (`array<mixed, mixed>`, as
`is_array()` narrows `mixed` to) iterated `mixed` keys, so `$name.': '` in the loop body reported
`binaryOp.invalid`. As PHPStan's `ArrayType::getIterableKeyType()`, a mixed key parameter now iterates as the
benevolent `(int|string)`; precise keys, iterables and a non-iterable `mixed` iterator are unchanged.
`crates/pun-analyse/tests/foreach_mixed_key.rs` covers it, with `array<string, mixed>` and plain `mixed` controls,
against PHPStan 2.3.5.

## Spreading an iterable with a mixed key

`expression/array.rs` `handle_variadic_array_element()`: an unpacked `iterable<V>` or `Traversable<V>` has a mixed
key, which failed the array-key check and was skipped, so `[...$roles]` was `array{}` and `collect([...$roles])`
inferred `Collection<*NEVER*, *NEVER*>`. As PHPStan's `InitializerExprTypeResolver::getArrayType()`, which degrades
the literal to a general array with the iterable's key, a mixed key now becomes `array-key`, so the literal is
`array<V>` and a generic built from it infers `(int|string)` keys and `V`. `crates/pun-analyse/tests/spread_iterable.rs`
covers it, with int-keyed, string-keyed and wrong-callback controls, against PHPStan 2.4.0.

## `int ** int` ranges and the benevolent `(float|int)`

`expression/binary/arithmetic.rs` `integer_power_result()`: an int raised to a non-negative int range was `int`,
and to anything else `int|float`, so `intdiv($a, 10 ** $place)` reported `argument.type`. As PHPStan's
`ExponentiateHelper::exponentiate()` and `IntegerRangeType::exponentiate()`, a range on either side (the other a
range or a constant) raises the lower bounds and the upper bounds to an int range unless one is a float, and an
empty range is never (the `**` pair is no longer marked invalid for it); an exponent of 0 gives `1` and of 1 the
base; anything else is the benevolent `(float|int)` (`benevolent_power()`, also used by `pow()` in
`plugin/libraries/stdlib/math/pow.rs`). `crates/pun-analyse/tests/integer_power.rs` covers it, with a negative
exponent range and a float base as controls, against PHPStan 2.4.0.

## `&` keeps its range inside a loop

`expression/binary/arithmetic.rs` `determine_numeric_result()`: inside a loop an operation with a plain `int`
operand returned `int` before the operator was looked at, so `chr(octdec($x) & 0xFF)` in a `for` reported
`argument.type`. PHPStan keeps `$x & 0xFF` as `int<0, 255>` in a loop, and a non-negative operand bounds `&`, so
it cannot grow between iterations: `&` now skips that shortcut. Other operators keep it.
`crates/pun-analyse/tests/loop_bitwise_and.rs` covers it, with `|` and `>>` in a loop as controls, against PHPStan
2.4.0.

## An arrow function with a void body returns `void`

`statement/function_like/mod.rs` `analyze_function_like()`: an arrow function's inferred return came from
`handle_return_value()`, which records a void value as `null`, so `fn ($p) => $this->voidMethod($p)` was
`Closure(string): null` and did not match a `Closure(string): void` parameter. As PHPStan's `ClosureTypeResolver`,
which reads the body's `getKeepVoidType()`, the arrow function now records its body's keep-void type when that
has an actual `void` arm (a raw `mixed` keeps the value type, as `ExpressionResult::getKeepVoidType()` does).
`crates/pun-analyse/tests/arrow_void_return.rs` covers it, with a `null` body, a nullable call and a declared
`?int` return as controls, against PHPStan 2.4.0.

## A false `!in_array()` is the call's truthy context

`formula.rs` `negate_or_synthesize()` built the else branch of `if (! in_array($n, $h, true))` by negating the
negation of the call's clauses. Pun's `in_array()` provider (`crates/pun-analyse/src/rules/in_array.rs`) makes the
haystack non-empty only in the truthy context, as InArrayFunctionTypeSpecifyingExtension does, so that assertion has
no negation and the round trip lost it. The negation of `!in_array(...)` is now the call's own formula.
`crates/pun-analyse/tests/in_array_haystack.rs` covers it, with the falsey branches that keep the haystack as it was,
against PHPStan 2.4.0.

## A conjunction holder whose offset guard does not narrow

`utils/conditional.rs` `conjunction_holders()` dropped a no-op condition only when the guard was a stored local, so
`if (! $hex && $spec[1] !== '1') return;` kept a holder "`$spec[1]` is `string` makes `$hex` true" for an offset no
local held yet. Any later `$spec[1]` type is a `string`, so the holder fired on the false edge of `if ($hex)`, made it
unreachable and left `$hex` true. As `ConditionalExpressionHolderRecipe::evaluate()` reads the expression's scope
type, the check now reads the guard through `reconciler::get_scope_type_for_key()`, which falls back to the offset or
property path's value. `crates/pun-analyse/tests/conjunction_offset_guard.rs` covers it, with a `$s === null` guard
that still narrows, against PHPStan 2.4.0.

## A match on a coalesce applies each arm to the coalesce itself

`expression/match.rs` `MatchAnalyzer::analyze()` applied an arm's condition to the original subject only for a
`gettype()`/`get_class()` subject or boolean-literal arms, so a subject with no expression id such as
`$address['type'] ?? ''` was narrowed only through the synthetic `$-tmp-match-` variable, and a `'num'` arm left
`?array` nullable. MatchHandler specifies each arm as `$subject === $condition` on the subject itself, so a coalesce
subject now always takes its original subject assertions: an arm other than the default proves the left side is set.
`crates/pun-analyse/tests/match_coalesce_subject.rs` covers it, with the default's own arm as a control, against
PHPStan 2.4.0.

## Calling a Closure that may be impure forgets `$this`'s properties

`invocation/post_process.rs` `clear_object_property_narrowings()` cleared `$this->` narrowings only for an impure
method on `$this` or a fiber suspension, so `$this->pruned = false; $expression($path);` kept `false` and
`! $this->pruned` was reported always true. As FuncCallScopeEffectsHelper::applyCallScopeEffects() invalidates
`$this` (requireMoreCharacters) for a ClosureType with impure points inside a class, a callable target whose
signature is a non-pure Closure now clears them too; a plain `callable` and a `pure-Closure` keep them, and readonly
roots stay preserved. `crates/pun-analyse/tests/call_closure_invalidation.rs` covers it against PHPStan 2.4.0.

## An object argument escapes only to a callee with side effects

`invocation/post_process.rs` `clear_object_property_narrowings()` treated every object argument as escaping, and a
method call on `$this` as `$this` escaping, so `$this->resolvePath($this->context, 'x')` (a private method returning
a string) wiped the unrelated `$this->data` narrowing. ArgumentsHandler::processArgs() invalidates an object argument
only when the callee's hasSideEffects() is yes. `callee_has_side_effects()` ports that: a method by
`method_has_side_effects()`, a function when it returns void, is declared impure or is reflected with side effects,
and never a closure, which has no callee reflection there. `crates/pun-analyse/tests/call_argument_invalidation.rs`
covers it, with a void method on `$this` as a control, against PHPStan 2.4.0.

## A call's throw point takes the scope from before the call's invalidation

`invocation/post_process.rs` `post_invocation_metadata()` recorded a call's `variable_throw_scopes` after
`clear_object_property_narrowings()`, so a catch after `$this->pending = []; try { $this->collect(); }` saw
`$this->pending` as its declared `list<string>` and missed `booleanAnd.alwaysFalse` and `notIdentical.alwaysFalse`
on `$this->pending !== []`. MethodCallHandler and FuncCallHandler build the throw point on the scope after the
arguments and before the call invalidates what it may change, so the throw scopes now come from a snapshot taken
before the clearing. `crates/pun-analyse/tests/catch_throw_scope.rs` covers it, with a property assigned the tokens as
a control, against PHPStan 2.4.0.

## Isset narrows the key of every offset in the chain

`assertion.rs` (`Construct::Isset`): upstream adds `$key: InArray(<possible keys>)` only for the outermost offset of
`isset($a[$key])`. PHPStan's `DefaultNarrowingHelper::createIssetTruthyChainTypes()` walks the whole chain, so
`isset(self::WIDTHS[$type][$size])` also narrows `$type` to the keys of `self::WIDTHS`, and the read after it no
longer reported `offsetAccess.notFound`. Each variable key in the chain now gets the same assertion under the same
conditions; the false branch still narrows no key. `crates/pun-analyse/tests/nested_isset_keys.rs` covers it, with a
false-branch and a literal-inner-key control, against PHPStan 2.3.5.

## The subject of `instanceof Name` keeps its native type

ImpossibleInstanceOfRule with `treatPhpDocTypesAsCertain: false` reads `$scope->getNativeType($node->expr)`, and the
native lane had no type for that subject in two cases:

- `native.rs` `before_expression()` dropped the native locals at every `instanceof`. An `instanceof` whose class is a
  name (which the analyzer does not walk) is now a supported shape, so its subject records a native type. The
  `instanceof` itself still has no native value (`binary_type()` finds none for the class), so the native locals end
  after it as before.
- `native.rs` `parameter_types()` gave no native parameters to a function or method whose body is a single
  `return`, because `scanner/assertion_inference.rs` infers `if_true_assertions` for it and `supported_function()`
  rejects conditional assertions. Those inferred assertions tell callers about the arguments and do not change the
  parameters inside the body, so `parameter_types()` now accepts them (`assertions_inferred`); explicit
  `@phpstan-assert-if-true` tags are still rejected, and `function_continuation()` and `function_return_type()` are
  unchanged.

`crates/pun-analyse/tests/dead_code.rs` (`instanceof_reads_native_types_when_phpdoc_types_are_not_certain`) covers
both, with a PHPDoc-typed subject as the control, against PHPStan 2.3.5.

## The receiver of a nullsafe method call keeps its native type

NullsafeMethodCallRule with `treatPhpDocTypesAsCertain: false` reads the called-on native type, and `native.rs`
`before_expression()` dropped the native locals at every `?->` call, so a receiver such as an `Item $item` parameter
had no native type. An argument-less `?->name()` call is now a supported shape, as an argument-less `->name()` call
is: its receiver records a native type. The call itself still has no native value (`after_expression()` finds none),
so the native locals end after it as before.

`crates/pun-analyse/tests/dead_code.rs` (`comparisons_calls_and_flow_read_native_types_when_phpdoc_types_are_not_certain`)
covers it, with a receiver typed by a `@return` tag as the control, against PHPStan 2.3.5.

## A run without multi-expression clauses

`settings.rs` adds `multi_expression_clauses` (default `true`). `statement/mod.rs` drops every context clause that
names more than one expression before each statement when it is `false`. Such a clause, like
`$clauses !== [] || $elseBody !== null`, is Mago's form of PHPStan's conditional expression holders: a later
`$clauses === []` resolves it to `$elseBody !== null`. PHPStan applies those holders to the PHPDoc scope only
(`MutatingScope::processConditionalExpressionsAfterSpecifying()`), so after that `else` it dumps `array` for `dumpType()`
and `array|null` for `dumpNativeType()`. pun-lint reads its native facts from an analysis of the source with blanked
docblocks, which sets the flag `false`; `pun analyse` keeps the default.
`crates/pun-lint/tests/rector/RecastingRemovalRector/Oracle/disjunction_native_scope.php.inc` covers it against
Rector 2.9.2, with a direct guard and an early return on `||` as the controls.
`crates/pun-analyse/tests/disjunction_holders.rs` checks the PHPDoc scope against PHPStan 2.3.5.

## array_map() prices its callback for each array of a union

`plugin/libraries/stdlib/array/array_map.rs` `callback_invocations()`: the callback was priced only for a single array
argument, so for `array{}|array{home?: array{cents: int}, locker?: array{cents: int}}` `get_return_type()` found no
callback result, and the stub's `array<K, U>` gave `array<'home'|'locker'|int<0, max>, int>`. PHPStan's
ArrayMapFunctionReturnTypeExtension maps each constant array of the union. The callback is now priced with the values
of every array in the union, so each maps on its own (`array{}|array{home?: int, locker?: int}`).
`crates/pun-analyse/tests/isset_union_offset_loop.rs` covers it, with a single shape and a list as controls, against
PHPStan 2.3.5.

## A foreach refines its array from writes below the current entry

`statement/loop/foreach.rs` `assignments_only_target_current_entry()`: the loop rewrote the iterated array's value
type from `$rows[$index]` only when the body assigned that entry itself, so `$rows[$index]['order'] = [$index]` left
`order` optional after the loop, as the loop's widening merged it with the entry type. PHPStan's ForeachHandler
rewrites the value type from the `$rows[$key]` dim fetch whatever the body wrote below it, so a target rooted at the
current entry now keeps the refinement. `expression/assignment/mod.rs` `assign_to_expression()`: a write without an id
recorded no loop assignment target, so `$rows[] = ...` beside an entry write did not stop the refinement; an append now
records the array appended to, and an offset whose key has no id records its root variable.
`crates/pun-analyse/tests/foreach_entry_offset_write.rs` covers it, with appends to the iterated array and below the
entry and a whole-entry write as controls, against PHPStan 2.3.5.

## Trait templates bound by `@use` in an inline `@var` tag

`utils/docblock.rs` `get_docblock_variables()` now passes each `@var` type through `trait_context_templates()` (made
`pub(crate)` in `statement/function_like/mod.rs`). With `@use MakesRows<Apple>`, an inline `@var list<TRow>` in the
trait's method body kept `TRow of object`, so `return new Box($rows)` was reported against the bound `Box<Apple>`
return type. PHPStan resolves the inline tag with the using class's template type map, as it does the method's own
PHPDoc (shipfastlabs/pun#346). `crates/pun-analyse/tests/trait_use_templates.rs` covers it, with a `@var` of another
class and an unbound use as controls, against PHPStan 2.3.5.

## A list written at a computed offset stays a list only when the offset is known

`expression/assignment/array_assignment.rs` `update_array_assignment_child_type()`: a write to a list at a
non-literal int offset kept the list, so `$items[$index] = new Item(...)` after `$items[$index]` was read in a
`for` loop left `list<Item>`, and `array_values($items)` was reported as `arrayValues.list` (shipfastlabs/pun#266).
PHPStan's `AssignHandler::produceArrayDimFetchAssignValueToWrite()` keeps the list only when the written offset fetch
is already in scope, through `shouldKeepList()` (`$array[$i + 1]` after `$array[$i]`, `array_key_first()`,
`array_key_last()`, `array_search()`, and `count($array) - N` on a non-empty list), and otherwise drops it for any
offset but `0`. `written_offset_is_known()` reads that from the block context before `assign_to_expression()` forgets
the written offset fetch, and passes it down as `offset_is_known`; every other caller of `assign_to_expression()`
passes `true`, which keeps the previous behavior. `crates/pun-analyse/tests/fixtures/coverage/list-offset-write` covers
it, with an unknown offset, a read offset, the next offset, `array_key_last()` and `count() - 1`, against PHPStan
2.3.5.
`artifacts.rs` `offset_write_holder_types` keeps the written array's type before the write, by the root expression's
span, since `expression_types` holds the type after it: pun-lint's AddParamFromDimFetchKeyUseRector port reads it, as
Rector reads `$list` in `$list[$key] = 3` before the assignment, so it still types `$key` as `int` for a list.

## A foreach that exits on a bad value narrows its array

`statement/loop/foreach.rs` `narrow_by_loop_exits()`: a loop that checks every value and returns or throws on a bad one
(`foreach ($values as $value) { if (! is_string($value)) { return; } }`) kept `array<string, int|string>` after the
loop, so passing the array on reported `argument.type` (shipfastlabs/pun#256). PHPStan's ForeachHandler rewrites the
iterated array with the union of the value variable's types at the body's end and at each `continue` (with a key
variable, `$array[$key]` unless the value variable is narrower, and the key type from the key variable), when no `break`
leaves the loop, neither variable is reassigned in the body, and the array is a non-constant array. The rewrite applies
to a foreach over a variable or property with plain key and value variables, not by reference; the loop now tracks its
assignment targets for it, and a body that writes the iterated array is left to the entry rewrite of
`assignments_only_target_current_entry()`. `crates/pun-analyse/tests/fixtures/coverage/foreach-exit-narrowing` covers it
against PHPStan 2.3.5, with `throw`, `return` and `exit`, a key, a narrowed key, a property, a list and a nullable
value; `break`, `continue`, a check on some values only, reassigned value and key variables, a shape and an `iterable`
keep their type; a by-reference value and a write to the array keep their existing rewrites.

## An `isset()` or `??` entry on a template-keyed array is marked as one of the template's keys

`reconciler/simple_assertion_reconciler.rs` `reconcile_has_array_key()` and `reconcile_has_nonnull_entry_for_key()`
mark the known entry they add to a keyed array whose key type holds a template with mago-codex's
`UnionFlags::TEMPLATE_KEY_OFFSET` (`template_key_offset()`), so the combiner does not add the entry's literal key to the
template key when the branches merge (shipfastlabs/pun#255; see mago-codex's PATCHES.md). pun-analyse's type
conversion (`crates/pun-analyse/src/rules/types/convert.rs`) leaves a marked entry's key out of the key type too, so
inside `if (isset($data['kind']))` the array reads `non-empty-array<TKey, mixed>&hasOffsetValue('kind', mixed~null)`.
`crates/pun-analyse/tests/fixtures/coverage/coalesce-template-key` covers it against PHPStan 2.3.5.

## A constructor's readonly property types carry into instance methods

`statement/class_like/method.rs`, `statement/class_like/mod.rs`, `statement/return.rs` and `artifacts.rs`: PHPStan's
`ClassMethodHandler` merges a constructor's end scope with the scope of each of its `return` statements, and
`MutatingScope::rememberConstructorScope()` keeps the types of the `$this->...` fetches whose properties are all native
readonly (`isReadonlyPropertyFetch($expr, true)`), so a readonly property with a broad native type (`Closure`, `array`)
reads with the constructor parameter's PHPDoc type in instance methods. Pun read the native type
(shipfastlabs/pun#252). A class with a constructor and a non-static readonly property, its own or inherited, now
analyses its static methods, then the constructor, then its instance methods and hooks, the same order the
`property_initialization_observations` setting already used. `return.rs` records the constructor's `$this->...`
locals at each `return` (`AnalysisArtifacts::constructor_return_locals`); `remember_constructor_scope()` joins them
with the end scope when the body can complete, keeps a fetch present in every exit whose chain
(`$this->inner->value`) is readonly at each step, and stores the result in
`AnalysisArtifacts::constructor_readonly_properties`, which each instance method seeds its locals with. Nothing is kept
below PHP 8.1 or for a class with custom serialization (`__sleep()`, `__serialize()`, `__unserialize()`, or
`Serializable` with an `unserialize()`; PHPStan's `classHasCustomSerialization()` does not list `__wakeup()`), and a
constructor that always throws keeps nothing. A mutable property keeps its declared type. Pun does not port the other
expressions `rememberConstructorExpressions()` keeps (`class_exists()`, `function_exists()`, constant fetches) or the
native expression types.

`expression/assignment/property_assignment.rs`: the comparator's replacement for a literal assigned to a property of
its type (`5` for `int`) widened the memoized `$this->count` to `int`; PHPStan keeps `5`, which the remembered
constructor types (`0|5` after an early return) depend on.
`crates/pun-analyse/tests/fixtures/coverage/readonly-constructor-scope` covers a readonly property, a `readonly class`,
a mutable control, an early return, an always-throwing constructor, every serialization method, an inherited
`unserialize()`, a promoted parent property, a nested readonly fetch and a call before the read against PHPStan 2.3.5.

## `is_string()` of a plain `callable`

`reconciler/simple_assertion_reconciler.rs` `intersect_string()`: a plain `callable` narrowed by `is_string()` is
`callable-string`, as PHPStan's `TypeCombinator::intersect()` of `callable` and `string` gives, so `(bool) $callable`
is `true`. Upstream gave a derived `string&callable` intersection, which Pun describes as `mixed`. A callable with a
signature keeps the derived intersection. A string assertion passes only an explicit non-falsy accessory
(`has_non_falsy_accessory()`), so `is_callable()` of a string gives `callable-string`, not
`callable-string&non-falsy-string`; the `did_remove_type` check counts a callable assertion as truthy, since the
assertion no longer passes the implied guarantee. `reconciler/macros.rs` builds its sample callable string without
an explicit accessory. `external/protocol.rs` encodes `TString::is_truthy_implied` as flag bit 7 and decodes it, so
a callable string round-trips.
`crates/pun-analyse/tests/callable_string_intersections.rs` covers it against PHPStan 2.3.5 at level 9.

## Failed instance property reads

`expression/access/property_access.rs`: a property read that no receiver arm resolves is an `ErrorType`, not
`null`, as PHPStan's
[`PropertyFetchHandler::composeResult()`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Analyser/ExprHandler/PropertyFetchHandler.php)
returns when it finds no property reflection. Here that means an undeclared property on a final class without
`__get`, or a receiver that is not an object. Upstream gave such a read `null`. That made `$user = $this->user;
if ($user === null) { return; }` always true, so `pun analyse` reported `identical.alwaysTrue` and
`deadCode.unreachable` there. `pun lint --fix` also removed the guard and everything after it through
`lint/dead-code/no-always-true-if` (shipfastlabs/pun#34). A read where some arm resolves the property keeps that
type with no `null` added, as PHPStan does. A nullsafe or null receiver still adds `null`, as before.

`resolver/property.rs` marks with `has_invalid_selector` a dynamic selector whose own type, before the string
coercion `resolve_member_selector()` applies, has no constant strings by `observations.rs`'s `constant_strings()`
(`resolver/selector.rs`'s `dynamic_constant_names()` is empty)
(`$this->$n` with `$n = 1`, `'name'|null`, a template bounded by `'name'|null`, or a template bounded by a template
bounded by `'name'`), and the read adds `mixed` for it:
composeResult() reads a name that getConstantStrings() does not cover as `MixedType`. A nullsafe fetch on a receiver that is only `null` stays `null`,
as NullsafePropertyFetchHandler returns it before reading the name. Assignments keep reading `has_invalid_path`
alone.

The same holds on a class that is not final, an abstract class, an interface and an `#[AllowDynamicProperties]` class:
PHPStan has no property reflection there either, so its read is `ErrorType` too. `resolver/property.rs` still marks
those `has_possibly_defined_property`, which assignments and `artifacts/editor.rs` read, but the read no longer adds
`mixed` for it; upstream read them as `mixed`. Upstream's `allows_dynamic_properties()` shortcut in
`resolver/property.rs`, which resolved any name on an `#[AllowDynamicProperties]` class as `mixed`, now applies only
to writes, so such a read reaches the same ErrorType path. `expression/binary/null_coalesce.rs` now specifies such a failed read
on the isset-success edge of `??` too (see "Property fetches after `??`"), keeping its ErrorType: with a nullable
receiver (`?Open $o`), the isset reconciliation of `$o` dropped the stored fetch, and the right-hand edge's `null`
was then its only value, so `$v = $o->missing; if ($v === null)` read as always true and `no-always-true-if` removed
the guard (`skip_undefined_property_nullable_coalesced.php.inc`).

A read now resolves a dynamic name only through those constant strings (`dynamic_constant_names()`), as
`resolver/method.rs` already calls one: `__benevolent<'name'|int>` reads `name`, `U of T&'name'` and `T&'name'` read
`name`, and `T&Foo::class` reads `$Foo`, where the coerced selector cast `int` to a string, lost the intersection
member, and read `mixed`. Assignments keep the coerced selector. A nullsafe fetch on a receiver that is only `null`
returns `null` before the name resolves, so `$null?->{$string}` is `null`, not `mixed`.

Not changed: Pun's AccessPropertiesRule port (`crates/pun-analyse/src/rules/types/access.rs`) reports
`property.notFound` only for an identifier name, while PHPStan also reports it for each constant string of a dynamic one.

Not changed: on a class with `__get` and no `@property` tag for the name, PHPStan also gives `ErrorType`, but the read
stays `mixed` here. Mago's prelude gives `stdClass` a `__get`, so that path cannot tell a universal object crate
(`stdClass`, Larastan's `Request` and `Optional`, `universalObjectCratesClasses`), which PHPStan reads as `mixed`, from
any other class with `__get`.

`crates/pun-analyse/tests/fixtures/instance-property-reads` and `instance-property-reads-open` cover it against
PHPStan 2.3.5, and `RemoveAlwaysTrueIfConditionRector/Oracle/skip_undefined_property.php.inc`,
`skip_undefined_property_open_class.php.inc` and `skip_undefined_property_nullable_coalesced.php.inc` cover it against
Rector 2.9.2.

## Dynamic property names in fetch ids and assignments

`utils/expression/mod.rs` `get_member_selector_id()`: a `->{'name'}` selector whose string matches PHPStan's identifier
pattern gets the id `name`, so `$this->{'name'}` and `$this->name` are one memoized expression, as
[`Printer::pObjectProperty()`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Node/Printer/Printer.php#L95)
prints both. Method calls share the selector id, as they share the printer. The pattern runs through `pcre2`, as
upstream's `preg_match()` does, so `Cargo.toml` adds the `pcre2` dependency the workspace already locks.

`context/block.rs` `remove_descendants()` and `filter_clauses()`: reassigning an expression also drops the locals and
clauses whose id uses it inside a dynamic name (`var_references_dynamic()`), as
[`ScopeOps`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Analyser/ScopeOps.php#L828)
invalidates every expression that contains the reassigned one. `$o->{$n->key} = 7; $n->key = 'b'; $o->{$n->key}`
read the remembered `7`. A name that reads an array element is still remembered after that element is written when
the element has no memoized type of its own (`$holder->{$keys['k']} = 7; $keys['k'] = 'b'; $holder->{$keys['k']}` reads
`7` where PHPStan reads `string`): the write reaches `assign_to_expression` without dropping the locals that use its
base in a dynamic name, which PHPStan's `AssignHandler` invalidates.

`expression/assignment/property_assignment.rs` `analyze()`: a write whose name is an expression (`$this->$name`,
`$this->{'name'}`), or whose holder does not surely have a real property of that name (no resolved property, or a
mixed, null, ambiguous or possibly defined path, or a member reached through `__get`/`__set` without a documented
property, which `resolver/property.rs` now flags as `has_undocumented_property`), memoizes exactly the assigned type, as
[`AssignHandler`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Analyser/ExprHandler/AssignHandler.php#L1658)'s
fallback calls `assignExpression($var, $assignedExprType)`. It memoized `mixed` joined with the assigned type, so
`$this->$name = 5; $this->$name` read `mixed` where PHPStan reads `5`, and `$open->extra = 2` on a class without the
property read `mixed` where PHPStan reads `2`. `$either->count = 6` on `Open|\stdClass` read `int` where PHPStan reads
`6`, because `stdClass` only maybe has the property.

A name built by concatenation or interpolation (`$this->{'a' . 'b'}`, `$this->{"x$n"}`), or a string literal that is
not an identifier (`$this->{'a-b'}`), has no expression id, so its write is still not remembered. `crates/pun-analyse/tests/fixtures/dynamic-property-names` covers the rest against
PHPStan 2.3.5.

## A `@property` tag over a real property

`resolver/property.rs` `resolve_declared_property()` and `DeclaredProperty::declared_type_impl()`: a `@property*` tag
applies to a real, reachable property of the same name as PHPStan's
[`PhpClassReflectionExtension`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Reflection/Php/PhpClassReflectionExtension.php#L481)
and [`PhpPropertyReflection`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Reflection/Php/PhpPropertyReflection.php#L109)
apply it. The tag and the class it counts as declared by come from one walk, a port of
`AnnotationsPropertiesClassReflectionExtension::findClassReflectionWithProperty()` (`find_annotation()`): the class's
own tags, then its traits in `use` order (a tag on a trait counts as declared by the class-like that uses it), then
its parent, then its interfaces; upstream took the tag from `magic_property_ids`, which the populator fills visiting
traits in hash order. The tag applies only when its declaring class is at least as close to the accessed class as
the property's declaration, by `ClassReflection::getClassHierarchyDistances()` (`class_hierarchy()`, over
`collect_traits()`, which stops at a cyclic hierarchy), and not when a non-public property is accessed inside its
declaring class. A property from a trait counts at the trait, as `findPropertyTrait()` does, or, when an ancestor
already uses the trait, at the ancestor closest to the root that uses it, which PHP keeps as the declaring class; the
scope is compared with the class that uses the trait. Upstream applied any tag, so `Base`'s `@property 'base' $p`
overrode `Child`'s own `/** @var 'child' */ public string $p`. The tag's readable type governs reads when it fits the
native type (mixed when there is none); otherwise the native type and the tag are decided as
`TypehintHelper::decideType()` decides a native type and its PHPDoc: null is removed from the tag when the native type
cannot hold it, a tag that still does not fit gives way to the native type (`fits_native()`, which also rejects an
integer where only a float is native), and a native union adds back each member that cannot overlap the result
(`add_native_union_members()`: `@property Narrow|null` over `public Wide|Other $p` reads as `Narrow|Other`). A `@property-write` tag alone reads as `never`. A
`@property-write` type that differs from the readable type governs writes as it is, unless it is `never`; otherwise
writes take the read type. Not ported: which trait a property comes from as BetterReflection merges it (parent first,
then traits in `use` order with aliases resolved, the innermost declaring trait) and `ObjectType`'s second resolution
on the ancestor that declares the result, so a trait an ancestor also uses, two traits declaring the property, or a
trait used through `class_alias()` can still apply a tag PHPStan does not, or the reverse; and, in the union step, an
`iterable` member next to a class tag that is not iterable (the comparator lets `iterable` overlap any non-final
class) and a tag naming a `@phpstan-type` alias, compared before it is expanded.
`crates/pun-analyse/tests/property_annotation_over_real.rs` covers it against PHPStan 2.3.5.

## A key that might not exist reads as its value

`utils/expression/array.rs`: a read of an optional key of an array shape by a literal key (`$flags['a']` on
`array{a?: bool, b: bool}`, in `handle_array_access_on_keyed_array()`), by a union of literal keys (`$flags[$key]`
with `$key` of `'a'|'b'`), or of an optional element of a list shape (`$pair[1]` on `list{0: int, 1?: string}`, in
`handle_array_access_on_list()`) added `null` to the value's type, beside upstream's possibly undefined key issue,
which Pun does not report. PHPStan's
[`ConstantArrayType::getOffsetValueType()`](https://github.com/phpstan/phpstan-src/blob/95d9e8b0578ebf75439a3744a845ef25417028fa/src/Type/Constant/ConstantArrayType.php#L1288)
gives the value's type and leaves the missing key to `NonexistentOffsetInArrayDimFetchRule`'s `offsetAccess.notFound`,
so the `null` reported errors PHPStan does not (`booleanAnd.leftNotBoolean`, `if.condNotBoolean`,
`booleanNot.exprNotBoolean`, `method.nonObject`, `argument.type`, `return.type`, `plus.leftNonNumeric`,
`foreach.nonIterable`, and a second `offsetAccess.notFound` on `$nested['outer']['inner']`) and hid an
`identical.alwaysFalse` on `=== null`. The three reads keep the value's type, still marked possibly undefined, as a
read by a general key already did. The branches behind `strict_array_index_existence`, which Pun does not set, keep
the `null`. `crates/pun-analyse/tests/fixtures/coverage/optional-keys` covers it against PHPStan 2.3.5 at level 8, with
`booleansInConditions` and `numericOperandsInArithmeticOperators`.

## Closure-this type from a function provider

`plugin/provider/function.rs` adds `FunctionReturnTypeProvider::get_parameter_closure_this_type()` (`None` by default),
PHPStan's `FunctionParameterClosureThisExtension`; `plugin/registry.rs` asks the function providers for it with
`get_function_parameter_closure_this_type()`; and `plugin/context.rs` exposes `ProviderContext::source_file()`.
`invocation/analyzer.rs`, where a closure argument's `$this` is bound: a provided type wins over the parameter's
`@param-closure-this`, and also scopes the closure to its class, since the closure is bound to an instance of it. Pun's
Pest extension types `$this` in `test()`, `it()`, `describe()` and the hooks as the test case `tests/Pest.php` binds
(shipfastlabs/pun#97). `crates/pun-analyse/tests/pest.rs` covers it against PHPStan 2.3.5 with
pest-plugin-phpstan 5.4.1.

## Mixin properties need dynamic properties

`resolver/property.rs` `find_property_in_class()`: an instance property of a `@mixin` is looked up only when the class
allows dynamic properties (`allows_dynamic_properties()`, a port of PHPStan's
`ClassReflection::allowsDynamicProperties()`: `__get()`, `__set()` or `__isset()`, `#[AllowDynamicProperties]`,
`stdClass`, a `@phpstan-require-extends` class that allows them, or PHP below 8.2). `ClassReflection::hasInstanceProperty()`
asks the properties extensions, the mixin one included, under that condition only, so a read of `@mixin Source`'s
`$total` on a class without `__get()` is `ErrorType` and `property.notFound`, where Mago gave it the mixin's type with a
"might not exist" warning (shipfastlabs/pun#371). `crates/pun-analyse/tests/extended_mixins.rs` covers it against
PHPStan 2.3.5.

## A receiver keeps its template arguments for an inherited method

`resolver/class_template_type_collector.rs` `collect()`: for a method an ancestor declares, the receiver's templates are
bound to the receiver's own arguments, where Mago bound them to `mixed` and the template replacer turned that into the
bound. `$this->map(fn ($item) => $item)` in `Sub<T> extends Base<T>` types `$item` as `T`, as PHPStan does, and not as
`T`'s bound. mago-codex's "A class's `mixed` template argument stays `mixed`" needs it.
`crates/pun-analyse/tests/fixtures/coverage/mixed-template-argument` covers it against PHPStan 2.3.5.

## A loop joins the array shapes of its passes into one

`statement/loop/mod.rs` `combine_loop_types()` sets `CombinerOptions::merge_array_shapes` when both passes hold array
shapes, so a variable that gains keys in a loop is one shape with optional keys, as `MutatingScope::generalizeType()`
builds it, while the shapes of branches stay apart (mago-codex's "A union of array shapes keeps its members",
shipfastlabs/pun#248). Without it, `$options['why']` after a loop that writes `quiet` and `why` together would be known
to exist where PHPStan reports `offsetAccess.notFound`.

`utils/expression/array.rs` `get_array_target_type_given_index()`: an offset of an array whose value type has
`UnionFlags::OVERSIZED_ARRAY_VALUE` reads as a benevolent union, as `IntersectionType::getOffsetValueType()` reads an
`oversized-array`.

`invocation/return_type_fetcher.rs`: `call_user_func()` checks every method of `array{Base, 'exposed'|'hidden'}`, the
one shape that two callable arrays now make, for its visibility.
`crates/pun-analyse/tests/fixtures/coverage/array-shape-unions` covers it against PHPStan 2.3.5.

## Templates declared by array keys

An array literal passed to `array<K of string, Closure(Box<K>): mixed>` types each closure by its own key, as PHPStan
2.4's ArrayHandler does (shipfastlabs/pun#298). `AnalysisArtifacts::array_passed_to_type` now holds the array type, and
`expected_value_type()` in `invocation/arguments.rs` takes the item's key: a key outside the bound expects nothing.
`utils/expression/array.rs` reads an offset of such an array with `TKeyedArray::specialize()`, and
`invocation/template_inference.rs` infers from its bound form, as `ArrayType::inferTemplateTypes()` does. So do a write,
`+`, a spread and the arguments a function's return type provider reads: what comes out of such an array has no
template. An entry that `isset()` or `array_key_exists()` adds has the value type at its key.
`crates/pun-analyse/tests/array_key_templates.rs` covers it against PHPStan 2.4.1.

## Benevolent values of an array literal without constant keys

`expression/array.rs`: `ArrayCreationInfo::push_value()` records the value of an item the literal keeps no known key
for together with the members of a benevolent one, and the literal's value type is benevolent when every member of it
comes from a benevolent value (mago-codex's `keep_benevolence()`). Only the members were kept, so `[$id => __('Item')]`
was `non-empty-array<string, array|string>` and the collection `mapWithKeys()` built from it was rejected as
`Collection<string, string>` (shipfastlabs/pun#377).

`invocation/template_inference.rs` joins the values of a shape or a list with `combine_union_types()` before it infers
the value template from them: `add_union_type()` keeps the flags of either input, so
`['a' => __('Item'), 'b' => 1]` gave the benevolent `(1|array|string)` where PHPStan has the plain `1|array|string`.
Type/PunBenevolentArrayValuesTest.json in pun-analyse's larastan-types fixtures checks both against PHPStan 2.4.1 with
Larastan 3.16.0.

## Calls an earlier condition narrowed

`artifacts.rs` adds `AnalysisArtifacts::remembered_calls`, the spans of the function, method and static method calls
whose type comes from an earlier condition on the same call; `expression/call/mod.rs`, `function_call.rs` and
`static_method_call.rs` set it where they apply that condition's assertions. PHPStan's `Scope::hasExpressionType()`
answers yes for these calls, and `ImpossibleCheckTypeHelper::isSpecified()` then lets a type check on one decide
nothing, so `is_array($this->find($key))` after an earlier `if (is_array($this->find($key)))` is not reported
(shipfastlabs/pun#261). `crates/pun-analyse/tests/fixtures/coverage/remembered-check-arguments` covers it against
PHPStan 2.3.5.

## Receivers, generators and callback parameters

`crates/pun-analyse/tests/fixtures/coverage/receivers-and-callbacks` covers these against PHPStan 2.3.5.

- `resolver/class_name.rs`, `resolver/static_method.rs`: `static` returned from `$object::create()` is the object's
  class, as from `$object->create()`. It stays `static` for `$this` and for an object that is itself `static`
  (`ResolutionOrigin::Object::is_static`).
- `statement/function_like/mod.rs`, `resolve_closure_like_type()`: the generator of `fn () => yield $value` returns
  `void`, as `ClosureTypeResolver` has it.
- `statement/function_like/mod.rs`, `add_parameter_types_to_context()`: a closure parameter declared `?string` keeps its
  `null` when the callable it is passed for takes a `string` (`MutatingScope::intersectButNotNever()`).

## An assigned condition too large to negate

`expression/assignment/mod.rs` `handle_assignment_with_boolean_logic()`: `$v = <condition>` adds `!$v || <clause>` for
each clause of the condition, and `$v || <clause>` for each clause of its negation. `negate_or_synthesize()` answers a
condition it can neither negate nor build again from the negated expression (both give up over the complexity
thresholds) with one wedge, which says nothing, and mago-algebra's `disjoin_clauses()` leaves a wedge side out, so
`$v || wedge` was the clause `$v`: the variable always true. Every later branch then took the condition's facts for
granted, where the variable is false too. After
`$both = $date === null && ($a || $b ? $box->width > 0 || $box->open : $box->width > 0)` (11 clauses whose sizes
multiply to 26,244, over the `negation_complexity` of 4,096), `$date` was `null` in the `else` of `if ($both)` and
after it, and `$date !== null` was reported as `notIdentical.alwaysFalse`. The negation now leaves a wedge out, as
`unchanged_clause()` in `statement/if.rs` does for the discriminators of an `if`, so nothing is known where the
variable is false: PHPStan's answer for a conjunction. The next section has the conditions PHPStan narrows there.
This is upstream's code, not an earlier patch.
`crates/pun-analyse/tests/fixtures/coverage/assigned-condition-negation` covers it against PHPStan 2.3.5 at level 8.

## The sides of an assigned condition too large to negate

`formula.rs` `clauses_by_side()`, `expression/assignment/mod.rs` `handle_assignment_with_boolean_logic()`: where the
condition of `$v = <condition>` is too large as a whole, the variable's branches take the clauses of its sides. Both
sides of a false `||` are false and both sides of a true `&&` are true, as PHPStan specifies them, and `!` swaps the
two. A side that is still too large is split again, or gives nothing. Upstream knew nothing where the variable was
false, and nothing at all after `$v = !(<condition>)`, whose formula is the negation: after
`$missing = $date === null || ($a || $b ? $box->width > 0 || $box->open : $box->width > 0)` and
`if ($missing) return;`, `$date->format()` was reported as `method.nonObject`. A side that assigns what another one
tests (`short_circuit_assignment_types`) is not split.
`crates/pun-analyse/tests/fixtures/coverage/assigned-condition-sides` covers it against PHPStan 2.3.5 at level 8.

## Equal class names are always identical

`expression/binary/utils.rs` `is_always_identical_to()`: a class name literal (`X::class`, `self::class`) counts as the
constant string it is, as PHPStan's `ConstantStringType` with its class-string flag. So `self::class === Base::class`,
`Base::class === Base::class` and `'App\Base' === Base::class` are `true` (and `identical.alwaysTrue`), where only plain
string literals were compared before and these stayed `bool`.
`crates/pun-analyse/tests/fixtures/coverage/class-name-identity` covers it against PHPStan 2.3.5
(shipfastlabs/pun#448).

## Concatenation and `(string)` give PHPStan's string accessories

`expression/binary/concat.rs`, `resolve_concat_type()` ports PHPStan 2.3.5's
`InitializerExprTypeResolver::resolveConcatType()` for one pair of sides:

- `''` on one side gives the other side's `toString()`, so `$int . ''` is `decimal-int-string`.
- Two sides of constant strings give every combination, up to 128.
- Any other pair gives one string with the accessories both sides guarantee. It is a `numeric-string` when the left side
  is numeric (or `''`) and the right side appends only digits: a non-negative integer, or constants that match
  `#^\d+$#`. After an integer, any numeric constant without a leading `-` counts.

Each concat node reads the types of its own two sides. Upstream folded the flattened chain from the left, which gave
`$a .= $b . $c` the type of `($a . $b) . $c`.

`to_string_type()` and `get_operand_strings()` are `Type::toString()`. An integer uses `TInteger::to_string_type()`. A
float is `numeric-string&uppercase-string`, and `0.0` is `'0'|'-0'`. A `class-string` stays one, a `callable-string`
loses the callable accessory, and a template type gives its bound's strings. These callers share them:

- `expression/unary.rs`, the `(string)` cast.
- `expression/composite_string.rs`, which concatenates the `toString()` of each part as `InterpolatedStringHandler` does.
- `plugin/libraries/stdlib/string/strval.rs`, which Pun registers for `StrvalFamilyFunctionReturnTypeExtension`. It
  returned duplicate and unmerged members for a union.

`crates/pun-analyse/tests/fixtures/coverage/concat-accessories` covers it against PHPStan 2.3.5 at level 8.

## The type of the spaceship operator

`expression/binary/spaceship.rs` `get_spaceship_type()`: `$a <=> $b` is PHPStan's
`InitializerExprTypeResolver::getSpaceshipType()`. With constant scalar values on both sides (literals, `bool` as `true`
and `false`, `null`, a literal class string, a template's bound), up to 128 pairs, it is the union of their comparisons
by PHP 8's `zend_compare()` rules: numeric strings compare as numbers, an int or float with a non-numeric string as
strings, `null` with a string as `''`, `null` and booleans with anything else as booleans, and `NAN` on either side
gives `1`. Otherwise it is `int<-1, 1>`, whatever ranges the operands have; a `never` operand gives `never`. Upstream
gave `-1|0|1`, or `1`, `0` or `-1` when its range checks decided the outcome, so `int<5, 10> <=> int<0, 3>` was `1`
where PHPStan has `int<-1, 1>`, and `1.5 <=> 1` was `-1|0|1` where PHPStan has `1`; after
`if (($high <=> $low) === 1)` Pun reported `identical.alwaysTrue`. A float compared with a non-numeric string is spelled
by `concat.rs`'s `php_float_string()`. The range checks still report their redundant comparisons. `crates/pun-analyse/tests/fixtures/coverage/spaceship-types` covers it against PHPStan 2.3.5
(shipfastlabs/pun#429).

## PHPDoc tags phpdoc-parser rejects, in inline docblocks

`context/mod.rs` `get_parsed_docblocks()` and `statement/function_like/mod.rs` (the declared `@phpstan-assert` tags)
parse with mago-codex's `scanner::parse_phpdoc()`, which leaves out the tags phpdoc-parser rejects (see mago-codex's
PATCHES.md, "PHPDoc tags phpdoc-parser rejects"). PHPStan drops `/** @var A|B&C $x */` and keeps the assigned
`null`, where Pun read `A|(B&C)`. `crates/pun-analyse/tests/fixtures/coverage/phpdoc-mixed-composites` covers it
against PHPStan 2.3.5 (shipfastlabs/pun#427).

## The type of a catch variable

`statement/try.rs` `catch_variable_type()`: a catch variable holds the clause's classes without those of the clauses
above it (TryCatchHandler's `TypeCombinator::remove($catchType, $pastCatchTypes)`), intersected with Throwable
(`MutatingScope::enterCatchType()`). A catch no throw point reaches keeps its own classes when the clauses above catch
all of them, as TryCatchHandler's dead catch scope does. The two steps go through the reconcilers of `!instanceof` and
`instanceof`. Upstream assigned the clause's valid classes, or Throwable when none was valid. So a caught interface was
not a Throwable (`argument.type` when passed on as one), and a non-exception class was left out (Throwable when it stood
alone) where PHPStan has `NotAnException&Throwable`, or `*NEVER*` for a final class or an enum.
`reconciler/negated_assertion_reconciler.rs`: removing Exception from Throwable leaves Error, and the other way round
(`ObjectType::tryRemove()` with `UnionType::EQUAL_UNION_CLASSES`), keeping the other members of an intersection. This
types a Throwable catch below an Exception one. `crates/pun-analyse/tests/fixtures/coverage/catch-variable-type` covers
it against PHPStan 2.3.5 (shipfastlabs/pun#443).

## An unknown class leaves the method to the other members of an intersection

`resolver/method.rs` `with_intersection_candidates()`: where the first class of an intersection is unknown
(`Missing&Throwable`, a caught class of a package that is not installed), the method is still looked up on the other
members, as `IntersectionType::getMethod()` does, so `$e->getMessage()` is `string`. Upstream stopped at the unknown
class and gave `mixed`; it already looked further when the unknown class came second.
`crates/pun-analyse/tests/fixtures/coverage/catch-variable-type` covers it against PHPStan 2.3.5.

## Call scopes of a static call with a variable name

`observations.rs` `begin_static_call()` and `expression/call/static_method_call.rs`: a static method call is observed as
an instance one (`begin_call()`/`finish_call()`), so a requested static call with a variable method name
(`self::$name(...)`) gets a scope per constant string. `self::`, `static::`, `parent::` and a class name are no
evaluated receiver, so the variable selector is stored at the call's entry (`store_selectors()`), where `after()` stores
an instance call's right after its receiver. An evaluated receiver is known by its span without parentheses, as the class
resolver analyses it (`(new Foo())::$name()`). Pun checks the call against each of those methods, as
`CallStaticMethodsRule` does. `crates/pun-analyse/tests/fixtures/coverage/static-dynamic-method-names` covers it
against PHPStan 2.3.5 (shipfastlabs/pun#437).

## A key array_key_exists() ruled out

`reconciler/simple_negated_assertion_reconciler.rs` `reconcile_no_array_key()`: in the false branch,
ArrayKeyExistsFunctionTypeSpecifyingExtension intersects the array with `ArrayType(mixed, mixed)->unsetOffset($key)`. So a
generic array's `mixed` or `array-key` key type (PHPStan's `ArrayType` takes `array-key` as mixed) becomes `mixed~$key`,
and reading that key is `offsetAccess.notFound`. With mixed values the intersection is that second array, so only the last
excluded key is left and the values are implicit mixed; other values add the key to the earlier exclusions. Upstream left
the key type as it was.
`crates/pun-analyse/tests/fixtures/coverage/array-key-exists-missing-key` covers it against PHPStan 2.3.5
(shipfastlabs/pun#466).

## A pair of shapes the combiner keeps apart ends the scope join

`context/variable_scope.rs`, `merge_variable_scope_types()`: the reduction of sealed keyed-array pairs replaced a pair
with what `combine()` made of it and visited the same slot again. When `combine()` keeps both, such as
`array{Fin, 'zz'}` and the same shape narrowed to callable by `is_callable()` (`Fin` final, without a `zz()` method), it
spliced both back and never ended. A pair `combine()` does not merge into one shape now stays as it is.
`crates/pun-analyse/tests/fixtures/coverage/callable-numeric-checks` covers it (shipfastlabs/pun#447).

## A match on a function call narrows the call's arguments

`expression/match.rs`, `analyze()`: a subject without an expression id, such as `count($arr)`, gets a synthetic variable
that holds its value, and the arm conditions narrowed only that variable. PHPStan's `MatchHandler` specifies each arm
as `$subject === <condition>` on the subject itself, so `match (count($arr)) { 0 => …, 1 => … }` narrows `$arr` as
`count($arr) === 1` does in an `if`. A function call subject now takes the path `get_class()` and `gettype()` already
took: each arm also applies the formula of `<subject> === <condition>` read from the real subject. The formula reads the
call without analysing it again, so a subject with side effects is still evaluated once.

`get_condition_subject()` gives `match (++$i)` and `match (--$i)` no condition subject, so they get the synthetic
variable too. The increment has the id of `$i`, so each arm analysed `++$i === <condition>` again and `$i` was `2` in
the arms of `$i = 0; match (++$i) { … }`, where PHPStan has `1`. PHPStan does not narrow `$i` by the arms either: after
`function f(int $n)`, `$n` is `int` in each arm of `match (++$n)`.
`crates/pun-analyse/tests/fixtures/coverage/match-call-subjects` covers it against PHPStan 2.3.5 at level 9
(shipfastlabs/pun#433).

## Specialising a class from its ancestor is public

`template_arguments.rs` re-exports `reconciler/assertion_reconciler.rs` `specialize_from_ancestor()`, which gives a generic
class named without type arguments the ones its ancestor carries, as an `instanceof` does. pun-analyse's `filter()`
narrowing uses it: `Collection<int, Gen<int>>` filtered by `instanceof GenChild` is `Collection<int, GenChild<int>>`.
`crates/pun-analyse/tests/fixtures/larastan-types/Type/PunCollectionFilterInstanceofTest.json` covers it.

## A static call on an Eloquent builder binds `static` to that builder

`resolver/static_method.rs` and `invocation/analyzer.rs`: a static call on an Eloquent builder that finds its method
on the query builder through `@mixin` binds `static` and `$this` to the builder the call names, unless the builder
declares that method itself. It needs `Settings::mixin_receiver_binding`, which is on with the laravel extension.
Larastan's stub drops the Eloquent builder's `@mixin` of the query builder, and its
EloquentBuilderForwardsCallsExtension reflects each query builder method the builder lacks as an
EloquentBuilderMethodReflection of the called builder. The resolved method keeps the query builder as the object it
was found on, so the expander rebinds the `$this` the query builder pre-bound (`allow_mixin_static_rebind`) in the
`@param-closure-this $this` of a `macro()` closure, which is that builder. `Type/PunEloquentBuilderMacroThisTest` in
`crates/pun-analyse/tests/fixtures/larastan-types` covers it against PHPStan 2.3.5 with Larastan 3.14.0
(shipfastlabs/pun#477).

## `new` gives an unresolved class template its bound

`expression/instantiation.rs` follows PHPStan 2.3.5's `NewHandler::exactInstantiation()` without the
`unresolvedTemplateArguments` toggle (or outside a function-like body): a class template that neither the
constructor's arguments nor a default resolve is the template's bound (`GenericTypeTemplateTraverser`,
`ClassReflection::typeMapToList()`), where upstream left a placeholder that any type accepts, or `mixed` for a child
class's constructor. An unbounded template is PHPStan's explicit `mixed`, so `new Id()` is `Id<mixed>` and isn't
accepted for an `Id<Foo>` at level 9. This covers a class without a constructor too. Only a named class takes it, not
`new static` or `new $class`.

A bound that names the class's other templates reads their arguments, in declaration order: `TI of Iterator<TKey, TValue>`
is `Iterator<string, mixed>` when an argument makes `TKey` `string` and nothing resolves `TValue`. A template whose bound
is a callable or a class-string is `mixed`, because `TemplateTypeFactory::create()` has no template type for those
(`generics.notSupportedBound`). `template_arguments.rs` `resolve_to_bounds()` is `pub(crate)` for this.

As `TemplateTypeTrait::inferTemplateTypes()` does, an inferred type that the bound doesn't surely accept resolves the
template only with its members that the bound accepts (`int|string` of `int|string|object` for `TKey of array-key`),
or not at all (`new Box($mixed)`, a `Generator<mixed, ...>` for `Generator<TKey, ...>`), so it takes the bound too.

`expression/assignment/mod.rs` marks a `new` that is the right side of a property assignment
(`NewAssignedToPropertyVisitor`, `context/mod.rs` `new_assigned_to_property`). When its arguments resolve none of the
class's templates, they stay placeholders, as PHPStan takes the property's type there.

`crates/pun-analyse/tests/fixtures/receiver-template-parameters/new-bounds.php` covers it against PHPStan 2.3.5 at
levels 5 and 9 (shipfastlabs/pun#436).

## An assertion on a variadic parameter narrows each argument

`invocation/post_process.rs` `resolve_invocation_assertion()` and `variadic_arguments()`: an `@phpstan-assert`,
`@phpstan-assert-if-true` or `@phpstan-assert-if-false` on a variadic parameter asserts the type of each argument the
parameter takes, as `TypeSpecifier::specifyTypesFromAsserts()` does. Upstream asserted only the first. A conditional
assertion's other context gets each argument's negation too, because PHPStan negates expression by expression; negating
the formula of all the arguments narrows none. CallToFunctionParametersRuleTest::testBug8389 covers it at levels 0 and
9 (shipfastlabs/pun#499).

## `$t::class` on a template without a class bound is `class-string<T>`

`resolver/class_constant.rs`: `$t::class` on a template `T` whose bound is mixed resolved no class name, so the fetch
was mixed. PHPStan's TemplateTypeTrait::toClassConstantType gives it `class-string<T>` (pun-analyse adds the
`literal-string` accessory every dynamic `::class` fetch carries).
`Functions/CallToFunctionParametersRuleTest::testBug7823` in `crates/pun-analyse/tests/fixtures/rules` and `levels`
covers it against PHPStan 2.3.5 at levels 0, 5 and 9 (shipfastlabs/pun#508).

## What a callable's parameters infer gives way to every other bound

`invocation/template_inference.rs`: PHPStan's CallableType::inferTemplateTypesOnParametersAcceptor makes what a callable
argument's parameters infer lower bound types, and TemplateTypeMap::getTypes() reads a lower bound only for a template
nothing else inferred. Mago added such a bound beside the others, so `T` of `pass(callable(T): void $sink, T $value)`
given a `callable(string): void` and an `int` was `int|string`, where PHPStan has `int`. `InferenceOptions` now marks
inference inside a callable argument's parameters (`callable_parameter`), and the bounds it inserts sit two
appearance depths below the others, which `get_relevant_bounds()` leaves out beside a shallower one.
`crates/pun-analyse/tests/fixtures/coverage/callable-parameter-lower-bound` and
`Functions/CallToFunctionParametersRuleTest::testVaryingAcceptor` in `crates/pun-analyse/tests/fixtures/rules` cover it
against PHPStan 2.3.5 (shipfastlabs/pun#510).

## `static` in a mixin's type arguments is the object a property is read on

`resolver/property.rs`: a property found through `@mixin Foo<static>` was localized to the mixin's type arguments, and
the `static` among them kept the class or trait that declared the mixin, so `$u->a` on a class using a trait with that
mixin was `static(FooTrait)`. The localized type is now expanded with the receiver as the static class, as PHPStan's
CalledOnTypeUnresolvedPropertyPrototypeReflection::transformStaticType() does.
`Properties/AccessPropertiesRuleTest::testTraitMixin` in `crates/pun-analyse/tests/fixtures/rules` covers it against
PHPStan 2.3.5 (shipfastlabs/pun#512).

## Unpacking only `array{}` into `array_push()` leaves the array as it was

`invocation/post_process.rs`: PHPStan's FuncCallScopeEffectsHelper::getArrayFunctionAppendingType() appends the value
types of an unpacked constant array, and `array{}` has none, so `$a = []; array_push($a, ...[]);` keeps `$a` as
`array{}`. Mago took the stub's `@param-out` (`list<*NEVER*>`), and `empty($a)` was no longer always falsy. When every
appended argument of `array_push()` or `array_unshift()` is an unpacked `array{}`, the array keeps its type.
`array_unshift()` renumbers integer keys even then, so an array with a known one keeps the stub's type.
`Variables/EmptyRuleTest::testBug6974` and `testBug6974TreatPhpDocTypesAsCertain` in
`crates/pun-analyse/tests/fixtures/levels` cover it against PHPStan 2.3.5 at levels 1 and 4 (shipfastlabs/pun#514).

## Narrowing an assigned nullsafe receiver proves it assigned

`merge_short_circuit()` (`context/non_nullability.rs`) joins the scope before `($board = find())?->m()` with the scope
after it, so `$board` is Maybe defined, as in PHPStan's `NullsafeMethodCallHandler`. It now also lists such a nullable
variable in `possibly_undefined_variable_ids`, as the other joins do. The reconciler then makes it defined when a truthy
call narrows its null away, as `MutatingScope::specifyExpressionType()` does. A variable whose type has no null
(`$x?->m($value = 1)`) is not listed, because the reconciler would read it as nullable.
`crates/pun-analyse/tests/fixtures/coverage/nullsafe-receiver-assignments` covers it (shipfastlabs/pun#505).

## A negated assertion on a member does not make its object null

An `@phpstan-assert-if-true` or `@phpstan-assert-if-false` on `$a->b` or `$a?->b` also asserts that `$a` is not null
(`add_access_base_assertions()` in `invocation/post_process.rs`). The call's other outcome negated that fact on its own
when the member had no assertion a formula negates: an equality assertion (Laravel's `filled()` declares
`!=null|''`), or a nullsafe method call, which has no expression id. `!filled($a->b)` then made `$a` null. In those cases
the object now gets an identity assertion, which formulas do not negate. Otherwise the negation stays "`$a` is null, or
the member is not the type". `crates/pun-analyse/tests/fixtures/coverage/assert-member-objects` covers it
(shipfastlabs/pun#502).

## A `SimpleXMLElement`'s undeclared properties are its child elements

`resolver/property.rs` `resolve_simplexml_property()`: PHPStan's SimpleXMLElementClassPropertyReflectionExtension reads
every property a `SimpleXMLElement` (or a subclass) doesn't declare as `__benevolent<Class|null>`; upstream Mago gave
`mixed`, so a comparison such as `$xml->a->b == 1` went unreported. A declared property keeps its own type, and writes
are unchanged. `Operators/InvalidComparisonOperationRuleTest::testRule` in `crates/pun-analyse/tests/fixtures/levels`
and `crates/pun-analyse/tests/fixtures/coverage/simplexml-element-property` cover it against PHPStan 2.3.5 at level 2
(shipfastlabs/pun#526).

## A `SimpleXMLElement` is a number in arithmetic, and an offset of a benevolent union is benevolent

`simplexml_number()` in `expression/binary/arithmetic.rs` gives a `SimpleXMLElement` operand, with a child element's
possible null, as `float|int`, benevolent as the operand is (ObjectType::toNumber()). Unary `+` and `-` use it too;
`-$xml->a` was `0`, from the null alone. `utils/expression/array.rs`: an offset read of a benevolent union stays
benevolent, as in BenevolentUnionType::getOffsetValueType(), so `$xml->a[0]->b` is not a property of a possible null.
`crates/pun-analyse/tests/fixtures/coverage/simplexml-element-values` covers both against PHPStan 2.3.5 at level 9.

## `array_key_exists()` leaves implicit mixed key and value types

`reconciler/simple_assertion_reconciler.rs` `implicit_mixed_parameters()`: PHPStan's
ArrayKeyExistsFunctionTypeSpecifyingExtension intersects the array with `array<mixed, mixed>`, whose implicit mixed
types replace an explicit one, so `array<mixed>` narrowed by `array_key_exists()` is described without `<mixed>`. An
array with a narrower key, such as `array<string, mixed>`, keeps its explicit types
(`crates/pun-analyse/tests/fixtures/coverage/array-key-exists-mixed`, against PHPStan 2.3.5 at level 9).
pun-analyse's `restore_metadata()` keeps those types on an array that holds an offset.
`Functions/CallToFunctionParametersRuleTest::testBug7156` in `crates/pun-analyse/tests/fixtures/rules` covers it
against PHPStan 2.3.5 (shipfastlabs/pun#528).

## Writing a key to `array|null` keeps the key

`expression/assignment/array_assignment.rs` `update_type_with_key_values()`: the `null` alternative became
`array{key: value}`, and combining it with a general array that has the same key written dropped the key, so
`array|null` lost `hasOffsetValue()`. A general array alternative already covers that shape, so `null` is left out
beside one. `Variables/UnsetRuleTest::testBug3391` in `crates/pun-analyse/tests/fixtures/rules` covers it against
PHPStan 2.3.5 (shipfastlabs/pun#528).

## A condition on a property leaves its object nullable

Mago, as Psalm, took any condition on `$a->b` (a truthy test, `!== null`, `===`, `instanceof`, a type check, a method
result) to prove `$a` not null, so the errors on a nullable `$a` after it went unreported. PHPStan does that only for
`isset()`, `!empty()` and `??`, and for a `?->` chain. `utils/expression/mod.rs` `get_access_base_expressions()` now
takes the plain `->` bases only for `isset()` and `!empty()` (`formula.rs` `add_isset_base_clauses()`); every other
condition narrows only the nullsafe ones.
`crates/pun-analyse/tests/fixtures/coverage/property-condition-narrowing` covers it against PHPStan 2.3.5 at level 9
(shipfastlabs/pun#540).

## An arrow function keeps narrowed properties

`expression/arrow_function.rs` carried only readonly property chains into an arrow function, as for a closure.
PHPStan's enterArrowFunction() keeps every expression type, so `$this->item` narrowed before `fn () => $this->item`
stays narrowed inside it; a static arrow function gets no `$this` chain, and a parameter shadows the outer variable.
The same fixture covers it, and `Comparison/BooleanNotConstantConditionRuleTest::testBug6473` in `levels` the shadowing.

## A template argument is read by its bound beside a naked template

`invocation/template_inference.rs`: `iterable<array-key, W>|W` receiving a template took the template whole for `W`.
UnionType::inferTemplateTypes() tries the members that are no naked template first, and they read the argument's bound:
Laravel's `Collection::wrap($signals)` with `TSignals of iterable<array-key, int>|int` is a collection of `int`.
`crates/pun-analyse/tests/fixtures/coverage/template-argument-members` covers it against PHPStan 2.3.5 at level 9.

## A parameter a named argument skips binds its default's templates

`invocation/analyzer.rs` inferred templates from the defaults of omitted parameters only after the last argument, so in
`rescue($callback, report: false)` the skipped `$rescue = null` bound nothing and the result was `mixed`. With a named
argument, every unfilled parameter is now read. `crates/pun-analyse/tests/fixtures/coverage/named-argument-skips-default`
covers it against PHPStan 2.3.5 at level 9 (shipfastlabs/pun#542).

## An explicit `mixed` casts to an array of explicit `mixed`

`expression/unary.rs` `cast_type_to_array()`: `(array) $value` of a written `mixed` took implicit `mixed` keys and
values, so the result was described as `array`. MixedType::toArray() keeps the operand's explicitness, and PHPStan says
`array<mixed, mixed>`; an untyped value still casts to `array`.
A closure that declares `array` and returns such a cast is still that `array`: `statement/function_like/mod.rs`
`intersect_but_not_never()` keeps the declared type when the two hold each other, as TypeCombinator::intersect() keeps
the first.
`expression/binary/arithmetic.rs` `key_could_be_in_param()`: an array with such keys may already hold a key that `+`
adds, so `((array) $value + ['mode' => 1])['mode']` is `mixed`, not `1`.
`crates/pun-analyse/tests/fixtures/coverage/array-cast-mixed` covers them against PHPStan 2.3.5 at level 9.

## An argument without type arguments gives a class template its bound

`invocation/template_inference.rs`: `$x instanceof Items` leaves `Items` without type arguments, and `new Items($x)` took
the templates its class passes to a parent (`Items<TKey, TValue>`) as if they were known, so a later call "contains
unresolvable type". They are now read by their bounds, as PHPStan reads a raw class; `$this` and `static` keep them.
`expression/instantiation.rs`: `new static((array) $mixed)` infers no key, since `mixed` is no `array-key`, and left it
unresolved. A template no argument resolves takes its bound there too, once another one is resolved.
`crates/pun-analyse/tests/fixtures/coverage/inherited-and-raw-templates` covers both against PHPStan 2.3.5 at level 9.

## A variable assigned from a truth test holds what it narrows

`expression/assignment/mod.rs` `is_boolean_logic()`: only a comparison, `!` of one, and a call with assertions gave the
assigned variable conditional holders, so `$isNew = !$song` said nothing about `$song` under `!$isNew`. Any `!`, a bool
cast, and `isset()` and `empty()` of a variable do now, as AssignHandler's truthy and falsey specified types. An offset under `!` holds nothing either. A true
`empty()` holds nothing (`!isset($x) || !$x`), and offsets and properties under `isset()` and `empty()` are left out,
where PHPStan keeps only part of the narrowing.
`crates/pun-analyse/tests/fixtures/coverage/truth-test-holders` covers it against PHPStan 2.3.5 at level 9.

## A `??` condition leaves a property's object nullable

`assertion.rs`: a condition on `$a->b ?? null` (bare, `instanceof`, `!== null`, `=== null`, a type check) asserted
`isset($a->b)`, and `add_nested_assertions()` took that to prove `$a` not null. `invocation/post_process.rs` did the
same for a type check's `@assert` (`asserts_set_value`). PHPStan narrows only the property
there; `isset()`, `!empty()` and `?->` still prove the object.
`expression/binary/null_coalesce.rs`: joining the two edges of `$a->b ?? $c` for a nullable `$a` also held
`$a->b !== null` to prove `$a`, from the fetch pinned on both edges. PHPStan knows nothing of `$a->b` on the right edge,
so no such holder is kept (`context/variable_scope.rs` `remove_conditions_guarded_by()`).
`reconciler/mod.rs`: a fetch first read inside `??` was marked unchecked, so a later read on a nullable receiver
dropped what a condition had narrowed. A reconciled condition clears the mark.
`crates/pun-analyse/tests/fixtures/coverage/property-condition-narrowing` covers both against PHPStan 2.3.5 at level 9.

## An object offset drops a failed `null` or `false` arm

`utils/expression/array.rs`: reading `$a['k']` of `ArrayAccess|false` or `SimpleXMLElement|null` joined the failed
arm's error type with the object's value, which absorbed it. UnionType::getOffsetValueType() discards failed arms, as
the array arms here already did. An object that may gain offsets in a subclass reads as `mixed`, so `App|null` without
`ArrayAccess` stays `mixed`.
`crates/pun-analyse/tests/fixtures/coverage/container-reads` covers it against PHPStan 2.3.5 at level 9.

## Narrowing gaps found on Koel

- `formula.rs` `in_literal_array_clause()`: a strict `in_array(false, [$a, $b])` or `in_array(null, ...)` is
  `$a === false || $b === false`, so where it is false neither is (InArrayFunctionTypeSpecifyingExtension).
- `expression/match.rs`: a method call subject is narrowed in the arms, as PHPStan remembers its value.
- `invocation/post_process.rs`: a truthy assertion on `$a?->b` proves `$a`, as a condition on it does.

`crates/pun-analyse/tests/fixtures/coverage/narrowing-gaps` and `larastan_app_helpers_prove_nullsafe_objects` cover
them against PHPStan 2.3.5.

## `method_exists()` keeps the method on a class string

`reconciler/simple_assertion_reconciler.rs` `reconcile_has_method()`: a `class-string<A>` whose class lacks the method
stayed as it was, so nothing said that `$this->type::zap()` exists after `method_exists($this->type, 'zap')`. The object it
names now carries the `HasMethod` part, as an object of the class already did, and Pun reads it from there for a property
or an array item (`with_proven_methods()` in pun-analyse's `rules/types/receivers.rs`). PHPStan has
`class-string<A>&hasMethod(zap)`.
`crates/pun-analyse/tests/fixtures/coverage/method-exists-properties` covers it against PHPStan 2.3.5 at level 9.

## The string a value converts to

- `lib.rs` exports `expression/binary/concat.rs` `to_string_type()`, so Pun's `sprintf()` return type can read what each
  value becomes as a string (SprintfFunctionDynamicReturnTypeExtension).

## Remembered calls with offset and call arguments

- `utils/expression/mod.rs` `remembered_arguments()` takes array offsets and calls, so such a checked call keeps its
  narrowed type; `remembered_arguments_are_pure()` drops one holding a call that is not remembered itself
  (TypeSpecifier::expressionContainsNonPureCall()).
- `expression/assignment/mod.rs`: a write to an offset of a variable forgets the calls reading the variable.
- `invocation/post_process.rs`: a method with side effects on a variable forgets the calls reading it.

`crates/pun-analyse/tests/fixtures/coverage/remembered-arguments` covers it against PHPStan 2.3.5.

## A property read after a value that doesn't fit its PHPDoc type

- `expression/assignment/property_assignment.rs` and `static_property_assignment.rs`: a property with a native type
  reads the assigned value within that type, not the PHPDoc type (AssignHandler).

`crates/pun-analyse/tests/fixtures/coverage/property-assigned-type` covers it against PHPStan 2.3.5 at level 9.

## Conversions of a type with no string

- `expression/binary/concat.rs` `has_no_string()`: a `(string)` cast, a concatenation and `strval()` of a type with an
  array, an enum or an object without `__toString()` give an error type, as `Type::toString()` does.
  Interpolation is unchanged.

`crates/pun-analyse/tests/fixtures/coverage/failed-conversions` covers it against PHPStan 2.3.5 at level 10.

## A missing class narrowed to another class

`reconciler/assertion_reconciler.rs`: a declared type keeps a class that can't be found as an unresolved reference, and
`intersect_atomic_with_atomic()` only matched a reference with an object of the same name. Any other class, interface,
enum or template gave no intersection, so `Missing $x` was `*NEVER*` after `$x instanceof Post`.

- `intersect_atomic_with_atomic()` reads such a reference as an object of that name (`missing_class_as_object()`), also
  inside an intersection.
- Two classes of which one is missing are always their intersection, also where the missing one is a declared parent of
  the other: `ObjectType::isSuperTypeOf()` answers maybe. The class that exists comes first
  (`intersection_of_objects()`), so that its members are found.
- `named_objects_can_intersect()` accepts a missing class, so a chain of `instanceof` checks keeps every class. An
  intersection narrowed again is checked against each of its members, so two unrelated classes that exist still never
  meet beside a missing one.
- `atomic_objects_can_intersect()`: an enum and a missing class intersect.

`crates/pun-analyse/tests/fixtures/coverage/unknown-class-intersections` covers it against PHPStan 2.3.5 at level 9.

## Constant arguments, and properties of a remembered call's result

- `utils/expression/mod.rs`: `remembered_arguments()` also takes constants, `true`, `false`, `null`, floats and
  negations; a property read off a call's result has an id, and so does a call on another call's result.
- `expression/call/mod.rs` remembers a chained call only along with the calls it goes through.
- `reconciler/mod.rs` narrows such a property only when the calls on the way are remembered, and
  `expression/assignment/mod.rs` forgets it with them. Typing such a path, the
  reconciler no longer leaves the call in the locals, which hid what was known of it.
- `invocation/post_process.rs`: a static method's own assertion on a property read off a call's result applies.

`crates/pun-analyse/tests/fixtures/coverage/remembered-results` covers it against PHPStan 2.3.5 at level 9.

## Subtracting from a sealed class

- `reconciler/negated_assertion_reconciler.rs`: `subtract_subclass()` ports `ObjectType::subtract()` with
  `matchAllowedSubTypes()`. A removed subclass stays as the subtracted type (`S~A`). A `@phpstan-sealed` class (and
  the class itself when it can be instantiated) becomes the one allowed subtype left, or nothing, once every removed
  class is one of them. A removal whose subclass is subtracted already changes nothing.
- `reconciler/simple_negated_assertion_reconciler.rs`: a sealed class without type arguments subtracts through it.

`coverage/sealed-subtraction` and PHPStan's `AllowedSubTypesRuleTest::testSealedOnConcreteClass` cover it.

## A conditional return type that never returns

- `invocation/post_process.rs`: `conditional_never_assertions()` turns a `never` branch of a conditional return type on
  a parameter into the assertion PHPStan reads from it. A `true` or `false` target also narrows what the condition is
  made of (`$a === null`), without a bare value being truthy (`without_truthy_values()`); `non-empty-mixed` narrows the
  argument alone.

`crates/pun-analyse/tests/fixtures/coverage/conditional-never` covers it against PHPStan 2.3.5 at level 9.

## An accumulator callback

- `invocation/analyzer.rs`: a callback taking `TInitial|TReturn` and returning `TReturn` is walked once for its return
  before its parameters are typed (`accumulator_bounds()`). An initial value the call leaves out is its default.
- `expression/binary/arithmetic.rs`: in that walk the carry is a union of unbound templates, marked with mago-codex's
  `UnionFlags::UNBOUND_TEMPLATE_UNION`. PHPStan takes it for no MixedType, so `carry + int` is a plain `float|int` and
  `carry + mixed` the benevolent `(float|int)`, without an array.

`crates/pun-analyse/tests/fixtures/coverage/reduce-accumulator` covers it against PHPStan 2.3.5 at level 9.

## Rarer generics and conditional types

- `invocation/resolver.rs`: a branch that asks about the same parameter again is given what led to it.
- `expression/instantiation.rs`: `new` generalizes only a value constant as a whole (`is_constant_value()`).
- `invocation/analyzer.rs`: a closure argument is typed from the callables of the parameter's type alone.
- `invocation/template_inference.rs`: an invokable object binds nothing from a `Closure(…)`.
- `invocation/post_process.rs`: `!=T` takes every `T` out of its branch.

`crates/pun-analyse/tests/fixtures/coverage/rarer-generics` covers these against PHPStan 2.3.5 at level 9.

## A `::class` comparison that does not hold

`assertion.rs` `can_run_out()`: after `$a::class !== Leaf::class` with a final `Leaf`, `Leaf` was taken out of `$a`, so
a later `$a instanceof Leaf` was "always false". PHPStan narrows only `$a::class` there. The class is now taken out only
of a union or an abstract sealed class, where `match` and `switch` need it to know that they are complete.

`crates/pun-analyse/tests/fixtures/coverage/class-name-identity` covers it against PHPStan 2.3.5 at level 4.

## property_exists() on a value that may be a string

- `assertion.rs`: `property_exists()` asserts nothing of `mixed`, or of a type that can be a string or a
  `class-string`, as PHPStan's `PropertyExistsTypeSpecifyingExtension` does (only a type that cannot be a string
  becomes an object with the property).

`coverage/property-exists-mixed` covers it against PHPStan 2.3.5 at level 9.

## A declared mixed through destructuring and foreach

- `expression/assignment/mod.rs`: the targets of an array destructuring of a declared `mixed` are declared `mixed`
  too, where the destructuring is an error, as `MixedType::getOffsetValueType()` keeps whether the `mixed` is declared.
- `statement/loop/foreach.rs`: so are the key and value of a `foreach` over a declared `mixed`
  (`MixedType::getIterableKeyType()` and `getIterableValueType()`).

`coverage/explicit-mixed-flow` covers both against PHPStan 2.3.5 at level 9.

## An isset() key that is an offset

- `assertion.rs`: `isset($a[$b['id']])` also specifies the key `$b['id']` when it is `mixed` and `$a` is an array, as
  `createIssetTruthyChainTypes()` does through `narrowOffsetKeyType()`, so reading `$b['id']` afterwards is not an
  error on a declared `mixed`. The key may still be null, and `$b` itself is not narrowed.

`coverage/explicit-mixed-flow` covers it against PHPStan 2.3.5 at level 9.

## The seeded super globals

- `lib.rs`: `get_super_globals()` is public. Pun's `$argc`/`$argv` check compares a local with the value Mago seeds
  every scope with, because an `if` condition's context has none of the assignments of its own.

`coverage/argv-local` covers it against PHPStan 2.3.5 at level 9.

## `eval` and `include` are throw points

- `expression/construct/eval.rs`, `expression/construct/include.rs`: inside a `try`, `eval` and the `include` and
  `require` family record the variable scope after their argument as an implicit throw point
  (`EvalHandler`, `IncludeHandler`), so a `catch` sees what the code before the construct assigned and nothing after it.
  The included file may itself have defined any other variable.

`coverage/eval-throw-point` covers it against PHPStan 2.3.5 at level 9.

## The `$a[$k]` of a foreach over something that is not an array

- `statement/loop/foreach.rs`: `foreach ($a as $k => $v)` makes `$a[$k]` a known expression only when `$a` is an
  array, as `MutatingScope::enterForeachKey()` does, so `$a[$k]` of a `mixed` or an object is still read as an offset
  of it.
- `statement/loop/mod.rs`: the key of a `foreach` over an object that is not iterable is `mixed`; Mago took it for a
  string. In a union the object adds nothing to the key and the value.
- `reconciler/simple_assertion_reconciler.rs`: the array that `isset($m[$k])` makes of a `mixed` `$m` carries
  `UnionFlags::ISSET_MIXED` (mago-codex's `ttype/flags.rs`), because PHPStan still reads `$m` as a `mixed` and checks
  no key of it.

`coverage/foreach-dim-fetch` covers it against PHPStan 2.3.5 at level 9.
