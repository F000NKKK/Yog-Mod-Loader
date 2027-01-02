# Yog Script's System library

.NET's base class library as Yog Script's own (`ys.md` §3, The System
library): the same namespaces, types, interfaces and their chain, members
by C#'s names — what a C# programmer reaches for is there, and acts the
same. Declared in Yog Script (`yog-script-analyze/src/system/*.ys`, one
file a namespace); what runs is the runtime's, in Java (`java-api`'s
`dev.yog.script`).

## One truth, no tables

- Every name the tools know Yog Script by — the library's types,
  attributes and namespaces, the CLR's member names, units, where the
  runtime is on the JVM, the members a tool runs by hand — is
  `yog-script-ids`'s, written once there.
- A type's declaration is the only place its members are written: the
  type checker reads it, the JVM lowering reads it. No list of names
  kept anywhere else (the tables `yog-script-java` had are gone).
- Where it runs is its place: `System` is the runtime's package
  (`dev.yog.script`), each namespace under it a package of its
  lowercased name (`System.Collections.Generic.List<T>` is
  `dev.yog.script.collections.generic.List<T>`, a Java word escaped:
  `Yog.Native` is `…yog.native_`). Members keep C#'s names in
  Java too (`list.Add(x)` is `list.Add(x)`).
- A name several arities share (`Action`, `Action<T>`, …) is told apart
  as the CLR does, by its arity: `Action2` for `Action`2`, the one of none
  keeping its name; a source's own type hides the library's of its name.
- The library is compiled by its own compiler: every type of it the
  compiler writes whole (delegates, classes, enums, attributes) is
  generated into the runtime (`yog-script-library`, kept current by a
  test); a type the runtime implements by hand is marked `[Intrinsic]`
  (.NET's), its declaration what code sees.
- A built-in type is its type in `System`, as C#'s (`string` is
  `String`, `i32` `Int32`: the table of built-ins names both). One the JVM
  has already and can't be given members — `string`, the numbers, `bool`,
  `char` — has its members declared on that type, marked `[Host]`: they
  lower to a companion of the runtime's, a static each with the value
  first (`s.ToUpper()` is `dev.yog.script.host.String.ToUpper(s)`; apart
  in `host`, so it doesn't hide Java's `String` in the runtime's package).
  `Split` gives a `List<string>` (Yog Script has no arrays of its own).
- `System`, `System.Collections.Generic`, `System.Linq`, `System.Text`
  and `Yog` are every file's `using`s; the rest is `using`'d.

## The chain

As .NET's (variance included: `IEnumerable<out T>`, `IComparer<in T>`).

```text
System
  Object                      Equals, GetHashCode, ToString
  String          [Host]      Length, this[i], Substring, IndexOf, Split, Replace, Trim…,
                              Join, Concat, Format, IsNullOrEmpty, Compare…  : IComparable<string>,
                              IEquatable<string>, IEnumerable<char>
  Char, Boolean, SByte…UInt64, Single, Double, Decimal   [Host]  Parse, TryParse (→ T?),
                              MinValue, MaxValue, CompareTo, IsDigit…   : IComparable<T>, IEquatable<T>
  Math, MathF                 Abs, Min, Max, Clamp, Sign, Floor, Ceiling, Round, Truncate, Sqrt,
                              Cbrt, Pow, Exp, Log, Log2, Log10, Sin, Cos, Tan, Asin, Acos, Atan,
                              Atan2, Sinh, Cosh, Tanh, Hypot(F), PI, E, Tau
  Random                      Next, NextDouble, NextSingle, Shuffle
  IEquatable<T>               Equals(T)
  IComparable<T>, IComparable CompareTo
  IDisposable                 Dispose (`using`)
  ICloneable                  Clone
  Nullable<T>                 (T?) HasValue, Value, GetValueOrDefault
  Action<…>, Func<…>, Predicate<T>, Comparison<T>, Converter<TIn, TOut>
  ValueTuple<T1…T7>           (a, b), (X: 1, Y: 2), names inferred, Item1…, `let (a, b) = t` (done)
  Lazy<T>                     Value, IsValueCreated
  TimeSpan                    Ticks, Days…, TotalSeconds…, FromSeconds…, Add, Negate, Duration,
                              + - * / == < … (operators)            : IEquatable, IComparable
  DateTime                    (with Yog's Ticks / Seconds units)
  Result<T, E>, Error, Panic  (Yog Script's own, `ys.md` §3 Failures)

System.Collections            IEnumerable, IEnumerator (the untyped forms)

System.Collections.Generic
  IEnumerable<out T>          GetEnumerator
  IEnumerator<out T>          Current, MoveNext, Reset            : IDisposable
  IReadOnlyCollection<out T>  Count                               : IEnumerable<T>
  IReadOnlyList<out T>        this[i]                             : IReadOnlyCollection<T>
  ICollection<T>              Count, IsReadOnly, Add, Clear, Contains, CopyTo, Remove
                                                                  : IEnumerable<T>
  IList<T>                    this[i], IndexOf, Insert, RemoveAt   : ICollection<T>
  ISet<T>, IReadOnlySet<T>    Add, UnionWith, IntersectWith, ExceptWith, SymmetricExceptWith,
                              IsSubsetOf, IsSupersetOf, Overlaps, SetEquals
  IDictionary<K, V>           this[k], Keys, Values, Add, ContainsKey, Remove, TryGetValue (→ V?)
                                                                  : ICollection<KeyValuePair<K, V>>
  IReadOnlyDictionary<K, V>                                       : IReadOnlyCollection<KeyValuePair<K, V>>
  KeyValuePair<K, V>          Key, Value, Deconstruct
  IEqualityComparer<in T>, EqualityComparer<T>.Default
  IComparer<in T>, Comparer<T>.Default, Comparer<T>.Create
  List<T>                     : IList<T>, IReadOnlyList<T>   AddRange, InsertRange, RemoveAll,
                              RemoveRange, Sort, Reverse, Find, FindAll, FindIndex, Exists,
                              TrueForAll, ForEach, BinarySearch, GetRange, ToArray, Capacity
  Dictionary<K, V>            : IDictionary<K, V>, IReadOnlyDictionary<K, V>   TryAdd, GetValueOrDefault
  HashSet<T>, SortedSet<T>    : ISet<T>, IReadOnlySet<T>   Min, Max (sorted)
  SortedDictionary<K, V>, SortedList<K, V>
  Queue<T>                    Enqueue, Dequeue, Peek, TryDequeue (→ T?)
  Stack<T>                    Push, Pop, Peek, TryPop (→ T?)
  PriorityQueue<E, P>         Enqueue, Dequeue, Peek, TryDequeue
  LinkedList<T>, LinkedListNode<T>

System.Linq
  Enumerable (on IEnumerable<T>, by `extend`):
    Where, Select, SelectMany, OfType, Cast, Distinct(By), Take(While), Skip(While),
    OrderBy(Descending), ThenBy(Descending), Reverse, GroupBy, Join, GroupJoin, Zip,
    Concat, Union(By), Intersect(By), Except(By), Append, Prepend, Chunk,
    First / Last / Single / ElementAt (OrDefault), Any, All, Contains, Count, LongCount,
    Sum, Average, Min(By), Max(By), Aggregate, SequenceEqual, DefaultIfEmpty,
    ToList, ToArray, ToDictionary, ToHashSet, ToLookup,
    Enumerable.Range, Repeat, Empty
  IOrderedEnumerable<T>, IGrouping<K, T>, ILookup<K, T>
  Query syntax (`from x in xs where … select …`) lowers to the same calls.

System.Numerics
  Vector2, Vector3            X Y Z, Zero, One, UnitX…, Length, Dot, Cross, Distance, Normalize,
                              Lerp, Min, Max, Transform, TransformNormal, + - * / ==   : IEquatable
  Quaternion                  Identity, CreateFromAxisAngle, CreateFromYawPitchRoll, Dot,
                              Conjugate, Inverse, Normalize, Slerp, * -
  Matrix4x4, Matrix3x2        Identity, Translation, CreateTranslation/Scale/Rotation*,
                              CreateFromQuaternion, CreateLookAt, CreatePerspectiveFieldOfView,
                              Transpose, Invert, GetDeterminant, * + - ==   (row vectors, as .NET)

System.Text                   StringBuilder (Append, AppendLine, Insert, Remove, Clear, Length)
System.Reflection             Type, MethodInfo, PropertyInfo, FieldInfo (`ys.md` §3)
System.Linq.Expressions       Expression<Func<…>> (`ys.md` §3)
```

### Lowering collection queries

The checked overload, library declaration provenance, element type and storage produce one query plan shared by the JVM and native Rust renderers; source code uses ordinary `System.Linq` calls. On the JVM, direct `Count()`, `LongCount()`, `Any()`, `ToArray()` and `SequenceEqual()` on local, one-dimensional primitive arrays avoid the `IEnumerable<T>` adapter and boxing. `SequenceEqual` uses `java.util.Arrays.equals`, preserving the library's equality semantics (including floating-point NaN and signed zero) and null rejection. The JVM can select its own vectorized mismatch intrinsic. User-defined extensions, interface-typed sources, predicates, uncertain conversions and non-local expressions use the general sequence path, without changing evaluation order. `ToArray()` creates a detached primitive array using JVM array cloning, including when the source is empty. Native Rust also lowers `Count`, `LongCount`, `Any`, `ToArray` and `SequenceEqual` for local `i32`, `i64`, `bool`, `f32` and `f64` arrays directly against existing storage; `ToArray` explicitly copies the borrowed slice into owned storage. Integer and Boolean comparisons use slice equality, while floating-point comparison retains the existing JVM library's NaN and signed-zero semantics. Native local and private owned instance `List<T>` storage (`T` = `i32`, `i64`, `bool`, `f32`, `f64`) lowers to `Vec<T>`, and `in List<T>`, `in IReadOnlyList<T>`, `in IReadOnlyCollection<T>` and `in IEnumerable<T>` parameters use borrowed slices for provably contiguous sources. Array-to-sequence-view and list-to-sequence-view calls preserve storage without allocating an interface object. Read-only `foreach` over a borrowed contiguous primitive sequence emits a slice iterator yielding copied scalars; early `break` and `continue` preserve loop behavior. Dynamic enumerable implementations, mutable iteration, escaping views and async iteration are outside this native subset. Empty and contiguous-source construction, indexing, `Count`, `IsReadOnly`, `Add`, `AddRange`, `Insert`, `Remove`, `RemoveAt`, `Clear`, `Reverse`, `Contains`, `IndexOf`, `ToArray` and integral/Boolean `Sort` are supported in this subset; the same primitive LINQ terminals can use the native view. Private instance fields require fresh owned list initialization; field access and supported calls use the vector directly, and `ToArray` returns a detached copy. Arbitrary implementations of the interface, escaping lists, interface fields, field aliasing/reassignment, general enumerable sources, other native types and terminals are rejected explicitly. The JVM still uses the general sequence implementation for interface sources and callbacks. Neither backend silently substitutes a user-authored extension.


#### Native positional-record equality

For plain, transitively immutable positional records with native scalar or
nested record components, generated Rust implements the same structural
equality as the JVM record. Integral and Boolean fields compare by value;
`f32` fields compare their zero encodings distinctly and treat every NaN
encoding as equal, recursively through nested records. This is record
equality, not a change to IEEE scalar arithmetic.

Owned native `List<Record>` supports `Contains`, `IndexOf` and first-match
`Remove` using this exact relation. Immediate LINQ `Contains` over a
checked contiguous record sequence and bounded `Take`/`Skip`/suffix/reverse
windows borrows the original storage and evaluates an already-bound exact
record needle once. No boxed records, intermediary list or custom comparer
are introduced. Arbitrary classes, custom equality, effectful LINQ needles,
escaped aliases and recursive reference containers remain outside the
native proof; the JVM retains its general sequence path.

Native record `SequenceEqual` checks both source roots and both independent
chains of contiguous windows against the same closed, generated record
type. It borrows the two original slices, uses structural slice equality
when the orientations agree, and compares opposite-direction iterators
when they differ. Length mismatch, empty sequences, negative/oversized
bounds, nested fields, NaN and signed zero retain the bundled JVM relation.
No intermediate record array or list is built. Only total, effect-free
window counts are accepted; custom extensions, callbacks, dynamic sources
and arbitrary reference-class elements are not silently specialized.
The JVM retains its generic implementation for these record queries.

The four bundled nullable endpoints (`FirstOrDefault`, `LastOrDefault`,
`SingleOrDefault`, `ElementAtOrDefault`) now accept the same closed,
proven Copy-record windows. The native backend selects directly from the
borrowed slice in logical order and retains the exact value in a lexical
`Option<Record>`; there is no intermediate container or boxed record.
Null tests and non-null narrowing reuse the existing checked nullable
binding; `??` evaluates its exact fallback only on a miss. A saved value
survives subsequent list mutation. SingleOrDefault still fails on two
or more items, and negative/oversized indices miss without arithmetic
overflow. No callbacks, unproven custom record hooks, reference-class
elements or new nullable ABI are introduced. Actual Rust debug/-O and
JVM cover nested fields, 8,191 differently encoded NaNs, signed zero,
729 offset/window combinations, saved values and fallback side effects.
Counting the system allocator during 10,000 repeated borrowed-window
queries shows zero allocation/reallocation calls on both native builds.

Owned native `Dictionary<Record, scalar>` now accepts exact positional
value-record keys, including nested records. The record's generated
`Hash` uses each immutable component, canonicalizes every `f32` NaN
encoding and preserves signed zero, consistent with the structural Eq
relation. The compiler independently checks declaration and checked key
type; authored equality/hash hooks (also in nested components), arbitrary
reference classes, aliases and order-observing operations remain rejected.
Private instance fields and fresh locals use `HashMap<Record, scalar>`
directly, including lookup, assignment, TryAdd/Add, Remove, Clear, and
immediate nullable lookups. The internal bucket hash is deliberately
not a cross-backend numerical GetHashCode result; no public hash ABI or
iteration order is promised. The same checked immutable Copy-record proof
now covers dictionary values, so both `Dictionary<i32, Record>` and
`Dictionary<Record, Record>` store their payload directly in native
`HashMap`. Indexer assignment and read, Add/TryAdd, ContainsValue,
GetValueOrDefault and TryGetValue retain exact value types and source
argument order. ContainsValue checks the structural equivalence relation;
record equality/hash hooks are conservatively excluded from all native
collection comparisons (including list search/removal and LINQ Contains
and SequenceEqual), while non-comparing list storage remains permitted.

A checked record lookup can be retained as an immutable lexical
`Option<Record>`, tested for null, consumed with a lazy exact `??`
fallback, or read after checked non-null narrowing; the copied record
remains unchanged after the map is cleared or replaced. Nullable fields,
parameters/returns, arbitrary reference objects, recursive collections,
mutable nullable locals, iteration order and general custom comparers
remain separate work. Actual Rust debug/-O and JVM tests cover
8,191 differently encoded NaN keys **and values**, raw value bit
preservation, distinct signed zero, missing vs present, duplicate rejection,
ordered key/value/fallback effects, private-field ownership and negative
custom-hook/escape cases. A counting system allocator in the native probe
observed zero allocation/reallocation calls across 10,000 repetitions of
read, ContainsValue, narrowed/lazy lookup and existing-key replacement
in a preallocated map, on both debug and optimized Rust. This is measured
storage/lookup behavior, not a whole-application performance claim.

The local release fixture `native_record_sequence_equal` compares the
borrowed query with an explicit two-`ToArray` workaround using the same
generated 16-byte nested records. Rust 1.100, nine alternating batches on
pinned CPU 3/4: 16 records 27.28/28.30 to 12.69/12.93 ns; 1,024 records
1,008.01/1,019.16 to 682.02/672.00 ns; 16,384 records 66.44/63.13 to
10.90/10.71 µs. At 16,384 the workaround materializes 524,288 bytes of
record payload, while the borrowed query emits neither allocation nor
copy. These are isolated generated-code measurements, not universal
application or Minecraft performance claims.

#### Fixed-width floating sequence equality

The generated native floating terminal compares 64-byte chunks (16 f32 or
8 f64 elements) using bit equality OR paired NaN classification. A
non-short-circuit Boolean reduction within the chunk permits LLVM SIMD;
the loop short-circuits between failed blocks, retains the scalar
small-array/tail path and rejects mismatched lengths or first elements
before scanning. There are no unsafe casts, boxed values, extra buffers or
ISA assumptions. This is boxed collection equality only; IEEE scalar
comparison is unchanged.

Actual JVM/native fixtures check every mismatch position across block
boundaries 0–65, distinct NaN payloads, signed zero, floating dictionary
key/value operations, eager and lazy defaults, and detached collection
copies. The actual generated Rust fixture benchmark on AMD EPYC 9V45,
Rust 1.100, CPU 3, median nine alternating samples, equal arrays with
different NaN encodings, scalar reference → generated (ns):

| Element count | f32 portable -O | f32 native CPU | f64 portable -O | f64 native CPU |
|---:|---:|---:|---:|---:|
| 1024 | 328.16 → 98.84 | 359.37 → 49.71 | 517.04 → 268.79 | 322.35 → 93.20 |
| 65536 | 22194.57 → 8111.27 | 22081.74 → 3238.75 | 33265.74 → 23964.31 | 20920.04 → 8335.47 |

The first-mismatch path remains approximately scalar latency, and very
small f32 slices can pay about 1–1.5 ns of dispatch overhead. Actual x86-64
native disassembly shows zmm loads and packed comparison masks for the
16-element block; portable builds select their available ISA. This is
local sequence equality, not full mod speed. To repeat, generate
`FloatingCollections.ys` with `yog-script-generator script`, append
`floating-equality-bench.rs.txt` from the same test fixture directory,
compile with `rustc --edition 2024 -O` and optionally
`-C target-cpu=native`, then pin the executable to one core.

### Fused primitive LINQ pipelines

The checked shared pipeline plan recognizes an immediately consumed chain
of bundled `Where`, `Select`, `Take`, `Skip`, `TakeWhile`, `SkipWhile` and contiguous-prefix `TakeLast`, `SkipLast`, `Reverse` extensions, followed by `Count`,
`LongCount`, `Any`, `All`, `First`, `Sum`, `Min`, `Max`, `Average`
or `ToArray` (including direct predicate overloads of `Count`, `Any`, `All`,
`First` and exact selector overloads of the numeric reductions and extrema). It proves a local contiguous storage source and
the exact primitive delegate arguments/result. Expression callbacks can
read scalar locals, use wrapping integer arithmetic, primitive comparisons,
conditionals and nonthrowing division/remainder; integer divisors must
be nonzero literals. Calls, field or indexed reads, user conversions,
checked arithmetic, mutation, escaping sequences, indexed and block
callbacks are not specialized. This total/effect-free restriction also
makes it safe for the backend to skip irrelevant projections when counting.
Ordinary JVM LINQ remains the fallback for unsupported chains; unsupported
native lowering is diagnosed instead of pretending to implement a
general enumerable.

Rust lowers i32/i64/f32/f64/bool array or supported list/view pipelines to
one monomorphized iterator chain (or a sequential checked sum loop), with
no intermediate collection or boxed callbacks. Count uses a narrow i32 accumulator only when the source length
fits i32: no supported stage can increase the number of items. A larger
host-provided slice uses the original wide checked count. Any and First
exit on a match, All exits on the first failure and is true for an empty
sequence; First panics for no item. ToArray alone materializes the output. JVM array chains
with i32/i64/f64 stages use corresponding primitive streams (including
cross-width maps); f32 and bool retain the generic path except for proven
window cardinality. Lists and arbitrary interface pipelines remain generic on JVM. The public collection API and provider ABI do not change.

The same authored `PrimitiveQueries.ys` runs on a real JDK 21 and in
generated Rust debug/release, including empty inputs, signed extremes,
wrapping arithmetic, scalar captures, typed projections, detached arrays,
NaN, signed zeros and infinity. An independent JVM test proves that
effectful and potentially throwing callbacks still take the general path.
Local reproducible benchmark drivers live alongside the fixture.

Pinned AMD EPYC 9V45, median of nine alternating samples, two CPU cores,
`Where(x > threshold).Select(x * 3 + 1).Count(x % 2 == 0)` over 65536
signed i32 values (ns/input element):

| Backend | Before | Fused / narrow count |
|---|---:|---:|
| JVM, actual generic vs primitive-stream generated class | 11.53–15.50 | 5.02–5.77 |
| Rust portable, initial fused wide accumulator vs narrow | 0.163–0.238 | 0.088–0.089 |
| Rust target-cpu=native, fused wide vs narrow | 0.033–0.043 | 0.016–0.023 |

The JVM allocated 24.012 B/element on the generic path and 0.006 B/element
with primitive streams (ThreadMXBean). The synthetic staged Rust reference
uses explicit intermediate vectors; it is not a previous native compiler
implementation. The actual generated native x86-64 kernel uses packed
`vpcmpgtd` and masked 32-bit `vpaddd` on zmm registers for the proven
narrow path; the wide checked branch remains. Portable builds do not
require those instructions. These measure this query, not whole-mod
throughput.

#### Ordered numeric sums and terminal predicates

The checked `Sum` overloads preserve intermediate integer overflow (even
if a later value would restore the range), and binary32/binary64 left-to-right
addition with positive zero as the seed. Neither widening the accumulator,
reassociation, SIMD reduction nor Java's compensated `DoubleStream.sum()`
is substituted. Rust emits a single lexical loop with checked integer add
or ordinary floating addition. JVM int/long/double streams use ordered
`reduce` with `Math.addExact` or `Double.sum`; f32 and unsupported storage
retain the existing generic JVM path. All/First honor short-circuit order;
First retains the existing no-items exception on the JVM.

`PrimitiveTerminals.ys` exercises the same authored source on native Rust
(debug and optimized) and actual JDK 21: all numeric widths and direct
selectors, readonly lists, empty sequences, intermediate overflows,
NaN/infinities, signed zero, cancelling floating-point terms and negative
counterexamples. `PipelineEffects.ys` verifies that general JVM callbacks
still observe All/First/Sum side effects. No public API change.

Pinned AMD EPYC 9V45/Rust 1.100/JDK 21, nine-sample medians, CPU 3/4,
`Where(x > threshold).Sum()` on 65,536 bounded signed i32 items:
JVM existing generic runtime 7.47–10.61 vs generated primitive stream
2.97–3.31 ns/input (7.401→0.004 allocated bytes/input); on 1024 items
7.13–13.13 vs 0.38–0.53 ns/input (7.82→0.25 bytes/input). This compares
the actual generic runtime call and the generated class, not a whole mod.
Native initial iterator candidate 2.98–3.91 vs final checked loop
2.83–3.11 ns/input on 65,536; direct checked Rust scalar reference
2.46–3.42. On 1024 items the final loop is 0.26–0.37 ns/input vs
0.17–0.25 for the direct loop. Integer overflow checks remain;
no SIMD speedup is claimed for sums. Reproduce with `terminals_bench.java.txt`
and `terminals_rust_bench.txt` beside the actual authored fixture.

#### Bounded windows and cardinality

The checked window stages accept pure i32 count expressions and total
primitive predicates only. Negative Take counts select no items; negative
Skip counts skip nothing. TakeWhile stops at the first rejection; SkipWhile
resumes at the first rejection without retesting later items. The order of
all filters, projections and windows remains intact. Rust uses a borrowed
subslice for an initial run of Take/Skip; Count, LongCount and Any over
that pure window are scalar length operations, First reads only the first
item and ToArray copies only the selected range. Subsequent stateful
stages become a single iterator traversal, and ordered checked Sum retains
intermediate overflow and IEEE addition semantics.

JVM pure array windows with Count/LongCount/Any generate nested min/max
arithmetic, no stream or boxing, for i32/i64/f32/f64/bool. Other supported
primitive pipelines use limit/skip/takeWhile/dropWhile on primitive streams.
Indexed reads, effectful callbacks and potentially throwing count expressions
retain general JVM behavior; native unsupported chains diagnose instead.
Escaping query objects, noncontiguous trailing windows and indexed
callback overloads are not added by this specialization.

The same authored `PrimitiveWindows.ys` runs in real JDK 21 and generated
Rust debug/release against independent references: 343 combinations of
length/skip/take (including signed extremes), both window orders, filtering,
short-circuit predicates, borrowed readonly lists, empty First, overflow and
floating-point edge cases. The effects fixture validates callback visits and
failure of an indexed count even on empty input.

AMD EPYC 9V45, CPU 3/4, nine-sample medians for
`values.Take(take).Skip(skip).Count()` (ns/query):

| Array length | JVM generic runtime | Generated JVM | Native direct scalar | Generated Rust |
|---|---:|---:|---:|---:|
| 1024 | 1445.56–1448.54 | 2.30–2.64 | 2.17–2.32 | 2.31–2.58 |
| 65536 | 87757.55–88692.06 | 2.34–2.42 | 2.14–2.15 | 2.16–2.17 |

Generated JVM allocated 0 B/query (ThreadMXBean) versus 903–943 B/query
on the generic runtime path. Generic repeats are reduced for large arrays;
the generated path is warmed with one million queries per sample. Native
reference is direct handwritten cardinality, not a prior native backend.
Optimized native x86-64 disassembly uses sar/andn, cmp/cmov and sub with no
loop, element loads or allocation; the source length cannot affect
cardinality cost. These are isolated query measurements, not VLSI or
Minecraft performance claims. Reproduce using `windows_bench.java.txt` and
`windows_rust_bench.txt` beside the actual source fixture.

#### Detached contiguous copies

A proven array window followed by ToArray now emits a single primitive
range copy on JVM, including ordinary Skip/Take chains and f32/bool
arrays that lack a primitive Java Stream. The existing native slice
copy is unchanged. The checked counts are total; no user callback,
side effect or failure is dropped. The result is detached and preserves
raw floating bits, including NaN payloads, negative zero and null-source
failure. Unsupported or effectful expressions retain their previous path.

The same PrimitiveWindows.ys fixture compares all five primitive array
families against independent ranges over 343 signed-bound cases on real
JVM and Rust. JDK 21, seven alternating measured samples of 1,200
queries each: input length 8,192, skip 1,024–1,031, take 4,096.
The old and new generated methods were measured in the same process;
a second run used the actual fixture and former compiler expressions.
Medians for nanoseconds/copy and allocated bytes/copy:

| Array | Old JVM ns | New JVM ns | Old bytes | New bytes |
|---|---:|---:|---:|---:|
| i32 | 14,170–14,690 | 1,389–1,571 | 16,760 | 16,400 |
| f32 | 219,941–249,773 | 852–1,120 | 132,736 | 16,400 |
| bool | 225,976–226,423 | 348–351 | 38,457–38,472 | 4,112 |

These measurements isolate a materializing range copy, not entire
application or Minecraft throughput. Reproduce with
`window_copy_bench.java.txt` alongside the authored fixture.

#### Endpoint terminals

Checked native pipelines now accept Last and its pure predicate overload.
First/Last on a contiguous borrowed window resolve the matching physical
endpoint, reversing that choice for Reverse. JVM uses a generated
primitive array index for all five scalar array families; empty windows
retain IllegalStateException and null arrays retain the original failure.
The guarded empty branch is never evaluated for a nonempty window.
A noncontiguous checked Last preserves the encounter order; user-defined,
effectful and potentially throwing callbacks use the previous JVM
implementation and remain rejected by native specialization.

The same PrimitiveWindows.ys fixture checks endpoint values and errors
across the 343 signed-bound cases, including all primitive families,
reversal and an order-preserving predicate. PipelineEffects verifies Last
visits the full source with observable callbacks and retains division
failure. Both native and JVM executable suites and strict Clippy pass.

JDK 21, seven alternating samples for Last after Skip/Take over a
65,536-value i32 array (4,096–4,106 selected values): generic runtime
median 139,242 ns/query and 67,734 B/query; actual direct generated JVM
3.23 ns/query and 0 B/query (ThreadMXBean). Warmed 1,024 generic and
1,000,000 direct queries per measured sample; validated summed outputs.
This is isolated endpoint selection, not a general application speedup.
Reproduce with `window_terminal_bench.java.txt`.

#### Suffix windows and reverse direction

An initial checked contiguous prefix also accepts TakeLast, SkipLast and
Reverse. The shared window kind maps its logical front/back to the
physical slice direction; reversal changes that direction without
materializing a sequence. Subsequent ordinary filters, maps and window
stages retain their order. A suffix/reversal after a filtered or otherwise
noncontiguous sequence remains a generic JVM operation and is rejected by
the checked native subset rather than silently dropping elements.

Native Rust narrows the borrowed slice and selects forward/reverse
iteration; pure cardinality and First are direct length/endpoint reads.
JVM pure cardinality is still scalar min/max over the length, including
Reverse. Forward detached array materialization uses Arrays.copyOfRange;
reverseCopy writes exactly one destination primitive array, including
binary32, binary64 and bool with raw payload preservation. A reversed
i32/i64/f64 prefix followed by additional work uses a checked primitive
reverse stream over physical indices, no intermediate array or boxed items.
Other unsupported stages retain the generic JVM path. The copy and stream
entry points are internal generator-facing host operations, not additions
to the authored System.Array API.

Same authored `PrimitiveTails.ys` runs on actual JVM JDK21 and generated
Rust Debug/Release, covering 343 combinations of array length and count
extremes, mixed direction/suffix order, borrowed list cardinality, selected
values, empty First, checked integer intermediate overflow in reversed
order, IEEE rounding order, and raw NaN/signed-zero copies. Separate
effectful and indexed-count fixtures confirm fallback retains evaluation.

AMD EPYC 9V45/Rust 1.100/JDK 21, median nine, pinned CPU 3/4, full 65,536
item source and varying selected windows of 64–80 items (copy) and 45–67
items (reverse copy). Timings are ns/query and compare the actual generic
runtime call/array conversion versus the generated checked class:

| Operation | JVM generic | Generated JVM | Generic allocated B/query | Generated B/query |
|---|---:|---:|---:|---:|
| SkipLast + TakeLast + ToArray | 273807–300363 | 20.98–31.32 | 1772178 | 305.88 |
| TakeLast + Reverse + Skip + ToArray | 201671–336455 | 30.54–55.73 | 1248986.5 | 242.02 |

The final reversed copy removes 208 B/query of primitive stream setup
compared with the initial generated reverse-stream candidate; only the
output allocation remains. Native final measured direct/specialized
65,536 input: forward 15.32–15.53 / 15.57 ns/query, reverse 16.47–17.09 /
16.27–16.64. Near manual parity, not a previous native compiler comparison.
Native cardinality disassembly uses sar/andn, cmp/cmov and sub, with no
element loads or loop. These are isolated query measurements, not full
mod or Minecraft speedups. Reproduce with `tails_bench.java.txt` and
`tails_rust_bench.txt`.

#### Natural-order extrema and exact/compensated average

The checked pipeline also lowers Min/Max of i32/i64/f32/f64/bool and
Average of the four numeric widths (including resolved pure selectors).
Native Rust uses ordered iterator reductions with no intermediate sequence.
Integral and Boolean extrema use their natural ordering. Floating extrema
match the actual bundled JVM order, not IEEE Math.min/max: all NaNs
compare equal and above positive infinity, negative zero precedes positive
zero, and the first equal value retains its original bits. Ordered
reduction thus also preserves the first NaN payload when reversing a
sequence. JVM primitive int/long streams use min/max directly; double
streams reduce using Double.compare with left-tie precedence. A
DoubleStream.min/max substitution would be incorrect. The unsupported
f32/bool JVM streams and interface-typed sources retain generic behavior.

Average preserves the bundled sequential JVM contract, which widens each
numeric value to binary64, does compensated addition in sequence order,
and uses the simple sum when an infinite result invalidates compensation.
Only the f32 overload converts the final mean back to binary32. Native
empty reductions panic; JVM throws the same IllegalStateException with
the existing message. Effectful/fallible callbacks are never specialized.

A bounded i32 pipeline has a stronger exactness proof. With at most
2^(53−31) = 4,194,304 inputs, every possible signed intermediate sum has
magnitude at most 2^53 and is exactly representable in binary64. Each
supported stage yields at most one element per input. The compiler can
accumulate exact i64 integers, divide once in binary64, and obtain the
same result as sequential compensation. This is a runtime guard, not a
collection limit: longer sources use compensated accumulation. JVM
selects IntStream.average only under the same proof (the ordinary generic
library averages widened doubles); i64/f64 use DoubleStream.average.
The native integer branch is vectorizable without unsafe casts or ISA
requirements. No reassociation of floating-point input is permitted.

`PrimitiveExtrema.ys` runs on generated Rust debug/release and actual
JDK21, comparing primitive results against reference reductions and the
existing generic JVM library. Cases cover signed extrema, both zero
encodings, raw NaN payloads, infinity, compensated cancellation,
reversed/suffix selection, borrowed list, selector effects, empty
sequences, and both sides of the 4,194,304-item proof boundary.
The 65,536-value test also covers arbitrary raw floating-point inputs.

Local AMD EPYC 9V45, Rust 1.100, JDK21, pinned CPU 3/4. Native mean
compares the same i32 query to a deliberately sequential compensated
reference and a hand-written exact integer sum, not an earlier compiler
(which rejected the terminal). Median of nine alternating samples,
65,536 items, in ns/element:

| Native flags | Compensated reference | Generated Average | Manual exact |
|---|---:|---:|---:|
| portable -O | 1.971–2.152 | 0.116–0.120 | 0.117–0.122 |
| -O target-cpu=native | 2.105–2.133 | 0.0220–0.0222 | 0.0219–0.0221 |

Disassembly of the **generated** public methods shows vpmovsxdq/vpaddq
and a final vdivsd for AverageInt, vpminsd/vpmaxsd for MinInt/MaxInt.
The compensated fallback retains scalar floating order. No ISA-specific
source or forced SIMD is needed.

Actual JVM generic runtime versus generated class, 65,536 i32 inputs,
ABBA process order, 18 measured samples per variant and CPU:

| Operation | Generic ns/element | Generated ns/element | Generic allocated B/element | Generated B/element |
|---|---:|---:|---:|---:|
| Average | 2.852–3.050 | 0.291–0.300 | 0.00586 | 0.00354 |
| Min | 14.201–14.656 | 0.776–0.849 | 16.00354 | 0.00256 |

The JVM already scalar-replaces most generic Average allocations in this
warm benchmark. These are isolated exact query measurements, not VM
tick or Minecraft speedups. Reproduce via `extrema_rust_bench.txt` and
`extrema_bench.java.txt`.

Native sealed classes can initialize private list storage at declaration and run a checked constructor body on the fresh instance. Multiple constructors use the checked overload index; the original first constructor remains `new`, and subsequent overloads have distinct `new_overload_N` entry points. Borrowed flat-array arguments are passed as slices, and ownership checks still reject incomplete fields, aliasing and constructor chains outside this subset. A direct class field initializer inside a constructor can also construct a fresh sealed object from explicitly moved owned flat arrays (for example, `_frame = new Frame(move words, budget);`). The selected constructor must accept the exact array type by ownership; borrowed parameters, field moves, aliases, repeated moves and receiver-dependent arguments remain rejected. The generated Rust transfers the original vector allocation, and the JVM retains the original array identity without copying.

A concrete, owned native `List<T>` can also store exact project-local sealed
classes. Each element is an inline owned Rust value, not a boxed reference.
Fresh objects and explicit moves can be added or inserted; indexed method
and property access borrows the element in place. Count, Clear, RemoveAt and
Reverse retain the same list order and ownership. Readonly receivers cannot
mutate an element. Copying, escaping an element as an alias, class-list
interface views, borrowed list parameters, cloning constructors and
equality/search operations remain unsupported until their ownership semantics
can be represented exactly on both backends. Tests exercise actual generated
Rust (Debug and optimized) and JVM code across growth, mutation, insertion,
reverse, removal and reuse.
A synchronous sealed-class method may also accept checked nonescaping
scalar Action/Func parameters. Its native host caller supplies a monomorphized
FnMut rather than an allocated delegate; constructors, storage, returned
delegates and arbitrary captured callback aliases remain unsupported.
A checked class method can forward its own callback parameter to a selected
native class method with the same delegate type. The host-facing signature
remains `impl FnMut`; the generated internal helper takes a generic mutable
borrow, so forwarding (including recursive forwarding) neither allocates nor
nests the callback's generic type. Forwarded arguments must be distinct and
follow the evaluated scalar arguments; storing, returning, coercing or
aliasing the delegate is still rejected.



Exceptions aren't Yog Script's way: what fails gives a `Result` or `T?`
(`TryGetValue`, `TryParse` give the value or `null`, no `out`), what can't
go on panics (`list[99]` out of range, `Dequeue` on an empty queue) — a
panic named as C#'s exception would be (`ArgumentOutOfRange`).

### Fixed-length native mutable arrays

A checked class method may take `ref T[]` when `T` is a supported scalar
(`u8`, `i32`, `i64`, `f32`, `f64`, `bool`). It is lowered to Rust
`&mut [T]`, with element writes directly targeting the caller's allocation.
A `ref` slice may be forwarded from an owned local or exclusive parameter
to another checked native method, but cannot be rebound, moved into a field,
returned, or aliased with another argument. Readonly `in` borrows remain
immutable. For a mutable slice, the index is evaluated exactly once before
the right-hand side, including compound assignments. The native backend
rejects mutable-iterator and constructor/ref cases rather than silently
changing ownership semantics.

Native `u8` values and flat arrays support exact byte reads, writes, literals,
allocation and comparisons as local code. Explicit casts from `u8` to
`i32` or `i64` zero-extend; the reverse unchecked casts retain exactly the
low eight bits. Native code uses primitive casts without allocation, while
the JVM masks the result of signed-to-byte conversion because its byte
storage is an int. Checked narrowing still panics on overflow on the JVM
and remains unsupported by native lowering. The provider wire ABI, byte
arithmetic and arbitrary collection views are unchanged. JVM byte arrays
use their established representation; the cross-backend fixture exercises
all 256 byte values, forwarding, index/RHS
order and allocation identity. This enables direct RGBA buffer borrowing
without intermediate packed words or an array conversion.

An immutable `foreach` over an ordinary readonly borrowed `u8[]`
uses a native slice iterator with byte-sized copied elements, including
explicit byte bindings and early break/continue. The checked loop item
type must exactly match the actual array item; mutable iteration and
generic byte collection views remain unsupported by this native subset.

Direct checked LINQ terminals on flat `u8[]` and concrete `List<u8>`
now use the existing byte storage. `Count`, `LongCount` and `Any`
inspect the length, `SequenceEqual` compares borrowed slices (including
mixed array/list operands), and array `ToArray` makes a detached byte
copy. No integer widening or intermediate collection is needed; the
native comparison permits rustc to choose its optimized byte equality
implementation. Dynamic byte collection interfaces and callback pipelines
are not added by this change. The native regression checks all 256 byte
values, empty inputs, boundary lengths, tail mismatches, detached copies,
mixed operands and refusal of a dynamic IEnumerable in generated Rust
debug and optimized builds. The public API is unchanged.

Contiguous byte windows now also use the existing checked range plan:
`Take`, `Skip`, `TakeLast`, `SkipLast`, and `Reverse`, followed by
`Count`, `LongCount`, `Any`, `ToArray`, `First`, `Last`, `Single`
or `ElementAt`. Native flat arrays and concrete lists retain byte
storage; positional results borrow a slice and only the final copy
allocates. JVM arrays retain their established unsigned int storage and
use direct range/cardinality, endpoint, or copy lowering. Dynamic
byte views, byte callbacks and numeric reductions are not added to
the native subset. The same fixture checks
1,859 input/count combinations on generated native debug/optimized Rust
and the actual JVM, including full 0–255 payloads, extreme counts, reverse
ordering, detached copies and invalid terminal cardinality/indexes.

Byte membership with `Contains` now accepts exact byte locals and
literals on those same contiguous arrays/windows. Native lowering
borrows the byte slice, and JVM array lowering uses the existing
primitive range membership loop; concrete JVM lists retain generic
enumeration. No intermediate window copy or byte widening is introduced
on the native path. The regression checks every possible needle (256)
against 1,859 input/count combinations for the array and native list
paths, including absent needles, 128–255, empty windows, reverse
direction and a literal needle. A potentially throwing indexed needle
continues to use general JVM evaluation even for an empty window;
native lowering still refuses unproven expressions and interface storage.

The same contiguous byte plan now provides `FirstOrDefault`,
`LastOrDefault`, `SingleOrDefault` and `ElementAtOrDefault`. Native
Rust uses an immutable lexical `Option<u8>` without changing the
dictionary storage, class fields, escaping method signatures or
provider ABI. Coalescing is lazy, null tests distinguish absent items
from byte zero, and a checked non-null local reuses the result.
JVM arrays use the existing optional range lookup on int storage;
concrete JVM lists retain generic enumeration. Generated native
debug/optimized code and JVM tests cover 1,859 windows, zero and
high-byte fallbacks, MIN/MAX and negative indices, single cardinality
faults, exact local narrowing, and a fallible fallback that is not
evaluated on a hit.

### Native providers using owned models

The public entry point and the decoded numeric wire signature of a
`mod` provider remain unchanged. Its checked function body can now use
the same project-local sealed class construction, mutable receiver calls,
borrowed arrays and checked class constants as ordinary native methods.
This does not add object values to provider signatures, permit escaped
borrows or add a runtime dependency. The real VLSI `FabricationQuote.ys`
and `FabricationBill.ys` fixtures reuse one owned 48-byte model rather
than repeat the billing rules in a provider and a Rust caller. The old
and new provider metadata are identical; the same 4096 nested-quote
cases execute in generated Rust debug/release and the actual JVM, with
identical rounded results and rejection of malformed inputs.

### Constant-sized native field storage

A sealed native class can initialize a flat primitive array with a checked
receiver-independent i32 expression, not just a length literal. Own literal
constants (including declarations later in the class) and public literal
constants of another native class share the normal expression resolver.
Addition, subtraction, multiplication, shifts and bitwise operations use
the same wrapping rules as ordinary native i32 code. For example, the VLSI
coordinate model can write `new f32[GraphChipIndex.SlotCount * 2]` rather
than repeat the board protocol size. Each constructed object still owns its
own buffer. The same proof applies to constant i32 scalar initializers and
fresh constructor-owned storage. It does not evaluate arbitrary static
calls, instance reads, overloaded operators, checked expressions, or
potentially faulting integer divisions. Existing runtime length checks
and ownership restrictions are retained.

The JVM generator qualifies own constant references in initializers when
a constructor's parameter would shadow them in generated Java. This
preserves the source binding instead of substituting an unrelated parameter;
the constructor body still reads its actual parameter. The shared regression
checks all 256 positions of the VLSI model, separate owned arrays, signed
zero and raw NaN payloads, later constants, wrapping arithmetic, and
shadowed constructor parameters on real Rust (debug/release) and JVM code.

### Native signed-width numeric expressions

Native value expressions support explicit unchecked `i32` ↔ `i64`
casts and exact decimal `i32`/`i64` suffixes, including the minimum value
written with unary minus. Widening sign-extends and narrowing retains the
low 32 bits; the Rust emitter uses a primitive cast, without allocation or
runtime dispatch. The JVM normalizes decimal suffix spelling so leading
zeros cannot introduce Java octal interpretation. Out-of-range positive
literals, fractional suffixes and checked narrowing remain rejected by
native lowering. This lets VLSI hash and rotate expressions use direct
width conversions rather than arithmetic workarounds. The same fixture
checks signed extremes and 65,536 deterministic full-width samples in Rust
debug/optimized and on the JVM against the platform's bit operations.
The shared signed binary promotion proof also accepts built-in
`i32`/ `i64` pairs with their checked result type. Comparisons produce
`bool`; arithmetic and bitwise operations sign-extend the already
evaluated narrow operand to `i64` and use the existing wrapping
operation. This preserves order, one evaluation per operand and the
width of inner subexpressions (e.g. `(i32.MaxValue + 1) + wide` wraps
before widening). Dynamic signed shifts retain their checked i32 counts
and masked count semantics. A VLSI-style readonly record can now use
`mask >= 0` and `(state << MaskBits) + mask` directly. Tests exercise
all binary widths 0–12 at the existing 4096-transition table budget,
wide offsets, signed extrema, explicit effect order, division/remainder
and 65,536 deterministic mixed-width patterns in real generated Rust
and JVM code. No new provider ABI, implicit narrowing, mixed
unsigned/float conversions, or checked arithmetic contexts are added.

The same proof is used by ready/pending scalar async expressions; these
still reject potentially failing integral division and do not need an
extra task for promotion. Returned values retain their checked type.
The LINQ total-expression proof now admits these exact promoted
arithmetic/comparison pairs if its existing purity and totality checks
pass. This enables unboxed JVM LongStream/IntStream.mapToLong and native
fused iterators for mixed signed predicates/projections; unsafe callbacks,
user conversions and unknown sources retain their previous behavior.

Actual generated `PrimitiveQueries.MixedCount` compares with the
ordinary generic Enumerable Where/Select/Where/LongCount sequence.
JDK 21, `-Xbatch`, pinned CPUs 3/4, five warmup pairs and seven
alternating batches of max(128,524288/length) queries; each mixes
positive/negative signed i32 thresholds and deltas. Median ns/query
and thread-allocated bytes/query:

| Elements | Generic CPU3/4 | Fused CPU3/4 | Bytes old→new |
|---:|---:|---:|---:|
| 16 | 254.31 / 249.39 | 46.59 / 46.16 | 1856→392 |
| 1024 | 5449.15 / 5717.98 | 1012.41 / 971.04 | 38336→392 |
| 16384 | 127272.63 / 125268.38 | 25620.41 / 24705.38 | 592784→392 |

The fused JVM stream has a fixed small allocation, not zero
allocations. Native class/record/async and LINQ parity tests execute
the actual authored source; no whole-game or specific SIMD instruction
claim is made. Reproduce with `YOG_KEEP_JVM=1 cargo test --locked -p
yog-script-build --test jvm_linq_pipeline
same_authored_primitive_queries_match_jvm_and_reference`, compile
`mixed_signed_bench.java.txt` as `MixedSignedBench.java` against the
generated classes and Java API jar, then run with
`java -Xbatch -Xms256m -Xmx512m ... MixedSignedBench`.

### Saturating integer arithmetic

`System.Math.SaturatingAdd`, `SaturatingSubtract` and
`SaturatingMultiply` accept two operands of the same type (`i32`,
`i64`, `u32` or `u64`) and return that type. An out-of-range
result clamps to the type's minimum or maximum (zero on unsigned
underflow); normal in-range results are unchanged. Rust mods can use
the corresponding standard primitive `saturating_add`, `saturating_sub`
and `saturating_mul` methods. Native Yog Script lowers directly to
those operations, with no conversion buffer, JNI call or allocation.
The JVM implementation uses primitive arithmetic and unsigned overflow
checks, including a high-half multiplication for `u64`.

The JVM emitter distinguishes overloads by their actual primitive
carrier: `i64`, `u32` and `u64` all have a Java `long` signature,
so colliding overloads receive distinct generated names. Authored
Yog Script uses the same method names on both targets.

The generated native debug/optimized probes and actual JVM fixtures
compare 12 operations over boundary values and 65,536 deterministic
pairs with Rust primitives and an independent BigInteger oracle.
This contract covers compiled native and JVM code.

### Packed graphics colors

`Yog.Graphics.Rgb332.Red/Green/Blue(u8)` expand channels to binary32
intensity in 0..=255, retaining fractional channels for lighting rather
than quantizing them to RGBA bytes. Import `Yog.Graphics` as an ordinary
namespace. Rust mods use the same codec via
`yog_api::graphics::Rgb332(packed)` or directly from `yog-graphics`.
Native Yog Script calls that Rust primitive directly (no host transport);
the JVM lowers to the primitive runtime class with a generated reflection
companion. An authored type with the same name is not treated as an SDK
intrinsic. The compiled targets preserve the multiply/divide order.

### Native binary32 arithmetic

Ordinary native methods and sealed-class scalar fields can now use
`f32` without widening to `f64`, including flat owned arrays and
readonly/mutable borrowed slices. The decimal `f32` suffix rounds directly
to binary32 (no intermediate double rounding); finite literals compile to
constant bit patterns, including exact public/private literal class constants. Arithmetic and comparison retain IEEE behavior
without fast-math reassociation or fused multiply-add. The explicit
unchecked conversions between `f32` and `i32`, `i64`, `f64` follow the
JVM's rounding and saturation, including NaN-to-integer zero. `Math.Abs`,
`Math.Min`, and `Math.Max` on exact f32 arguments are supported. Min/max
evaluate both arguments once in order and preserve JVM NaN propagation and
signed-zero ordering rather than using Rust's NaN-ignoring extrema.
Explicit unchecked conversions between `u8`, `u16`, `u32` and
`f32`/`f64` also preserve the unsigned magnitude. Converting a float
back truncates toward zero and saturates to the destination range, with
NaN mapping to zero. Both backends evaluate the operand once and retain
primitive storage; checked native casts and floating-point conversions
of `u64` are outside this subset.

Flat depth-buffer reads, writes, forwarding, compound assignments, and
readonly `foreach` share existing ownership proofs. The same source fixture
runs on a real JVM and native Rust in debug and release, including a decimal
midpoint and the least subnormal, NaNs/infinities, signed zeros, conversions,
edge arithmetic and in-place depth writes. NaN payload bits are not an
arithmetic portability contract. This change is local native lowering:
provider wire types and unsupported math functions remain separate;
async binary32 payloads are described below. The supported generic collection subset now
includes binary32 as described above.
Mixed-width implicit coercion and checked conversion contexts remain refused.
On an AMD EPYC 9V45, actual generator output compiled with Rust 1.100
`-O` uses scalar `subss`/`mulss` for the edge calculation and packed
`cmpleps` with `movups` in the depth-buffer comparison loop. There is
no widened f64 edge calculation, JNI call or conversion buffer. This is
code-generation evidence, not a complete VLSI renderer benchmark.

### Native binary32 value records and checked math narrowing

A positional record can now carry immutable binary32 fields, including other
supported records by value. For example, a projected screen vertex carries
three `f32` coordinates in 12 bytes and a triangle of three vertices in 36
bytes on the tested native target. Readonly methods can project components
and invoke checked readonly record methods; native sealed-class methods may
also take these values and read their components. A sealed class can now
construct a checked positional record, including nested records, directly
in a local or result. Both record and class bodies share the exact
constructor lowering; named arguments, custom initializers, conversions
and unsupported payloads are not silently lowered. A straight-line
readonly method returning such a value can receive the existing inline
hint because positional construction is an inline aggregate, not a heap
allocation. Native code uses the same
`YsName::new` and `ys_Name` getters/methods as integer records. No heap object,
JNI or change to the provider ABI is required. This is not a native lowering
of mutable `System.Numerics.Vector3` structs or record identity/equality.

The same checked native numerical descriptor now covers the bundled
`System.Numerics.Vector2` and `Vector3` values: construction, coordinates,
length, dot product, vector arithmetic and (for Vector3) cross product.
Readonly inline structs and readonly class fields can store, accept and
return these values directly through the SDK carriers, without allocating a
wrapper object. Native lowering requires the resolved bundled declaration,
including across source files; unrelated types named Vector2/Vector3 are not
treated as SDK vectors. The same checked value storage now permits concrete
one-dimensional arrays and Lists of vectors: whole elements can be replaced,
read by value and appended without boxing in native output. A fresh vector
array is zero-filled on both Rust and JVM (distinct mutable value storage on
JVM). Generated Java uses the common internal ValueStorage initialization
operation with a checked zero factory, not an authored adapter class. A read
detaches the value from array/list storage. The same descriptor supports
checked whole-vector assignment in mutable locals and private mutable fields,
and nullable vector parameters, locals and results without a wrapper class.
A nullable conditional or coalescing expression retains its exact Option
carrier on the native target and boxed absence on JVM when either selected
branch may be null. The coalescing left operand is evaluated once and the
fallback only when needed. Floating vector search/hash contracts, arbitrary
authored-struct defaults, rectangular arrays, coordinate-field mutation,
borrowed vector parameters and provider ABI serialization are not added by
this change.

The compiler now lowers exact `System.Math.Sqrt`, `Floor`, `Ceiling`,
and `Truncate` double calls using the corresponding Rust operations.
An explicitly widened binary32 argument and explicitly narrowed result,
such as `(f32)Math.Sqrt((f64)x)`, becomes the binary32 operation directly.
The integer-rounding functions are exact for binary32 input; the square
root of a binary32 number cannot double-round across a binary32 midpoint
at binary64 precision. A genuine f64 operand is not narrowed early.
The optimization requires the unshadowed bundled Math declaration and the
resolved exact overload, evaluates the operand once, and preserves signed
zeros and exceptional values (NaN payloads are not guaranteed).
Transcendental functions and paired sine/cosine retain their existing
unsupported native status; no approximation or fast-math is introduced.

The native and real JVM fixtures use 65,536 deterministic projected triangle
cases, special float bit patterns, nested records, offset copies, cross-class
calls and a side-effecting operand. Native tests compile both debug and
optimized code, verify the scalar layout, compare exact arithmetic bits
(except NaN payloads), and reject a shadowed Math declaration. The JVM API
and existing generated Java signatures are unchanged.

The actual generator also lowers the unchanged VLSI RasterTriangle bounds
to `f32.ceil()` instead of a double round trip. On AMD EPYC 9V45, Rust
1.100 `-O -C target-cpu=native`, emitted scalar sqrt/floor compile to
`vsqrtss` and `vroundss`; a slice loop uses packed `vsqrtps`.
In two pinned local runs (1,048,576 positive finite values, 32 passes,
median of nine alternating samples), the prior explicit f64 round trip
and the emitted f32 path produce identical bits, 0.1565/0.1561 and
0.1606/0.1649 ns/value. LLVM already merges both optimized loops:
no measurable speedup is claimed. The exact lowering also works in
unoptimized builds and does not depend on target-specific instructions.

### Native inline hints for checked value methods

A native public readonly instance method with exact scalar or supported
positional-record parameters and a scalar/value result may carry an ordinary
Rust `#[inline]` hint when its checked source is straight-line immutable local
bindings and a value return (or an expression body). Calls with ordinary
checked value arguments, record components, and bundled numeric intrinsics
can participate. This is a structural optimization hint, not an effect/purity
contract: Rust still makes the real inlining and code-size decision.
Methods with loops, mutable locals, direct allocations, array/index
processing, ref/in parameters, ownership transfers, mutable receivers, or
async lowering are not marked by this pass. It does not emit
`#[inline(always)]`, alter public symbol names, float rounding, ownership,
wire/provider ABI, or Java output.

The same checked shape policy also applies to readonly positional-record
methods. `MeshBufferCursor.ys`, used by the VLSI register writer, exercises
returning the same value-record type after a conditional circular transition.
All 65,536 register addresses, one- and three-component cursors, and their
wrap transitions agree on native Rust (debug/release) and actual JVM. The
optimized independent cursor consumer already inlines these particularly
small methods without hints; no separate speedup is attributed to the hint.

The actual VLSI FaceLighting and ViewVertex sources are native compiler
fixtures. A generated library and independent Rust consumer compile in
debug and optimized modes and compare 32768 binary32 triangle shades with
the original Rust formula. Negative tests keep excluded methods unmarked.
The real mod's generated unit gains two hints (FaceLighting.Shade and
RasterSegment.Steps). In the previous build FaceLighting.Shade was an
out-of-line call; in the optimized linked mod its call-site runs inline.
On AMD EPYC 9V74/Rust 1.100, CPU 3, 65536 faces repeated 16 times,
nine alternating samples, baseline 27.659/31.565 ns per face became
5.915/5.916 ns (4.7–5.3x; the original Rust reference 5.754–6.095 ns in
these runs). CPU 4 repeated 33.243→7.127 ns, with native Rust reference
7.149–7.782 ns. This restores the lighting-kernel parity rather than
claiming overall renderer acceleration. The full-frame and 1024-small-face
benchmarks retain identical images; their wall times have considerable
host noise and do not establish an overall FPS improvement.

### Native scalar dictionaries

A fresh local or private owned `Dictionary<TKey, TValue>` can use unboxed
native `HashMap<K, V>` storage for `i32`, `i64`, `bool`, `f32` and
`f64` keys and values. Floating keys are stored as canonical u32/u64
bit representations: all NaNs share one key, signed zeros remain distinct.
Canonicalization evaluates the key once before value/fallback expressions;
it does not alter the original floating payload of stored values. Only the bundled declaration is
recognized. The native subset includes the empty constructor, `Count`,
index reads/writes, `Add`, `TryAdd`, `ContainsKey`, `ContainsValue`,
`Remove`, `GetValueOrDefault` and `Clear`. It evaluates keys, values and
fallbacks exactly once, in source order. Duplicate `Add` and missing index
reads fail; floating-point value comparison follows the existing dictionary's
boxed equality (NaNs equal, signed zero distinct).

A direct scalar `TryGetValue(key) ?? fallback` now lowers to a copied
`Option<V>` and a lazy match; comparisons with `null` lower to presence
tests. The key is evaluated once; the fallback runs only on a miss, unlike
the eager second argument of `GetValueOrDefault`. The JVM uses a Java 17 type pattern and conditional for nullable scalars
and reifiable reference types (strings and non-generic classes), evaluating
the left operand exactly once without an eager default or closure allocation.
Fallbacks requiring hoisted control flow and non-reifiable or object-typed
reference coalescing are separate work.

The insertion-order contract is not removed: iteration, `Keys`, `Values`,
escaping dictionary references, arbitrary interfaces and general nullable
storage or service signatures are outside this native subset. These operations
are rejected rather than silently replacing ordered storage with unordered
storage. The JVM retains its general insertion-ordered implementation.

### Native ready tasks

A checked static or readonly instance `async Task<T>` method with primitive input and result types
(`u8`, `i32`, `i64`, `f32`, `f64`, `bool`) can use the native backend when its body is
provably non-throwing and every awaited value comes from the bundled
`Task.FromResult` contract or an exact static async method within the
selected native project lowered by this ready-only pass. Readonly instance methods can read scalar fields without borrowing them beyond the call. Immutable inferred locals may retain the same
completed task for repeated awaits. Its result is evaluated eagerly and
stored by value in the generated `YogTask<T>`; reading it never reruns
the method, allocates a future, starts a thread or blocks. Native project
output defines the task representation once.

This is the completed-success path only, not a pending-task scheduler.
`Task.Run`, `Task.Yield`, delay, cancellation, custom awaiters, task
identity, faulting arithmetic and callbacks are explicitly rejected by
this pass. The JVM retains its general async state machine and scheduler.
The same ready-task fixture is run on a real JVM and on native Rust to
check completion, repeated reads and integer overflow semantics.

A checked static async call with the exact resolved signature, positional
scalar arguments and scalar or void Task result lowers directly to the
generated Rust method. This includes public static async methods of another
class in the same selected native project; only the checked class receiver
and its authored public async member are eligible. An entirely ready project keeps the value-sized
`YogTask<T>` and no scheduler dependency; a discarded await of a proven
ready task evaluates the call once and reads its result. In a runtime-linked
project, the same call uses the actual callee's eager runtime Task. Passing
a saved scalar or void Task clones the shared handle (not the result or
work); passing a temporary transfers its handle. A proven ready scalar
can be materialized as an already-completed runtime Task when required.
Direct and repeated awaits observe that callee's outcome; fault,
cancellation and shutdown propagate without blocking or a forwarding
worker. Scheduler requirements are collected across all selected methods,
including a called void method containing a timer in another class. This
is the checked static-call subset only; arbitrary instance/virtual calls, foreign methods,
named arguments, implicit promotions and general generic payloads remain
outside the checked native path. Real cross-class tests cover both the
ready-only representation and a runtime-linked project with a shared pending
Task, repeated observation, fault/cancellation, void calls, a timer and
shutdown.

Native async binary32 shares the checked ordinary local scalar lowering:
`Task<f32>` and `Channel<f32>` retain binary32 payloads through ready
construction, owned pending input, eager channel read/write task handles,
fused awaits, readiness and channel completion. Floating division and
remainder (both f32 and f64) are non-faulting IEEE operations, including
zero divisors, infinities and NaNs; integer division and checked arithmetic
remain outside the ready subset. No new provider wire type, JNI crossing,
nullable payload or arbitrary generic lowering is implied.

The actual `ReadyFloatWork.ys` and `ChannelFloatWork.ys` fixtures run on
Rust in debug/release and real JDK 21. Ready identity and channel transport
retain even raw NaN payload encodings and signed zeros; arithmetic compares
IEEE values (NaN classification, not a particular propagated NaN encoding).
65,732 arithmetic pairs, decimal midpoint and least-subnormal literal
rounding, 4,108 raw payloads, and 256 suspended frames on
native two-worker execution exercise repeated awaits, bounded backpressure,
non-consuming readiness, cancellation and fault. The ready `YogTask<f32>`
is exactly four bytes. A local benchmark of the actual generated eager
`Repeat` method vs direct binary32 arithmetic (AMD EPYC 9V45/Rust 1.100,
CPUs 3/4, 65,536 values repeated 16 times, median nine) yields
0.908–1.056 vs 0.902–0.985 ns/operation, zero allocation/reallocation for
both paths. The optimized native binary merges the two benchmark wrappers
into one body containing `vaddss`, `vmulss`, `vdivss`; no binary64
widening or task scheduling overhead remains in this ready case. This is
parity for eager arithmetic, not a claim about pending throughput or JVM
boxing. Benchmark driver `ready-float-bench.rs.txt` is next to the fixture.


Byte payloads use the same local-only scalar path. The ready `YogTask<u8>`
is one byte; pending `Task<u8>`, `TaskCompletionSource<u8>`, typed
`WhenAll`/`WhenAny` and `Channel<u8>` preserve the unsigned range 0–255.
The fixtures exercise every byte, repeated observation, duplicate and
ordered join results, original winning tasks, channel backpressure and
fault/cancellation. Unsupported byte arithmetic and conversions are
still rejected by the ordinary checked operator rules. This does not
extend the provider wire ABI.

Native tasks also accept closed generated immutable positional records, including
nested records. A ready-only `YogTask<T>` stores the record inline, with the same
size as its generated Copy payload. Runtime-backed `Task<T>` and authored
`TaskCompletionSource<T>` preserve the concrete record type and use the existing
borrowed copy-value observation, including repeat awaits, aliases, static async
calls, faults and cancellation. Positional construction, primary-component
reads and whole-value local assignment are checked. `WhenAll` and `WhenAny`
now accept the same copy-valued positional records. The native runtime's
ordered dense result vector needs no `Default` bound: it is initialized from
the first successful value using ordinary Copy (never user-defined Clone;
no unsafe uninitialized memory). All positions are replaced exactly once
before publication, and a first fault needs no result allocation. The all-ready
compiler path constructs the exact record vector directly. The completed
array is read-only within the checked async frame (length and checked index,
including primary-component reads); arbitrary arrays, escaping or mutating
joined arrays, arbitrary objects, computed getters and record operators
remain unsupported. `WhenAny` returns the original
materialized winner, including faults and cancellation. No provider wire
format or native scheduler changes.

### Task cancellation and cancellable delays

Cancellation is a terminal outcome distinct from fault and success on
the JVM as well as native host tasks. `Task.IsCanceled` and both
`TaskCompletionSource.SetCanceled/TrySetCanceled` variants expose that
status. Await, Result and Wait rethrow cancellation. The existing
fail-fast WhenAll contract propagates the first observed unsuccessful
outcome (fault or cancellation); WhenAny completes successfully with the
winning task handle, not with that task's result. ConfigureAwait(false)
and generic-array adapters forward the same status, and queued logging
closes its drain on either fault or cancellation. All detached observers
are notified even if one throws. Generic TaskCompletionSource construction
retains its reified type arguments.

The JVM typed `WhenAll<TResult>` takes a stable snapshot of its input
task array before registering the join. Reusing the caller's array while
the original tasks are pending cannot change result order, duplicate
slots, or make the completion callback wait on another task. An exception
during typed result-array materialization faults the aggregate with the
original exception rather than leaving it pending. Completion observers
remain outside that operation: an observer failure is propagated after
all observers are notified, without replacing an already successful result.

A typed JVM join also preserves a closed generic result such as
`Task<List<Shared<i64>>[]>` or an authored nested generic class array.
The checked target type remains parameterized; the reified class literal
is the legal erased Java array class, and the compiler bridges only the
generic cast that Java cannot express directly. The runtime materializes
that exact component array, so the existing adapter returns it without
another array copy. Primitive and nonparameterized reference array
emission remains unchanged; repeated await, duplicate references,
empty arrays, failure and cancellation retain their previous semantics.

`Task.Delay(Seconds, CancellationToken)` and
`Task.Delay(TimeSpan, CancellationToken)` accept finite nonnegative
intervals on JVM. The same side tick queue drives expiry on a game thread;
off-side work uses the existing shared worker timer. Cancellation releases
the timer callback and registration; side-queue removal is posted to its
owner. Already cancelled tokens do not start a timer. The winner of a
concurrent expiry/cancellation race settles once. Token-bearing delays
cannot be persisted by saved async methods: the live cancellation source
cannot be recreated from a saved duration. Ordinary saved delays remain
unchanged.

Runtime-linked native generation accepts an immediately awaited checked
Seconds literal or ordinary Seconds/TimeSpan parameter with an optional
ordinary checked cancellation token parameter. It
fuses cancellation selection and the timer into the existing typed
frame and requests the Timers driver, without a child task or scheduler.
Cancellation wins if both branches are ready in one poll; an already
cancelled token completes without an entered scheduler. Dropping the
losing future releases timer and token observation. A None token follows
the direct timer path. An inferred immutable local delay handle starts
its monotonic deadline at the call and supports status properties and
repeated awaits. It uses one independently scheduled producer frame, not
a speculative first poll or a second supervisor. A pre-cancelled valid delay
returns a cancelled child without scheduling anything; invalid dynamic
cancellable durations fault the caller before it can observe a handle.
Dropping a handle or another scheduler's observer does not cancel the
producer; cancellation from its token or shutdown of its owning scheduler
does. A caller that only inspects the child and never suspends does not
allocate a pinned parent frame. A native game-side tick scheduler remains
unsupported.

### Native pending Task inputs (experimental runtime link)

The standalone generator selects the supported runtime ABI automatically with
`script File.ys`; mod generation adds the published `yog-script-runtime`
dependency when its checked source needs it. Static async methods
can take ordinary owned scalar `Task<T>` parameters, await them repeatedly,
store scalar results in immutable locals and return a scalar result.
Rust compiles each generated `async move` into a typed stackless resume
frame. The generated `yog_scheduler_plan(workers)` is a const compute-only
plan when the unit only observes task inputs: they require wakeups but no
I/O or timer driver.
The caller selects worker count and enters its scheduler with
`Scheduler::with_context` when creating pending work.

A frame begins eagerly on its caller and, if it suspends, the same pinned
future is scheduled on the entered multi-threaded runtime. An already-ready
frame completes immediately; faults and cancellation propagate to all
observers. Runtime-linked units expose one `Task<T>` type, including proven
ready methods; ordinary ready-only units still elide the runtime. The
pending frame currently uses a pinned allocation. Yield, arbitrary generic
values, captured instance receivers and general async
method calls remain separate compiler work. The JVM and native fixture
exercise identical authored code, completion order and repeated observation.

Static runtime-linked methods can immediately await a checked literal
`Task.Delay(250ms)` or another Seconds suffix, or an ordinary Seconds or
TimeSpan parameter. The compiler resolves
the bundled overload, folds the duration to JVM-rounded nanoseconds and
fuses the unobserved delay into the enclosing state machine. This avoids
creating an independently scheduled child task/completion. The unit's
compile-time plan enables the timer driver only when such a delay exists;
the same worker pool wakes parked frames. It does not simulate Minecraft's
side-tick synchronization context. A dynamic Seconds parameter is f64;
a bundled TimeSpan parameter uses a transparent signed i64 tick value
(`TimeSpan::from_ticks` at the native host boundary). Uncancelled delays
round and saturate as JVM Math.round and clamp nonpositive results to zero
on the shared timer driver. Zero still schedules rather than promising a
synchronous completion. Cancellation-aware Seconds validate finite
nonnegative nanoseconds less than 2^63, while TimeSpan multiplies its
signed ticks by 100 with exact overflow checking; validation wins over
an already-cancelled token, matching the JVM. Valid literals are folded
at compile time. No child completion, extra timer worker, or JNI is used.

`DynamicDelayWork.ys` runs on actual JVM JDK21 and generated Rust Debug/Release:
negative and zero unobserved delays, NaN, signed extremes, fractional
nanoseconds, exact tick overflow, 256 suspended frames on two workers,
pre-cancelled/invalid inputs and cancellation after an upstream task
completes. `DelayTaskWork.ys` additionally checks eager local handles,
repeated observation, detached timers and validation before observation on
both targets. Arbitrary duration expressions, general TimeSpan operations
and escaping task aliases are not yet lowered. On shutdown a suspended
native frame is cancelled, not left waiting on a timer.

The local `delay-task-bench-driver.rs.txt` can be appended to the
generator's `script --runtime DelayTaskWork.ys` output and built in a
temporary Cargo binary linking the source runtime, in Release with thin
LTO and one codegen unit. Its pre-cancelled 60-second delay comparison
uses 262,144 calls per batch, ten batches per implementation in ABBA
order. On a local Rust 1.100.0 worker the generic eager-future model
allocated twice (456 bytes total) per completed parent; generated
specialization allocated once (24 bytes, the shared parent result).
Median instrumented time was 115.9 vs 63.9 ns per call. This is a
pre-cancelled call microbenchmark, not a pending timer throughput or
Minecraft performance measurement.

### Cancellation context in native state machines

In runtime-linked scalar async methods, an ordinary owned
`System.Threading.CancellationToken` parameter and explicit
`token.ThrowIfCancellationRequested()` statements are checked against the
bundled declaration. Cancellation points before or after an await are
preserved, and an awaited upstream task is not implicitly cancelled.
A body containing checks but no suspension returns the successful or
cancelled task directly, with no pinned frame or worker scheduling. A
suspending body uses the same typed frame and plan as other Task inputs.

The native host's `CancellationTokenSource` supports linked parents and a
non-cancellable default token. Linked sources retain the existing completion
signals (deduplicated at construction) instead of launching forwarding
tasks. Each observer unregisters its own wakers on drop. A fused
`CancellationToken::race` provides cancellation-first selection at suspension
points, with a direct path for None; it does not roll back side effects.
Native source drop cancels its lifetime. Both backends now distinguish
terminal cancellation from ordinary faults. Authored native source construction and deadline operations are supported
in the linear runtime-linked subset below; callback registration and general
channel/select lowering are not part of this subset.

### Native in-memory channel foundation

The runtime supplies typed bounded and unbounded many-producer,
many-consumer channels and clonable reader/writer endpoints. Four full modes
(Wait, DropNewest, DropOldest, DropWrite) share a single admission and buffer
lock. Wait-mode `try_write` returns the original owned item on failure.
Accepted values move out once in FIFO order. Drop modes publish the new
state before disposing the displaced value outside the lock. A channel can
therefore carry move-only native payloads without boxing or copying them.

Fused native send/receive/readiness futures use the existing Tokio Notify
and compute-only worker scheduler, not a second pool. Notify's broadcast
generation is captured before examining the condition; wakeups occur at
empty-to-readable, full-to-writable and close transitions. No lost wakeup
between checking state and first polling the notification, no worker
blocking or busy-wait. The existing cancellation token's selection
unregisters dropped waiters. Accepted items cannot be rolled back;
not-yet-admitted cancelled/dropped sends dispose their owned payload.
A competing producer can win admission after a notification; strict FIFO
fairness between waiting producers is not promised.

Completion closes admission, rejects blocked writes and releases all
observers outside the lock; already accepted items drain before the shared
TaskCompletionSource settles. The JVM previously had a split
try-write/register race and admitted pending writes after completion; it
now performs admission atomically, captures readiness under the monitor,
rejects waiting writers and uses Task's existing all-observer publication
to prevent one failing observer from stranding the others.

Tests cover native move-only values, all four overflow modes, 256
concurrent close/admission/drain races, cancellation and discarded-value
reentrancy; 8 producers and 4 consumers exchange exactly 8192 items with a
17-item buffer on two real workers; 25 parallel release repetitions.
The actual JVM fixture compiles YS Channel construction and checks all
four modes, 256 close races, failing observers, 4096 exact deliveries with
4 producers/4 consumers and a capacity-one channel. Native compute-mode
throughput on AMD EPYC 9V45/Rust 1.100, CPUs 3/4, two runs, median seven
samples of 65536 delivered values: capacity 1, 2.578/3.655 million items/s;
64, 12.450/9.942 million; 1024, 13.827/10.273 million. These are native
host measurements, not comparisons with the JVM or a full-game benchmark.

Runtime-linked native generation now also accepts ordinary owned bundled
`ChannelReader<T>` and `ChannelWriter<T>` parameters for the checked copy-valued
async subset (`u8`, `i32`, `i64`, `f32`, `f64`, `bool`, and generated
immutable positional records, including nested records). An immediate
`await reader.ReadAsync()`, `await reader.WaitToReadAsync()` or
`await writer.WriteAsync(value)` lowers to the shared runtime's read,
readiness or send future in the enclosing frame. This preserves backpressure,
non-consuming readiness, fault on closed receive/send and eager completion
when already ready, without a child Task or scheduler. The compile-time plan
is Compute unless other operations require timers. The checked endpoint type,
resolved method and item type must identify the bundled declaration; user
classes with the same names are not intrinsic calls.

The runtime-linked async subset now also constructs immutable local
`Channel<T>` values with `Channel.CreateUnbounded<T>()` or
`Channel.CreateBounded<T>(capacity[, mode])`, where capacity is an exact i32
expression and the optional mode is one of the checked bundled enum cases.
The checked host factory refuses nonpositive capacities as the same
terminal fault as the JVM; large positive capacity is not preallocated.
An ordinary owned root parameter is also supported, with cloneable native
root and endpoints sharing the same admission state. Read/write endpoints
can be bound once to locals or accessed directly by the checked Reader and
Writer properties; immediately awaited operations still use one frame.
`TryWrite` and `Complete` use the same synchronous queue operations, and
`await reader.Completion` observes the shared drain outcome.
Record-valued channels reuse the exact same generated Copy layout as
native tasks: roots, endpoints, factories, bounded admission, materialized
receives, `TryRead` with checked nullable narrowing/lazy fallback, and
`await foreach` retain the concrete record type. The existing generic queue
stores values directly without boxing or a new runtime representation.
The actual RecordChannelWork fixture checks ordered transfer, shared
handles, cross-class forwarding, backpressure, cancellation and closed
receive faults on native and JVM. Arbitrary reference objects and arrays
remain outside this native compiler subset.

The checked `ChannelReader<T>.Count` property now reads the same queue's
buffered item count via a checked i32 conversion. It neither consumes an
item nor creates a worker/Task. The actual generated native and JVM
factory fixtures compare counts before a write, while another write is
pending, after admission, at closure and after the drain. The property is
not a reservation and remains an observation under concurrent reads.
The bundled scalar `ChannelReader<T>.TryRead()` also lowers to the native
queue's immediate read, returning a local `Option<T>`, not a Task. The
checked nullable result can be held in immutable inferred locals across
awaits, discarded, tested against null, or consumed by a lazy `??`
fallback (including an awaited fallback). A miss on an empty or drained
channel never registers a receive; removing an item admits a waiting
writer through the existing queue operation. No nullable task payload,
escaping nullable ABI, arbitrary object item, or general async iterator
support is implied. Generated Rust and the real JVM library are exercised
with the same source, including zero/false, floating-point raw bits,
backpressure, completion, shared endpoints and lazy fallback.
Checked direct `await foreach (let item in reader.ReadAllAsync())`
now lowers to a single native frame with an eager initial poll and a
`while let Some(item) = reader.read_next().await` loop. The bundled
channel and both async iterator interfaces must be unshadowed; the
element type must match the checked scalar item. The endpoint is
bound once. No async iterator object, per-item completion Task or
pending receive registration is introduced. Empty channels suspend
without busy-waiting; closure drains accepted items and terminates
normally. Mutable inferred scalar frame locals, exact primitive
assignments, scoped scalar locals, conditional branches, nested
channel loops, break/continue and supported awaits are checked.
An explicit readonly scalar binding must match the checked channel item
exactly. A scalar return from any depth of those channel loops settles
the enclosing frame directly; a supported await in its expression uses
the same frame and propagates the original fault or cancellation.
A body containing only a return lowers to one conditional receive rather
than an artificial loop. No subsequent item or fall-through statement
is evaluated after a return. Breaking likewise leaves unread values
in the shared channel; cancellation of a pending receive does not
reserve a later arrival. Arbitrary async iterator parameters/aliases,
iterator generation, non-scalar objects and mutable foreach bindings
remain outside this subset. The JVM
retains its existing general async iterator implementation. The bundled
channel iterator has no resource-owning disposal work on early return;
this is not general async iterator disposal parity. A common authored
fixture verifies eager completion, wrapping, shared endpoint lifetime,
ordered bounded relay, an awaited gate, nested loops, early break and
return, lazy fall-through, a second explicit awaited receive, pending
return success/fault/cancellation, and raw floating payload on both
backends. Native scheduler shutdown cancels a suspended reader or return
expression without consuming a later value.
Checked ordinary scalar `if`/`else` and scoped blocks can also return
from the enclosing native async method, including a terminal conditional
whose branches both return. Branch locals are scoped compiler bindings;
outer mutable scalar state remains in the same frame. Exact return types
and all possible suspension/failure paths are checked before selecting the
result wrapper. A labeled scalar result block converges early and final
returns without a child Task. A proven synchronous non-failing method
still returns its existing eager value-sized task in standalone lowering;
runtime-linked synchronous cancellation checks settle the existing Task
without scheduling, and potentially pending methods use one eager-polled
frame. A branch that is not selected never evaluates its await, receives
from a channel, or performs its cancellation check. Shared channel-loop
control flow uses the same scoped scalar machinery, but still settles the
runtime frame directly. Arbitrary object/task locals inside branching
scopes, general iterator loops, implicit return conversions and checked integral
failure remain outside the checked subset. Real generated Rust debug and
optimized code and JVM fixtures verify nested and exhaustive branches,
mutable scalars, integer wrapping, an awaited condition, skipped faulted
or cancelled work, chosen success/fault/cancellation, conditional receive,
and synchronous cancellation bypass. This is control-flow coverage, not
a benchmark or a claim of full async-language parity.
Checked ordinary scalar `while` loops now use the same flow proof:
the Boolean condition is evaluated on each iteration, including after
continue and after a suspended body, in the enclosing frame. Scoped
scalar locals, nested loops, break/continue, direct supported awaits
(including the condition), cancellation checks and exact early return
are preserved. A purely ready scalar loop still has a value-sized
standalone Task and no runtime scheduler; runtime-linked synchronous
checks still settle without a pinned future. Tests execute the same
source on real Rust debug/optimized and JVM: zero iterations, nested
loops, wrapped accumulation, awaited channel conditions, skipped and
unread items, selected return success/fault/cancellation, and shutdown of
a suspended receive. No implicit suspension is inserted into a synchronous
compute loop; this does not implement preemptive scheduling.
Checked scalar `for` and `do-while` extend the same frame and lexical
scope proof. The counted-loop initializer is evaluated once, the step
only after a completed or continued iteration, and a do-while condition
only after the body or continue. Generated labels encode the actual
control edges; they do not allocate a closure or create a child Task.
Nested loops select the nearest edge, while a return settles the
enclosing method. Real native debug/optimized and JVM fixtures cover
zero iterations, lexical reuse of the initializer name, awaited steps
and conditions, early return/fault/cancellation inside a nested channel
loop, unread tail items, and scheduler shutdown at a suspended step.
The same limits on checked scalar expressions and locals remain; these
loops do not introduce implicit suspension or preemption.


The bundled `ChannelReader<T>.ReadAllAsync(CancellationToken token)`
overload is now available on both backends; the parameterless overload
remains unchanged at the source surface. Native copy-valued channel iteration
binds the endpoint and proven token once in the enclosing frame, and
awaits `read_next_cancellable(ys_token).await?` directly. The shared
cancellation selector checks the token before polling the receive; None
uses the existing fused receive without registering a cancellation
observer. Cancelling an empty suspended receive leaves any later item
untouched; a receive that already committed remains successful. The JVM
shares one channel enumerator for both overloads. Its cancellable
readiness observer owns no item, is removed from the channel when
cancelled, and releases its token registration on settlement. No token
callback or task continuation is invoked under the channel monitor.
The token applies to enumeration, not to an unrelated await in the loop
body. Cancellation settles the original task as cancelled, not faulted
or falsely completed. Checked tests use the same authored source on the
real JVM and generated Rust (debug/release), with pre-cancelled ready and
drained channels, a pending read, cancellation between items, None,
eager success, an unrelated body await, 128 concurrent writer/cancel
races per run, and JVM registration cleanup after both cancellation and
success. No item can be lost to a cancelled readiness observation.
Arbitrary native async iterator parameters and cancellation of an
unrelated awaited task remain separate features.

The editor now classifies an applicable resolved bundled method (such
as ReadAllAsync) as a method when it lacks a project declaration;
it does not fabricate a definition/navigation location. Semantic
regression checks await/async, the reader and scoped variable binding.
The explicit scalar binding and awaited return also preserve declaration
references in the real stdio LSP server's semantic tokens and document
highlights.

An isolated native generated-frame benchmark uses a prefilled closed
channel (creation/fill excluded), compared with a reference loop
materializing readiness and read Tasks through the same runtime.
AMD EPYC 9V45/Rust 1.100, CPU 3, 7 alternating samples of 128 drains,
instrumented allocator counts included in timings. 16/256/4096 items:
129.70/116.05/107.48 ns/item versus 29.74/20.70/19.63 ns/item.
Allocation/reallocation operations per 4096-item drain are 8196 versus
3 (outer task/observer); no per-item completion allocation. This is
not an earlier product implementation comparison or game throughput.
Reproduce with `cargo test --locked -p yog-script-build --test
native_pending_task local_native_channel_iteration_cost -- --ignored --nocapture`.
Checked immutable aliases of a channel root, reader, or writer now clone
only the reference-counted native handle, not the queue. A shared capacity,
pending admission, count and completion remain visible through both names.
The dual-backend factory regression fills a one-item channel through one
writer alias, awaits admission via the reader alias, closes through the root
alias and drains through the original root. Other object aliases are not
implicitly promoted to native channel handles.

Completion authority is allocated only on first observation. Publication
precedes the observer's closed-and-drained check: a drain before
publication is detected by that check, while a later drain sees the
authority. All outcome publication occurs outside the queue lock.
If no observer requests completion, closing/draining the channel allocates
no completion Task or result. 256 close/drain versus first-observer races
exercise this contract on actual workers and threads.

On AMD EPYC 9V45/Rust 1.100, real generated ChannelFactoryWork.RoundTrip
(capacity one, immediate write, close, read) at 65536 operations per sample,
median nine, two pinned ABBA runs: CPU3 260.873/254.509 ns before lazy
completion →194.519/202.048 ns after; CPU4 257.125/273.304→209.064/198.751 ns.
Allocation/reallocation calls fell from six to four per round trip.
This compares the same generated source and queue runtime before/after
lazy completion, not end-to-end scheduler throughput or JVM latency.
The local fixture driver can be appended to the generated source and
compiled in a Cargo project referencing the source yog-script-runtime.

Materialized immutable local channel-operation Tasks now use the same
queue transition machinery. A ready send/receive uses the existing ready
Task storage; a suspended send, receive or readiness observation registers
its completion authority under the queue lock (no separate scheduled
frame, forwarding thread or busy polling). Deferred writers are admitted
FIFO when a read frees capacity, atomically before a racing close or
write; an arriving item is delivered once to a registered task reader.
Readiness observes admission without reserving the item. These authorities
are independent of observers and only exist when an operation actually
waits. Close rejects the remaining waiting sends/reads, while already
admitted items drain normally. Dropping the last endpoint abandons pending
authorities; stopping a scheduler that observes a materialized operation
does not cancel the channel producer. Fused futures still use Notify and
compete for the remaining items and capacity. No strict fairness between
fused and materialized waits is promised.

The checked runtime-linked generator accepts inferred immutable local
Tasks from ReadAsync, WriteAsync, WaitToReadAsync and Completion, repeated
scalar or void awaits, and the bundled nonblocking status properties.
Immediate awaits still lower directly into the enclosing frame. The same
authored ChannelTaskWork fixture runs on JVM and generated Rust in debug
and release, including a write admitted before close, repeated observations,
a read begun before the enclosing frame reaches its await, detached
operations and 256 suspended frames. Native host tests exercise 4096
unique values without a worker, 256 concurrent register/read/close races,
and observing scheduler shutdown without cancelling a pending receive.

On AMD EPYC 9V45/Rust 1.100, pinned CPUs 3/4, two runs per CPU,
65536 ready round trips per sample and median nine: actual generated
ReadyHandles versus a deliberately separate eager Task::start for each
operation uses 6 instead of 8 allocation/reallocation calls per round
trip (260–274 ns vs 291–302 ns). This is a reference implementation,
not a previous compiler feature. The previously fused RoundTrip is
near parity compared to the exact prior runtime (187–203 vs 193–199 ns,
four allocations on both). The no-pending fast path preserves the fused
route; no full scheduler throughput or JVM latency gain is claimed.

Dynamic full-mode variables, arbitrary channel aliases and escaping Task
values, general native generics and nullable payload parity, language-level
select and strict waiter fairness remain outside this subset. Existing
Java signatures and the generated provider ABI are unchanged.

### Reschedulable cancellation deadlines

The JVM's `CancellationTokenSource.CancelAfter(TimeSpan)` replaces the
previous deadline on the existing Yog ThreadPool. A delay of -1ms disarms
the deadline: other negative durations and timer-range overflow fail
explicitly. Cancellation selects every registered callback once under
the source gate, then invokes all selected callbacks outside it. A
registration disposed before selection does not run; disposing one after
selection does not synchronously wait for or suppress that selected
callback. Callback failures are aggregated, not allowed to strand later
callbacks. Linked sources unregister from both parents on cancellation or
disposal, including registration races with an already-cancelled parent.
Source disposal releases timers and subscriptions without requesting
cancellation; the disposed authority cannot be used to cancel or schedule
another deadline. Already-cancelled tokens still observe terminal state.

The Rust host runtime supports
`CancellationTokenSource::cancel_after(&scheduler, duration)` and
`clear_deadline()`, using the existing Tokio timer driver
and a single suspended frame per armed deadline. A replacement claims the old
registration atomically or observes that the old timer already won; the
cancellation outcome is published outside the source gate. A missing timer
driver or unrepresentable duration fails before revoking the active timer.
Manual cancellation, linked parent cancellation and native source drop
stop outstanding deadline work. Scheduler shutdown drops its pending timer
without inventing a deadline expiry; a live source can subsequently be
rearmed on a different scheduler. No new executor or worker pool is created.
Native host source drop retains its established cancellation semantics,
unlike explicit JVM source disposal.

Runtime-linked linear async Yog Script may construct the bundled
`CancellationTokenSource`, read its Token and status, Cancel, CancelAfter,
disarm and Dispose, with the original token usable across awaits.
The generated Rust source owns the same runtime authority through a
lifetime wrapper; releasing it disarms the deadline without
cancelling detached child tasks or faulting surviving tokens.
JVM async machines release fresh immutable untransferred disposable
locals from a linear method scope in reverse order before settling the task,
preserving primary and suppressed cleanup failures. Other ownership scopes,
transfers, saved/reloaded cancellation sources and callback registration
in generated native code are outside this parity claim.

The bundled Linked(a, b) factory is also lowered for immutable inferred
owned source locals. Unlike native host linked leases (a permanent flattened
union), these authored sources own detachable notifications on both parents
and their own completion. The first terminal signal selects cancellation
synchronously without a forwarding task or timer; Dispose releases the
registrations without cancelling. Parent completion before attachment,
duplicate parents, None, nested sources, manual cancellation, deadline
expiry and scope-end cleanup are covered. The JVM terminal cleanup recognizes
this exact fresh factory as well. This does not yet include arbitrary
factory/ownership analysis or user callback registration.

## On the JVM

- The collections are the runtime's, by hand (`[Intrinsic]`), in
  `dev.yog.script.collections.generic`: the interfaces Java interfaces of
  the same names and chain (`IList<T> extends ICollection<T>`),
  `IEnumerable<T>` also Java's `Iterable<T>` (so `foreach` and the rest of
  the JVM go through any of them); a property of an interface or of a
  runtime type is its getter there (`xs.Count` is `xs.Count()`), an
  indexer `get_Item` / `set_Item`.
- `List<T>`, `Dictionary<K, V>`, `HashSet<T>` are Java's `AbstractList`,
  `AbstractMap`, `AbstractSet` over what they hold — their own, or a Java
  list or map they're a view of: Yog's values' lists and maps are given to
  Yog Script as `List.view(…)` / `Dictionary.view(…)`, not copied, and a
  Yog Script list handed to Yog is a `java.util.List` as it is.
- `Dictionary` keeps C#'s order: insertion. `HashSet` too (C#'s is
  unordered; a fixed order keeps a game's runs the same).
- A collection expression is made as C#'s collection initializer does:
  `new List<T>()`, then `Add` each item (`Add(k, v)` each entry, every item
  of a spread); an interface wanted (`IEnumerable<T> xs = […]`) makes a
  `List<T>` (a `Dictionary` for entries).
- LINQ is lazy as C#'s: `Where` gives an `IEnumerable<T>` that runs when
  it's gone through, every time anew (a Java stream made per pass: no
  one-shot rule). Overloads Java's erasure can't tell apart in one type
  are numbered (`Sum`, `Sum$1`, … in their declared order).

Where Java can't hold .NET's shape as it is, the names give way, never
the shape: a method Java's erasure can't tell from one it inherits, or
one hiding it (`ISet<T>`'s `new bool Add(T)` over `ICollection<T>`'s
`void Add(T)`, `IDictionary<K, V>`'s `Remove(K)` over
`ICollection<KeyValuePair<K, V>>`'s `Remove(T)`), is named after its type
in Java (`ISet$Add`, `IDictionary$Remove`); what implements it takes that
name, explicit implementations theirs. `IReadOnlyDictionary<K, V>` and
`IReadOnlySet<T>` as .NET's (`Dictionary`'s `Keys` an `ICollection<K>`,
its read-only one an `IEnumerable<K>` by explicit implementation); what
only reads a collection is `readonly`, so it's called through `in`.

## Delegates and events

As .NET's: a delegate is a type declared (`delegate void Action<in T>(T
obj);`), `System`'s among them — `Action<…>`, `Func<…, out TResult>`,
`Predicate<in T>`, `Comparison<in T>`, `Converter<in TIn, out TOut>`,
`EventHandler<TEventArgs>` (with `EventArgs`) — each a file of its own,
none known to the checker by name. An `event` is a member of any
delegate type: `+=` / `-=` subscribe and leave, `Invoke` (or `?.Invoke`)
raises it. Yog's events (`Player.Join += e => …`) are `event`s of the
surface's delegates.

## Reflection and expression trees

As .NET's: `System.Type` (`typeof(T)`, `x.GetType()`), and in
`System.Reflection` `MemberInfo`, `FieldInfo`, `PropertyInfo`,
`MethodInfo`, `ConstructorInfo`, `ParameterInfo`, `BindingFlags`, the
attributes read by `GetCustomAttributes<T>()`; in
`System.Linq.Expressions` `Expression<TDelegate>` and its nodes.

**What a type is comes from its declaration, never from Java.** Java's
classes know Java's names (`Integer`, `ValueTuple2`, `ISet$Add`), not Yog
Script's (`Int32`, `ValueTuple<T1, T2>`, `Add`), and erase generics. So
the compiler writes, beside every type it compiles, its description: a
`$TYPE` (`dev.yog.script.Type`) of its name, namespace, kind, type
parameters, base and interfaces, and — built when first asked for — its
members, each in Yog Script's terms (its name, its types as `Type`s, its
attributes as the objects they are), each with what reads, writes or
calls it (a lambda written next to the member, so `private` ones are
reached as C#'s `BindingFlags.NonPublic` reaches them). The library's
types get theirs the same way; the runtime's hand-written ones
(`[Intrinsic]`, `[Host]`) from a generated companion (`*Type` in
`dev.yog.script.reflection.library`), made from their `.ys` declarations
— one truth, no tables.

At run time `Type.Of(x)` finds a value's `Type` by its class (its
`$TYPE`, or the library's companion: `Integer` is `Int32`). A Java class
Yog Script doesn't declare is seen by its Java name, without members.

On the JVM an object doesn't keep its generic arguments, so every generic
class made by `new` keeps them (`Typed`) — the compiler's and the
runtime's collections alike: `new Box<i32>(…)`, `new List<string>()`,
`[1, 2]` keep their arguments and `GetType()` gives `Box<Int32>`,
``List`1[System.String]``, as .NET's. Each list of arguments is a constant
of the source's class, worked out once; generic code not knowing its `T`
makes one without (its `GetType()` the definition).
A value type's `T?` is `Nullable<T>` (`typeof(i32?)`); a reference's `?`
is the type itself. A generic method's `MethodInfo` is
called erased (`MakeGenericMethod` gives the same method).

**Expression trees**: a lambda given where an `Expression<Func<…>>` is
wanted is compiled twice — as the tree of its nodes (`ParameterExpression`,
`ConstantExpression`, `MemberExpression`, `MethodCallExpression`,
`BinaryExpression`, `UnaryExpression`, `ConditionalExpression`,
`NewExpression`, `LambdaExpression`, each with its `NodeType` and `Type`,
members as `MemberInfo`s) and as the lambda itself, which is what
`Compile()` gives. Trees made by hand (`Expression.Add(…)`) are compiled by
an interpreter of the nodes.

## Steps

0. The language under the library (done): indexers, `value` / `field`,
   the folders as namespaces, delegates declared and events of any
   delegate type, operators (`operator +`, `==`, `implicit` / `explicit`
   conversions), methods overloaded by their parameters. A library
   type's members are read in its own namespace wherever they're reached
   from; a type name nothing in reach declares is YS0035.
1. `System.Collections.Generic`'s interfaces and `List`, `Dictionary`,
   `HashSet`, `KeyValuePair` (done: the checker reads their members off
   the declarations, `foreach` goes through any `IEnumerable<T>`, the
   built-in list and map types and the JVM tables for them are gone);
   `System`'s `IEquatable`, `IComparable`, `IDisposable`, `Math` (the
   runtime's, .NET's set) and `String`'s members (`[Host]`) — done: no
   table of the library's names is left in `yog-script-java`.
1a. (done) Arrays, as C#'s. `T[]` written and made (`new
   i32[n]`, `new[] { … }`, `i32[] xs = [1, 2];`), jagged `T[][]` and
   rectangular `T[,]`; `Length`, `Rank`, the indexer, `foreach`; an array
   is an `IList<T>` / `IReadOnlyList<T>` (`System.Array`'s statics:
   `Sort`, `IndexOf`, `BinarySearch`, `Reverse`, `Resize`, `Fill`,
   `Copy`, `Empty<T>()`); C#'s covariance of reference arrays. On the JVM
   Java's arrays (`int[]` for `i32[]`, no boxing), seen as an `IList<T>`
   by a view where one is wanted (`Array.AsList`). `Split`, `ToArray`
   and the game's arrays give arrays, as .NET's. What changes an array
   takes it `ref` (`Array.Sort(ref xs)`), what reads one `in`; on the JVM
   a runtime method's `ref` gives the value back (`xs = Array.Sort(xs)`),
   and a generic `T[]` result is made the array wanted (`Array.Of`).
   Calls take type arguments (`Array.Empty<i32>()`).
1b. (done) Right after arrays, what the collections still missed:
   - variance applied: `IEnumerable<out T>`, `IComparer<in T>`, a
     delegate's `in` / `out` — a `List<Derived>` goes where an
     `IEnumerable<Base>` is wanted (Java's wildcards where it lowers);
   - `equals` / `hashCode` on the JVM from a type's `Equals` /
     `GetHashCode` (a struct's from its fields by default, as .NET's
     `ValueType`), so sets and dictionary keys find a struct by value;
   - a class's property implementing an interface's (`Count`) lowered as
     the getter Java's interface wants (beside its field);
   - `System.Object` declared (`Equals`, `GetHashCode`, `ToString`,
     virtual), every type's base: `override` finds it, `5.ToString()` and
     `x.Equals(y)` are there; what a type doesn't answer itself runs on
     the runtime's companion (`host.Object`).
1c. (done) Explicit interface implementations, as C#'s
   (`void ICollection<T>.Add(T item) { … }`): a member reached only
   through its interface. On the JVM each member has a Java name: its
   own, unless Java couldn't tell it from one it inherits (the same
   parameters once generics are erased, yet another signature — `ISet`'s
   `new bool Add(T)` over `ICollection`'s `void Add(T)`, `IDictionary`'s
   `Remove(TKey)` over `ICollection<KeyValuePair<…>>`'s `Remove(T)`), then
   one of its type's (`ISet$Add`); an implementation takes the name of
   what it implements, an explicit one too. The checker notes which
   method a call chose, so the compiler writes that one's name.
1d. (done) `ISet<T>.Add` gives its `bool` (`new bool Add(T item)`), `HashSet<T>`
   implements `ICollection<T>.Add` explicitly — as .NET's.
1e. (done) `IDictionary<TKey, TValue>` is an
   `ICollection<KeyValuePair<TKey, TValue>>` again; `Dictionary` implements
   its `Remove(KeyValuePair<…>)` (and `Add`, `Contains`, `IsReadOnly` of
   pairs) explicitly — as .NET's.
2. `System.Linq` (done: extension methods, C#'s, on `IEnumerable<T>` —
   `Where`, `Select`, `OrderBy`/`ThenBy`, `GroupBy`, `Join`, set
   operators, `First`…`Single`, `Sum`/`Average`/`Min`/`Max` of every
   width, `Aggregate`, `To*`, `Range`/`Repeat`/`Empty` — a generic
   method's type parameters inferred from its lambdas' results as C#'s;
   `OfType`, `Cast` and `Chunk` are `[Reified]`: on the JVM handed their
   type parameters as classes, first, their results made the call's own
   types),
   `Queue`, `Stack`, `SortedSet` (live `GetViewBetween`),
   `SortedDictionary`, `SortedList`, `PriorityQueue`, `LinkedList` /
   `LinkedListNode`, `IComparer` / `Comparer<T>` (`Default`, `Create`),
   `IEqualityComparer` / `EqualityComparer<T>.Default` (done). A generic
   type's statics take its arguments (`Comparer<i32>.Default`); a runtime
   type's property is set by its setter (`set_Value`), an own computed
   one's too.
3. The numbers' and `char`'s members (done: `System.Int32`… `Char`,
   `[Host]` — `i32.Parse`, `TryParse` giving `T?`, `MaxValue`, `char.IsDigit`…,
   a type's keyword before its statics as C#'s `int.Parse`; `decimal` is
   Java's `BigDecimal`, its arithmetic methods, numbers made one through
   its implicit conversion), `Random`, `StringBuilder` (`System.Text`, an
   implicit `using`), `Lazy` (done; numbers and `bool`s put in text are
   written as .NET writes them: `2`, `1E+20`, `True`, `∞`), `TimeSpan`, `DateTime` with `DayOfWeek`, `Void` (done), `System.Numerics`' vectors
   (done, matrices and quaternions too); query syntax (done: every clause, more
   than one range variable carried as a tuple, C#'s transparent identifiers).
4. `System.Reflection`, `System.Linq.Expressions`: `System.Type`
   (done: `typeof`, `GetType()`, names as the CLR writes them, generics
   and arrays made, what a type inherits, `$TYPE` beside each compiled
   type, companions of the runtime's); members (done: `FieldInfo`,
   `PropertyInfo`, `MethodInfo`, `ConstructorInfo`, `ParameterInfo` —
   `GetValue`, `SetValue`, `Invoke` by what's written beside each; a
   library member's types read with its own file's `using`s, as .NET's
   metadata is); attributes (done: `GetCustomAttribute<T>()`,
   `GetCustomAttributes`, `IsDefined` — each made anew from what's
   written, a type's base's inherited; `[Derive(…)]`, naming macros, has
   no value); expression trees (done: a lambda given where an
   `Expression<TDelegate>` is wanted is written as its tree — constants,
   parameters, members, calls by the method chosen, operators, `?:`,
   casts, an array's item — and as itself, which `Compile()` gives; a
   hand-made tree's `Compile()` runs its nodes; `new` by the constructor
   chosen, a string's parts, a lambda inside one — run by the tree, the
   lambdas around it seen — and a type's own operators by their methods
   (`MakeBinary`, `MakeUnary`), described as .NET's `op_Addition`);
   `System.Enum`
   (done: one model for every enum — `ys.md` §3 — its runtime class of
   numbers and data, `GetValues`, `GetNames`, `Parse`, `TryParse`,
   `IsDefined`, `[Flags]`); `BindingFlags` (done: public or not, instance
   or static, declared only, flattened, case ignored — .NET's rules).
5. `System.Logging` (done): Microsoft.Extensions.Logging and its
   Abstractions, written in Yog Script — `LogLevel`, `EventId`, `ILogger`
   (`ILogger<T>`), `ILoggerFactory`, `ILoggerProvider`, scopes
   (`IExternalScopeProvider`, `LoggerExternalScopeProvider` over
   `AsyncLocal`), message templates (`LogValuesFormatter`,
   `FormattedLogValues`: named holes, `{{ }}`, alignment; a template is
   written raw, `"""Moved {Count} items"""`, since `"{x}"` interpolates),
   `LoggerExtensions`, `LoggerMessage.Define`/`DefineScope`, `Logger<T>`,
   the `Null*` ones, `LogEntry<TState>`; `LoggerFactory` with its filter
   rules (`LoggerFilterRule`, `LoggerFilterOptions`, `ProviderAlias`, the
   rule selector), `ILoggingBuilder` and its extensions, and a queued
   provider (`QueuedLoggerProvider`: entries written in order by a task
   of its own, `FlushAsync`). The optional positive constructor capacity limits queued plus in-flight log entries; on overflow the newest log is discarded, counted in `DroppedCount`, without waiting for I/O. Flush markers are not log entries and remain ordered. Targets opting in through the protected `QueuedLoggerProvider(capacity, batchSize)` constructor can override `WriteBatchAsync(IReadOnlyList<QueuedEntry>)` to issue a single write for up to `BatchSize` entries. The writer takes only immediately available entries, never holds up a sparse log waiting to fill a batch, and never gathers past a flush marker. The snapshot is detached, not a pooled buffer that a target could observe changing. Its entries all count against capacity until the target task settles; a single atomic subtraction frees their slots after success. On terminal failure or cancellation, the drain closes admission and releases both in-flight and queued reservations before publishing the original outcome; a producer still capturing an entry returns its own reservation when publication is rejected. The ordinary single-entry path does not allocate a batch. Ready records are consumed directly from the channel rather than materialising an asynchronous iterator task per record; the drain waits only on an empty queue, and its target and cleanup continuations never capture a game/UI producer context. Both paths use the same channel, writer task, flush and shutdown. The default constructor remains unbounded. The writer lifetime follows the inner asynchronous drain, not just its scheduling task; flush after closure waits for the drain, and a terminal sink failure completes all outstanding flush/dispose tasks with that failure. Buffered targets may override the protected `FlushTargetAsync()` hook (Rust `LogTarget::flush`): every explicit marker and the final drain await target-owned buffered I/O before acknowledgement. Unbuffered targets have a ready no-op default. Flush failure, including failure during termination, propagates to all outstanding observers; it never creates another worker or blocks the producer. The concrete JVM `LoggerFactory` also implements `IAsyncDisposable`. The JVM queue's public flush and disposal tasks carry a pending observation guard: the logical target cannot await a terminal task obtained earlier by another context, including a join/race with one actual unresolved dependency (repeated aliases and already successful companions in WhenAll), and an uncaptured await. Refusing that observation does not settle the shared producer task; only the real target/drain outcome does. A completed task remains observable. An independent multi-input race still observes actual task completion and may select its independent winner. The guard decorates only the existing observer list of a guarded terminal or single-predecessor result, rather than adding a field to every task. A local JDK 21 Instrumentation object-size check (compressed references, bytes) measured ordinary Task/Task1/uncaptured view at 32/32/40 before and after the final change; this is a layout check, not a throughput claim. General cross-queue or multi-input dependency cycles are not claimed. A `ConfigureAwait(false)` view forwards blocking waits and runtime registrations to the actual task's monitor/observer list while preserving the original race winner; the same identity rejects a disposal callback returning an uncaptured view of its own terminal.
   Late provider registration prepares the provider logger for every cached
   category before publishing any attachment. If initialization fails, existing
   category snapshots and the factory's provider list stay unchanged; the
   caller retains the unregistered provider and may retry. During provider
   logger initialization, same-stack reentry may retrieve an already-cached
   category but cannot create a new category, register another provider or
   close the factory. The preparation lease releases on failure, and ordinary
   competing callers still serialize through the existing state lock. This
   prevents nested mutations from silently omitting providers or publishing
   loggers after closure; it does not make arbitrary provider callbacks safe
   to block on another thread entering the factory. The ordinary logging path
   still reads one immutable snapshot without locking.
   Closing publishes one task and stops factory admission under its state lock;
   provider callbacks run after releasing the lock. `DisposeAsync()` dispatches
   the sequential drain to the shared scheduler and awaits each asynchronous
   provider (synchronous-only providers are disposed on the worker); no caller
   context or factory state lock is held during target I/O. It drains every
   provider in registration order even if earlier callbacks fault or cancel;
   individual causes are retained in the terminal group's suppressed failures.
   Concurrent closers observe the same task. The compatibility `Dispose()`
   starts synchronous callbacks directly if it wins closure, so synchronous
   providers do not queue work behind their own blocked pool worker.
   Reentrant synchronous closure on the owning callback stack is a no-op,
   while a callback returning the owner's still-pending task is rejected
   without abandoning later providers.
   The ordered drain is shared with DI scope disposal; it is not a second
   lifetime executor. Loggers, factories, providers and builders
   are `readonly interface`s: shared values, their implementations
   `readonly` (thread-safe); the builder's extensions chain as .NET's
   (`b.SetMinimumLevel(…).AddFilter(…)`), each a copy of it. Yog's provider is `Yog.GameLogProvider`
   (`builder.AddGameLog()`): the game's log, a logger per category.

   JVM aggregate categories publish immutable provider-order snapshots using
   the existing `Atomic<T>` contract. Adding a provider copies the old
   references once per successful publication (retrying competing updates);
   the hot `IsEnabled`, `Log` and scope fan-out paths load one snapshot and
   walk its typed array, with no snapshot lock, defensive copy or reflective
   array conversion. A provider added during a call participates in the next
   call, not the current traversal. The public `Loggers()` still returns a
   detached array. This also applies to categories created before a factory
   registers another provider. On JDK 21/AMD EPYC 9V45, 262,144 warmed
   `IsEnabled` calls per sample (63/64 disabled, 1/64 enabled), median of 9,
   pinned to CPUs 3 and 4 in alternating before/after JVMs: with 8 providers,
   the old path took 332.6–358.1 ns/call and allocated 120 B/call; the new
   path took 4.4–8.7 ns/call and allocated 0 B/call, measured using
   ThreadMXBean. This is the aggregate filtering path, not output or queue
   throughput. The authored fixture and local driver are in
   `yog-script-build/tests/fixtures/logging-snapshot-bench.java.txt`.

   JVM aggregate BeginScope transfers each successful provider scope into
   a single owned internal `DisposalGroup` rather than disposing it in the loop.
   The group is published only on success: if acquisition of a later
   provider faults, the local owner unwinds previous scopes in reverse
   order, including the external flow scope. Normal disposal is reverse
   and idempotent; concurrent calls on a provider-owned group select one
   disposer atomically, and null provider scopes are skipped. The public
   ILogger scope signature remains unchanged. This does not make an
   AsyncLocal flow scope transferable across unrelated execution contexts.
   The JVM disposal group exclusively acquires resources on its constructing
   thread, then publishes once and atomically detaches its acquired list
   on disposal. Neither registration nor reverse drain takes a monitor.
   Runtime exceptions and Java errors are collected as suppressed causes
   on one aggregate failure in actual disposal order. Temporary resources
   are removed from the owned list as they are released; no provider
   callback runs under a lock. A failed acquisition still restores the
   external scope and retains its original exception; cleanup failures
   are suppressed on it. Reentrant or concurrent disposal cannot repeat
   resource release. Native YS object lowering is not implied.

   The synchronous JVM emitter uses scalar ownership flags only for
   disposable locals that may move or return. Explicit expression moves,
   move arguments (including constructors), conditional returns and
   reassignment after a move are tracked on the executed path; ordinary
   one-argument moves add no allocation or helper call. For a regular call
   with further arguments, ownership is disarmed after their successful
   evaluation, so a later failing argument cannot leak the local.
   Scope-only locals require no transfer flag, and adjacent direct
   returns avoid a redundant guard. The generated synchronous cleanup now
   retains a thrown body exception, attaching later disposal failures as
   suppressed causes instead of replacing it. This adds only scalar
   references on the normal path; cleanup temporaries have a separate
   naming sequence so unrelated saved async frame fields do not change.
   Self-suppression is skipped. This is not general async/captured
   lifetime analysis. Real JVM authored scope tests reproduce the former
   premature closure, verify normal reverse order, null scopes, 64 racing
   disposers/32 provider scopes, rollback including multiple cleanup
   failures, nested local exceptions and conditional transfers.

   Local `logging-scope-bench.java.txt` (copy to `ScopeBench.java`,
   compile with javac --release 17 against the old API jar and run against
   both old/new jars) measures successful BeginScope/Dispose pairs with
   no-op provider scopes. JDK 21.0.2, AMD EPYC 9V45, 262,144 pairs per
   sample, one ABBA sequence per pinned CPU (3/4), 18 samples per version
   and provider count. With 8 providers, measured allocation was
   200 → 104 bytes per pair; 32 providers, 536 → 440 bytes. Median time
   across CPU 3/4 was 48.6/36.2 → 50.7/41.9 ns for 8 providers and
   136.8/110.2 → 172.4/151.3 ns for 32. Timings varied between runs
   while the allocation reductions were stable. The additional
   failure/ownership guarantees cost time in this microbenchmark,
   rather than providing a universal speedup. No event I/O or game throughput is
   measured. An earlier monitor-per-add design was rejected after
   substantially slower local measurements.

   The native macro path is always asynchronous. A game-host forwarder admits
   into the single JVM queue; executable logging reuses its entered Tokio
   runtime. `QueuedLogger` shares one caller-supplied native Scheduler,
   Tokio MPSC and the runtime's repeatable Task completions; no extra worker
   pool. The queue accounts events from producer reservation through target
   completion, while flush/close markers remain reliable control messages.
   Targets receive a borrowed contiguous batch with unboxed, statically
   dispatched futures; the worker reuses the buffer and releases reservations
   as a group. No locks are held across I/O. Dropped events are counted only
   for capacity; the lazy formatter is skipped on Full/Closed. The existing
   native macro syntax and severity ABI are unchanged; destination I/O is
   deferred into the installed route and shutdown drains accepted work.
   Native category bindings now select `LoggerFilterRule` once from
   `LoggerFilterOptions`. Exact provider/alias names, case-insensitive
   prefix or one non-overlapping wildcard, original UTF-16 pattern length
   and last-rule tie-breaking follow the authored System.Logging selector.
   Invalid patterns fail at configuration time. A bound category never
   scans the rules on the event path; the selected level and optional
   thread-safe predicate run before queue reservation and payload capture.
   Suppression is distinct from capacity loss. A binding shares its
   original queue and worker, and retains its rule snapshot even after
   configuration changes. The legacy native Info/Warn/Error ABI is
   unchanged. The typed queue and target now accept a generic event type
   with `LogEvent` as the default. `StructuredLogEvent` uses portable
   `LogLevel` (six emitting levels, None suppressed), a shared category
   name, original template and ordered detached scalar fields including
   exact signed/unsigned integers, binary32/binary64, bool, null and text.
   Structured and legacy targets reuse the same admission, batch, worker
   and terminal protocol. `LogLayout` compiles literals and NLog-inspired
   metadata/field renderers once, rejects unknown/incomplete selectors
   and writes directly into a reusable target buffer. It preserves
   duplicate fields and selects the last on name lookup. Native local
   pinned release measurement (AMD EPYC 9V45/Rust 1.100, CPUs 3/4,
   65536 attempts, median nine): parsing on every render 212–221 ns vs
   compiled layout 53.6–56.3 ns (reference, not old product throughput).
   JVM queued providers now reserve before calling the user's formatter;
   a scope-owned reservation releases on a capture failure or rejected
   send, and closing prevents fresh capture. The unbounded form creates
   no reservation object. JVM `StructuredQueuedLoggerProvider` now opts
   into a detached `StructuredLogEntry` on that same queue. Legacy
   `QueuedEntry`, target signatures and batch/barrier behavior remain
   intact. The snapshot takes the ordered typed key/value state after
   admission and formatting, retains primitive boxes and text, freezes
   other objects as producer-rendered text, extracts `OriginalFormat`,
   and provides last-wins lookup without losing duplicates. Exact typed
   interface checks exclude unrelated generic lists. Both ordinary
   formatted state and generated `[LoggerMessage]` fields are tested.
   The producer snapshot uses a retained exact generic type descriptor
   and verifies the list surface before reflection; sealed
   `FormattedLogValues` already guarantees that exact contract, so no
   reflective interface traversal is needed for it. Other list
   implementations still use the exact generic type check and their
   original enumerator, not a potentially effectful Count/index scan.
   Empty snapshots share a zero-length typed array; the first field is
   held inline, and only a second field creates a temporary list. The
   final typed array is allocated once and filled directly rather than
   creating an Object[] and then reflectively converting its elements.
   Capture order, last template marker, non-string marker values,
   duplicates, detached mutable values and explicit nulls are unchanged.
   Concurrent actual JVM captures, custom enumeration with independent
   Count/index counters, unrelated and wrong-key generic lists, and the
   existing gated queue regressions pass.

   Isolated public `StructuredLogEntry(entry, state)` measurements,
   AMD EPYC 9V45, JDK 21 -Xbatch, 16,384 captures per sample, eight
   warmups, seven measured samples, ABBA (one comparison per CPU 3/4).
   The snapshots escape to a fixed ring and their fields are observed;
   the input state and queued entry are precreated. Times below are
   the two process medians, in ns/capture; bytes are thread allocation
   counts, not retained heap size:

   | State | Before ns (CPU 3/4) | After ns (CPU 3/4) | Before → after bytes |
   |---|---:|---:|---:|
   | Plain text | 76.31/80.33 | 5.35/5.27 | 696 → 24 |
   | Formatted, 0 fields | 264.63/213.14 | 28.78/197.97 | 1728 → 104 |
   | Formatted, 1 field | 438.04/378.31 | 35.91/365.72 | 1904 → 120 |
   | Formatted, 4 fields | 580.67/572.79 | 66.63/72.03 | 2064 → 400 |
   | Formatted, 16 fields | 1430.07/1339.72 | 303.50/269.95 | 2920 → 1208 |
   | Formatted, 64 fields | 4464.45/4826.17 | 1208.16/1110.49 | 6288 → 4384 |
   | Generic list, 64 fields | 4068.20/4070.14 | 1673.28/1629.83 | 6200 → 5512 |

   Sparse formatted-state timing is variable across CPUs, but the
   allocation reductions are identical. These are capture-only results,
   not queue/target throughput or game FPS. To repeat, copy
   `tests/fixtures/structured-snapshot-bench.java.txt` from
   `yog-script-build` as `LogSnapshotBench.java`; compile with javac
   against each real Java API jar and run with JDK 21 -Xbatch, one CPU.
   `LogLayout` compiles the corresponding known selector grammar once on
   JVM, including escaped dollars, absent metadata, null values and
   invalid-pattern rejection. Like native `write_to`, JVM
   `WriteTo(in entry, ref output)` appends to a caller-owned
   `System.Text.StringBuilder` without clearing it or materializing a
   per-entry result string. `Render` returns the immutable result of a
   sole renderer directly, without a temporary builder or ref cell. For
   compound layouts, a compiled `LogLayoutSize` plan counts known metadata
   and literal lengths once; its UTF-16 capacity estimate uses i64
   arithmetic and does not probe structured fields twice. JVM
   `StringBuilder(i32 capacity)` reserves without changing Length;
   a nonrepresentable estimate falls back to ordinary growth. Signed
   integral fields and event IDs append as primitives;
   other values retain the established field text. Independent targets
   can reuse separate buffers concurrently. A batch writer may append
   several entries before materializing its final string.
   Actual JVM regression covers signed min/max, optional/missing/null
   fields, duplicates, Unicode, boxed float/decimal/bool conventions
   and eight independent concurrent buffers. On AMD EPYC 9V45/JDK 21,
   two 65536-entry pinned samples sets per mode (18 measured samples
   per CPU, ABBA), batches of 64 with identical final strings reduced
   allocation from 475.625 to 83.625 bytes/entry; median time was
   180.5→179.4 ns (CPU 3) and 244.9→220.2 ns (CPU 4). Timings are
   workload-specific; single-entry Render timings were mixed/slower,
   and this is not end-to-end target throughput.
   The same public JVM Render API, before/after the capacity plan, was
   measured using `layout-render-bench.java.txt` (JDK 21, -Xbatch, CPUs
   3 and 4, ABBA, 12 warmups and seven samples of 65,536 renders per
   process, median of four process medians). A sole message of
   32/256/4096 ASCII characters allocated 216/656/8336 bytes before and
   zero afterwards; elapsed time was 28.98/78.23/531.59 ns versus
   1.45/0.88/1.00 ns for the repeated batch, not a single-call latency.
   A four-renderer compound layout allocated 359.69/1255.69/16615.69
   versus 231.69/679.69/8359.69 bytes and took 90.97/134.24/1269.18
   versus 53.45/86.91/508.71 ns. Single event-id throughput was mixed;
   allocation fell from 136 to 48 bytes. Compound results preserve the
   streaming output, repeated selectors, Unicode, missing metadata and
   field semantics. These are isolated layout measurements.
   Numeric text follows the JVM host's formatting conventions; boxed
   unsigned-vs-signed provenance and identical IEEE text formatting,
   general System.Logging native codegen and full NLog configuration
   remain separate work. Actual gated writer, mutable state, structured batches,
   dropped entries and legacy regression: 16 JVM tests plus generated
   library freshness. Local JDK 21 benchmark (4096 renders, nine medians,
   pinned CPU 3/4) compiled layout 349–1298 ns versus deliberate reparse
   1359–3802 ns, 384–424 versus 2328–2376 allocated bytes/render; timings
   are noisy, no end-to-end throughput claim. The native/JVM rule
   fixtures exercise provider/alias precedence, case-insensitive patterns,
   non-overlapping wildcards, UTF-16 ties, default levels and predicates.
   On AMD EPYC 9V74/Rust 1.100, a pinned release benchmark of disabled warnings
   over 65 rules (65536 attempts per sample, median nine) measured bound
   filtering 1.071/0.549 ns per attempt on CPUs 3/4, versus 288.919/229.109 ns
   for deliberately reselecting the same rules each time. This is a local
   threshold-only comparison, not logging I/O throughput or a historical
   regression baseline. Real local Rust tests cover concurrent capacity (1001 events
   from eight producers, 257 accepted, 744 dropped, nine target calls),
   flush barriers, target panics/fault/cancellation, scheduler shutdown,
   in-flight producer close races, and numeric EventId equality. On AMD EPYC
   9V45/Rust 1.100, pinned release producer benchmark (4096 entries per
   sample, median of nine) measured 102.61 ns/accepted formatted event,
   6.70 ns/full lazy attempt versus 33.69 ns/full eagerly formatted attempt.
   Repeat: 122.56 / 6.76 / 31.01 ns respectively.
   This compares admission/formatting only, not sink I/O or full mod latency.

### JVM primitive signed atomic admission

Checked exact non-null `Atomic<i32>` construction and the seven scalar
operations (`Load`, `Store`, `Exchange`, `CompareExchange`, `Add`,
`Increment`, `Decrement`) retain the same public `Atomic<T>` type and
kept type arguments. Generated calls use primitive signatures; if a
closed receiver originated in an open generic or a Java host constructor,
the runtime delegates to its original boxed storage and comparison rules.
Nullable, unsigned, object, open generic and authored shadow types are not
specialized. Generic `Update` still invokes the user's callback and retries.
Both signed widths use the existing single long word. The i32 value is
its low 32 bits; long addition modulo 2^64 produces the same result
modulo 2^32, and CAS retries on the actual word if the high bits differ
while its low bits match. This preserves wrapping and linearization without
adding another object field. On the measured JVM, instrumentation confirmed
32 bytes for the host and primitive Atomic objects before and after.

The actual bounded logger's compiled admission and release use that path;
logging source and public API are unchanged. JDK 21, `-Xbatch`, CPUs 3/4,
fresh ABBA JVMs, 12 warmup and 9 measured samples of 16384 accepted calls,
gated target, all entries verified after drain. Each sample on either CPU
allocated **199.466 → 167.713 B per accepted entry**, about 31.75 bytes less.
CPU 3 process medians before 34.619/45.256 ns, after 31.880/30.328 ns;
CPU 4 before 31.569/34.697 ns, after 27.457/29.783 ns. Cloud scheduling
outliers are substantial; allocation is the stronger result. This is
producer-side admission with a pre-existing constant formatter, not
end-to-end logger I/O or gameplay throughput. The reproducible driver is
`logging-accepted-bench.java.txt` in the build crate fixtures. Actual JVM
fixtures exercise all five memory orders, both overflow boundaries,
compare/update with noncanonical high bits, 40000 concurrent increments
crossing the signed boundary, host/generic fallback and logging failure,
cancellation, capacity and flush regressions.

### Tuple and positional-record discards

Within a deconstruction, an underscore discards that position rather than
binding a local. Multiple discards are permitted; they neither shadow an
outer name nor enter the resolver, ownership analysis, closure captures or
async state fields. The tuple/record source is still evaluated exactly
once, including when every component is discarded. Ordinary declarations
and foreach deconstruction use the same semantics, including the
interpreter. A standalone underscore binding is still a name and is
escaped consistently in Java, whose single underscore is reserved.

### Checked nullable sequence endpoints

`FirstOrDefault`, `LastOrDefault` and `SingleOrDefault` now share the
checked primitive pipeline and nullable consumption contract with
`ElementAtOrDefault`. The two backends select endpoints of contiguous
windows directly; reversed direction, empty windows, and exact scalar
payloads are retained. The native backend also uses its existing
contiguous list and read-only view storage. A safe filtered/projected
pipeline uses a single traversal (first stops at the first match; single
stops on the second). Single on an empty sequence yields null, but a
second item still raises the existing cardinality error. Native `Option`
results initially were consumed inline by null tests and lazy coalescing;
the checked local extension below now retains these results, without a
general nullable storage or provider ABI. Direct JVM primitive arrays
box only an existing result; fused JVM primitive streams return an
optional scalar and box only the final result. Effectful/faulting
callbacks and unsupported JVM stream element types remain on general
LINQ. Actual generated native debug/optimized Rust and JVM tests cover
all five scalar types, empty and reversed windows, MIN/MAX counts, raw
float NaN/signed-zero payloads, owned and read-only lists, fallback
failure ordering and callback side effects; 35 tests including Java
codegen and negative acceptance checks.

Isolated JVM timing of `LastOrDefault() ?? fallback` against the bundled
generic array view (AMD EPYC 9V45, JDK 21, 4096 calls per batch, seven
alternating samples, varying arrays including an empty one) on
16/1024/16384-element sources: 83.84 ns / 2.30 µs / 21.52 µs versus
27.11 / 4.45 / 2.09 ns per call averaged over the batch on CPU 3.
A separate unpinned run yielded 153.77 ns / 1.89 µs / 30.74 µs versus
31.06 / 3.10 / 2.11 ns. These are batch throughput measurements, not
individual latency or a game benchmark.
Reproduce with `cargo test --locked -p yog-script-build --test
jvm_linq_pipeline local_jvm_last_or_default_cost -- --ignored --nocapture`.

### Checked primitive membership

`Enumerable.Contains` now participates in the same checked shared
pipeline as the other scalar terminals. For the five native primitive
types, a contiguous array or supported list/view searches borrowed
storage directly. Integral and Boolean windows use Rust slice membership;
floating windows choose the NaN or exact-bit comparison once before
traversal. The JVM uses unboxed primitive-array window overloads and
never constructs a sequence view or boxes each element. Reversed pure
windows need not be materialized: membership is independent of direction.

Proven total filter/projection pipelines stop at the first matching item.
The native backend uses the fused iterator and the JVM uses the supported
IntStream, LongStream or DoubleStream path. The needle is evaluated once,
before enumeration. Float/double membership follows boxed collection
equality on both backends: all NaN payloads compare equal, and positive
and negative zero remain distinct. Scalar arithmetic equality is unchanged.
Effectful or potentially faulting callbacks/needle expressions, uncertain
conversions, non-array JVM sources and unsupported JVM stream types retain
the general JVM implementation; unsupported native cases are diagnosed,
not silently approximated. No new public YS overload or generic ABI is
introduced.

The same authored fixture is run as generated Rust (debug and optimized)
and on the real JVM against the ordinary bundled LINQ implementation:
all five primitives, empty and reversed/suffix windows, extreme counts,
owned lists/read-only views, infinities, subnormals, signed zeros and
both quiet and signaling NaN payloads. The fallback tests check early
exit, callback visit count and faults, and needle faults on empty sources.
39 LINQ tests plus exact generated library, strict Clippy and formatting.

Local JVM measurements (AMD EPYC 9V45, JDK 21, 1024 mixed
late/early/missing queries each batch, seven alternating samples, five
warmup batches, CPU 3 and CPU 4 separately). Median average per query:

| i32 elements | Generic ns, CPUs 3 / 4 | Checked ns, CPUs 3 / 4 | Generic bytes/query | Checked bytes/query |
|---:|---:|---:|---:|---:|
| 16 | 1162.5 / 1263.0 | 30.8 / 33.4 | 448 | 0 |
| 1024 | 2683.4 / 2699.3 | 165.9 / 193.5 | 14560 / 14512 | 0 |
| 16384 | 31222.5 / 35297.3 | 1445.6 / 1548.5 | 198880 / 198832 | 0 |

Allocation is thread-allocated bytes during the measured batch, including
the generic adapter/boxing; both use prebuilt source arrays and needles.
These are workload-specific local JVM results, not native timing or
overall game performance; no particular instruction set is promised.
Reproduce with `cargo test --locked -p yog-script-build --test
jvm_linq_pipeline local_jvm_contains_cost -- --ignored --nocapture`.

### One compiled activation lookup and eager DI completion

The authored JVM DI graph validator now constructs an immutable
`RegistrationPlan` for each service, holding the descriptor together
with its transitive async requirement. The container uses one guarded
lookup on resolution instead of separate registration and Boolean
dictionaries. A builder can validate its borrowed descriptor map and
publish the detached compiled plan, avoiding a redundant copy of the
whole registration map at each build. Subsequent changes to a builder
do not modify either a previously built graph or its activation caches.
Singleton/scoped slot ownership, admission gates, missing-service
diagnostics and reverse disposal order remain unchanged.

`ResolveAsync` still returns a Task for every request. A proven
synchronous registration returns a completed Task without constructing
an async state machine. For an asynchronous registration, an already
successful activation is read directly from its terminal task; a
pending, faulted or cancelled activation still follows the generated
uncaptured await. All paths remain inside the existing lifetime gate,
so synchronous factory failures become faulted public Tasks, pending
activation ownership is preserved, and closed scopes reject requests.
The focused JVM regression covers retry after synchronous factory
failure, missing/disposed services, independent builds after builder
mutation, shared pending singleton cancellation, successful retry and
disposal. 19 actual JVM DI tests plus exact library generation, 39 native
DI regression tests (7 ignored) and strict Clippy/fmt pass.

Local public-API benchmark using the full previous and current
java-api jars, AMD EPYC 9V45, JDK 21, `-Xbatch`, CPU 3/4 ABBA, 128
registrations (one resolved, 127 distinct unused keyed registrations),
8 warmups and seven batches of 65 536 hot calls. Completed results or
tasks escape to a fixed ring. Median per call below; true-async
factories return successful Tasks (pending work is not timed).

| Operation | Old ns CPU3/4 | New ns CPU3/4 | Old→new bytes/call |
|---|---:|---:|---:|
| Singleton Resolve | 70.25 / 68.88 | 58.24 / 59.18 | 96→72 |
| Singleton ResolveAsync, sync factory | 133.40 / 128.50 | 86.55 / 90.64 | 240→152 |
| Singleton ResolveAsync, async factory | 144.26 / 141.02 | 84.61 / 84.04 | 296→152 |
| Scoped Resolve | 57.88 / 57.71 | 47.46 / 47.12 | 72→48 |
| Scoped ResolveAsync, sync factory | 122.78 / 116.74 | 81.45 / 74.01 | 192→128 |
| Scoped ResolveAsync, async factory | 134.04 / 130.21 | 75.51 / 74.72 | 272→152 |
| Transient Resolve | 67.11 / 59.50 | 48.28 / 50.10 | 96→72 |
| Transient ResolveAsync, sync factory | 127.69 / 121.69 | 82.13 / 73.81 | 240→152 |
| Transient ResolveAsync, async factory | 205.41 / 197.63 | 154.01 / 145.55 | 440→288 |

Cold build/first scoped resolve/dispose on the same prebuilt builder
(5 warmups, seven batches of 1024): CPU 3/4 old 21.407/21.160 µs
versus new 19.491/20.715 µs, allocation 60 960→52 888 bytes per build.
This is isolated DI infrastructure, not arbitrary asynchronous service
work or game performance; native DI implementation is unchanged.
Reproduce by copying `di-resolve-plan-bench.java.txt` to
`DiResolvePlanBench.java`, compiling against the relevant API jar and
running the same class separately against each jar with
`java -Xbatch -Xms256m -Xmx512m -cp <classes>:<api.jar> DiResolvePlanBench`.

### Exact optional service discovery

`Container` and `Scope` expose `IsRegistered<T>()` and
`IsRegisteredKeyed<T, TKey>()` on the authored System.DependencyInjection
surface. Rust hosts expose matching `is_registered` and
`is_registered_keyed` methods on the same immutable graph. A probe checks
only registration metadata: no activation (including async factories),
cache slot access, scope creation, or default-key fallback. It returns
true for an existing asynchronous registration even when synchronous
resolution would fail. Metadata remains available after disposal; this
is not an indication that the lifetime is still open. Actual resolution
continues to enforce lifetime, async and failure rules.

A checked native Yog Script consumer with an `in Scope` argument uses the
host Rust graph directly, with the same exact bundled generic call proof
as resolution. Supported native concrete generated services/keys and
scalar services are checked; arbitrary native generic storage/interfaces
are not implied. The JVM uses the compiled registration map and supports
nested generic qualifier identity. Example:

```csharp
public readonly i32 OptionalCount(in Scope scope) {
    if (scope.IsRegistered<i32>()) {
        return scope.Resolve<i32>().Value + _offset;
    }
    return _offset;
}
```

The Rust graph tests cover exact default/keyed membership, nested typed
qualifiers of trait objects, eight simultaneous readers, sync/async
non-activation and closed-lifetime metadata. The same native-host fixture
runs as generated Rust in debug and release and on the actual JVM; the
JVM keyed fixture also verifies detached builder snapshots and nested
qualifier identity. This is registration discovery, not a nullable
`TryResolve` ABI or a new performance benchmark.

### Optional activation without hiding factory failures

`Scope.TryResolve<T>()` and `TryResolveKeyed<T, TKey>()` return
`Shared<T>?`; the corresponding `TryResolveAsync<T>()` and
`TryResolveKeyedAsync<T, TKey>()` return `Task<Shared<T>?>`.
Rust hosts use `try_resolve`, `try_resolve_keyed`, `try_resolve_async`
and `try_resolve_keyed_async`, with `Result<Option<Arc<T>>, Error>`.
Only absence of the exact registration is optional. A registered
factory's error (even if it describes a missing dependency), a disposed
scope, or a synchronous request for an async-only registration still
fails. Java host factories returning a null Shared in violation of
the typed registration contract are rejected before cache publication.
Async failures and cancellation remain observable and retryable.

An optional activation uses the same one graph lookup and existing
lifetime slot as required activation, including concurrent pending
singleton/scoped resolution. No preflight metadata lookup, exception
catch masquerading as absence, or new registration/cache is involved.
The JVM missing path returns a completed null task; a present path uses
the ordinary activation task with its read-only result widened to
nullable, without another continuation or scheduler. YS/JVM and Rust
host tests check exact nested keys, missing registrations, shared
identity, failure/retry, cancellation and closed scopes.

The checked native synchronous subset uses the same host graph for
`TryResolve` and `TryResolveKeyed`: direct nullable handle adapters return
`Option<Arc<T>>` for exactly supported scalar, record and sealed service
types. An immutable local keeps that one Option, null tests inspect it
without another lookup, and a checked non-null branch borrows the same
Arc for readonly members or `in Shared<T>` arguments. Direct null tests
perform the activating lookup once. An absent service returns None;
activation errors and disposed/async-only scope errors follow the
existing native resolution failure path. The equivalent source runs on
native Rust debug/release and the actual JVM; native fixtures also
check transient activation counts, external handle identity and retry.
Arbitrary nullable aliases, mutable/escaping nullable locals,
ambiguous local shadowing remain outside this checked subset.

The checked direct asynchronous adapter also supports the same authored
`Task<Shared<T>?>` return for an owned `Shared<Scope>` lease and an exact
`await scope.Value.TryResolveAsync<T>()` or keyed variant. Native lowering
returns `Task<Option<Arc<T>>>`, with the normal runtime task result owner
around the optional payload and the existing service Arc inside it.
There is one activation lookup and one compiled frame, not an extra
forwarding task, metadata probe or cache. The lease is dropped on
settlement or cancellation, and observing success repeatedly preserves
the service identity. Absence, activation failure and cancellation
remain distinct. Required `Task<Shared<T>>` retains its existing
`start_shared` fast path. The scalar async DI consumer also keeps exact immutable optional Shared
locals in the same frame and supports checked null guards with a single
scalar early return. A narrowed service is borrowed from the retained
`Option<Arc<T>>` without cloning; a missing service can return immediately
without activating later dependencies. Default/keyed class, scalar and
record requests can suspend independently under the same owned Scope
lease. The checked final scalar result and all early returns are
settled through the existing frame, which releases the lease on success,
fault or cancellation. Mutable or aliased optional handles, general
branch bodies, other nullable async payloads and generic service ABIs
remain outside this subset. The authored fixture is run on native debug/release
and the actual JVM, including pending shared activation, keyed/scalar/
record results, missing/closed scopes, factory failure/retry and
cancellation/retry.

The native fixture `native_di/benchmark.rs.txt` compares the actual
generated IsRegistered + Resolve consumer with the TryResolve consumer
on live scopes, Rust 1.100 release, CPUs 3/4, 18 alternating batches of
262 144 calls per variant. Cached scoped i32: 47.096/49.152 to
38.138/40.310 ns; absent in an empty scope: 1.341/1.447 to
1.642/1.731 ns. No heap allocation in either path. Missing resolution
still checks scope liveness (a metadata probe does not), so these
benchmarks are not interchangeable on a closed scope.

The public JVM benchmark `di-optional-bench.java.txt` compares a live
cached scoped service with the former IsRegistered + Resolve pattern.
JDK 21, `-Xbatch`, pinned CPUs 3/4, two processes per jar, eight warmups
and seven batches of 65 536 calls; handles/tasks escape to a fixed ring.
On the final jar, ordinary probes + sync resolution allocated 72 bytes
per call versus 48 for TryResolve, and probes + async resolution
allocated 152 versus 128 for TryResolveAsync. Timing medians on CPUs
3/4 were 59.61/58.79 versus 50.69/61.12 ns (sync) and
94.72/101.94 versus 77.97/75.64 ns (async). Required sync/async allocation
was unchanged from the baseline jar (48/128 bytes). Timings varied
between runs; the allocation reduction, not a universal latency or
game-speed claim, is the reproducible result. Compile the fixture
against the current API jar, run with `before` against the previous jar
or `current` against the new jar (which also runs optional methods).

### Direct typed `List<T>.ToArray()` on the JVM

An exact checked call to the bundled `List<T>.ToArray` with a closed
array element type now materializes directly into its destination array.
The runtime checks both the exact Yog List class and ordinary ArrayList
backing; subclasses overriding `ToArray`, custom views and other backing
implementations keep the previous virtual `ToArray()` plus `Array.Of`
conversion. The receiver is evaluated once. List's existing synchronization
contract is unchanged (ordinary ArrayList is not thread-safe). Fast-path
copies are shallow, freshly detached arrays in encounter order. Primitive exact wrappers
use direct stores; unusual raw Java widening conversions or incompatible/null
primitive items retain reflection conversion and its original exceptions.
Reference arrays use the destination array directly, falling back to the
original error path if a raw Java caller introduces an incompatible value.
Open generic returns and safe calls retain the existing lowering. Closed
nested generic array components use their erased JVM array class with the
exact authored array type cast, e.g. `List<i32>[]` and `i32[][]`.

The native Vec/slice backend is unchanged. Current JVM authored DI graph
plans and LogLayout benefit automatically from the same generator, not a
separate per-library optimization. Generated calls use the corresponding
updated Java API runtime; no release or old-runtime compatibility is implied. Tests on the real JVM cover all five
common primitive types, exact raw NaN/signed-zero bits, empty/detached
arrays, user class and nested collection/array identity, generic fallback,
virtual override called once, a custom Java backing view's `toArray`, raw
widening/failure and null. Codegen also rejects a user-shadowed List.
This does not claim arbitrary native generic collection parity.

Local public-API benchmark, actual generated `ListCopy.ys` and the previous
`Array.Of(list.ToArray(), type)` expression using the same unchanged Array.Of
implementation, AMD EPYC 9V45, JDK 21, `-Xbatch`, prebuilt lists. Five warmup
pairs, seven alternating batches (max of 128 and 1048576/length), 64-element
escape ring, median per call on CPU 3/4. JVM destination arrays escape;
thread-allocated bytes include the intermediate snapshot in the old path.

| Elements | Old ns CPU3/4 | Direct ns CPU3/4 | Bytes/call old→new |
|---:|---:|---:|---:|
| i32 16 | 671 / 666 | 11.32 / 9.47 | 160→80 |
| i32 1024 | 42549 / 43982 | 449 / 430 | 8224→4112 |
| i32 16384 | 669538 / 681976 | 7337 / 6846 | 131104→65552 |
| string 16 | 627 / 626 | 10.56 / 10.53 | 160→80 |
| string 1024 | 39326 / 54386 | 537 / 866 | 8224→4112 |
| string 16384 | 640219 / 643805 | 7772 / 7750 | 131104→65552 |

Measurements are isolated list materialization, not a claim about game
performance or every backing type. Reproduce using `YOG_KEEP_JVM=1 cargo
test --locked -p yog-script-build --test jvm_list_copy` to keep generated
classes, then compile `ListCopyBench.java.txt` as `ListCopyBench.java`
against those classes and the actual API jar, run with `java -Xbatch
-Xms256m -Xmx512m ... ListCopyBench` pinned to a single CPU.


### Checked local nullable scalar storage

Native ordinary method bodies now retain checked nullable collection
results as immutable `Option<T>` locals for the five existing primitive
collection scalars. A typed or inferred local can hold one exact bundled
dictionary lookup or a checked LINQ endpoint, and an immutable copy of
that local keeps the captured value rather than repeating the lookup.
A null test inspects the Option, a lazy coalesce consumes the copied
scalar or invokes its fallback only on a miss, and a typechecker-proven
non-null branch reads the original scalar. The Rust emitter has lexical
nullable binding state (restored after blocks, for initializers, foreach
and lambda parameters); it never unwraps an unrelated shadowed binding.
No heap box, extra traversal, unchecked unwrap or new nullable provider
ABI is introduced; mutable/escaping nullable locals, arbitrary nullable
classes and unproven callbacks remain unsupported.

The identical authored fixture runs on native debug and optimized Rust
and real JVM: dictionary lookup once despite later mutation, immutable
alias, conditional narrowed reads, null/false/zero distinction, owned
List snapshot after append, borrowed readonly List, signed extrema,
raw float NaN/signed-zero bits, lazy fallback and Single cardinality
fault before fallback. Native lexical shadowing is tested separately:
the existing ordinary JVM generator still needs declaration-aware
renaming for same-name shadowed locals/lambda parameters (javac rejects
them today); this change does not claim that broader JVM capability.

The fixture `nullable-locals-bench.rs.txt` compares two actual generated
pure queries (two identical filtered endpoints versus a saved local
used twice) in Rust 1.100 -O on AMD EPYC 9V45, CPU3/4, five warmup pairs
and seven alternating batches (max(128, 1048576 / length) calls), 16
mixed input arrays with late matches and misses. Median batch time per
query in ns: length16 4.398/5.066 to 2.479/2.778, length1024
539.916/509.695 to 249.249/248.456, length16384 8057.797/8741.242
to 3750.828/3645.516. This compares explicit saved versus repeated
query source, not a universal optimizer or full-game speedup.

### Cancellation-aware channel receive and readiness tasks

The bundled `ChannelReader<T>` has explicit token overloads for
`ReadAsync(CancellationToken)` and `WaitToReadAsync(CancellationToken)`
on both backends. Parameterless calls keep their existing contract.
Native direct checked scalar awaits use the existing fused cancellation
selection (no intermediate Task); a materialized call creates an eager
channel-owned operation rather than racing an observer of an already
registered non-cancellable Task. Before admission, the native channel
checks cancellation at its queue gate. A pending cancellable read is
identified in the same FIFO as ordinary receive authorities. Cancellation
removes that exact entry; if a writer has already selected it under the
gate, the successful delivery wins instead. Readiness observes admission,
never reserves an item, and cancellation removes its observation.
Registration and all terminal publication happen outside the channel lock.
The common None token uses the old plain path. Cancellation observers
reuse the native semaphore's existing single/linked observation storage
and are detached on success, cancellation, closure and channel drop;
no forwarding task or timer is introduced.

JVM `ReadAsync` uses the same eager FIFO admission rule as the native
materialized receive: the writer removes the next read authority under the
channel monitor, then publishes its value and readiness outside the monitor.
A readiness callback or unrelated `TryRead` cannot steal the selected item.
Cancellation owns only a request still queued; after selection it cannot
revoke either the receive or a detached readiness observation. Closure
settles every detached receive and readiness Task even if an observer throws.
The returned read Task is active independently of observers and no
readiness continuation, polling loop or scheduler worker forwards its result.
`ReadAllAsync` retains its existing fused, non-reserving readiness traversal.
Direct native scalar awaits retain the existing drop-safe, cancellation-first
poll semantics. This is not a general native object payload or arbitrary
async iterator ABI extension.

Runtime and actual authored native debug/optimized Rust and JVM fixtures
verify ready and suspended calls, token None, prior cancellation, FIFO
removal, repeatable saved Task results, independent saved receive before an
unrelated gate, closed/drained faults and readiness false, and 128
concurrent writer/cancellation races per runtime with no lost or duplicated
items. Native internal tests count linked-token observer registrations
before and after all terminal paths and drop; the JVM fixture checks the
actual channel and token observer collections after concurrent settlement.

### Lexical local identity in the JVM generator

Ordinary locals, tuple bindings, explicit lambda parameters, foreach and
for locals can reuse an enclosing spelling. The checker retains the
exact declaration node of each reference, including writes; the Java
generator assigns an internal alias only when a declaration shadows
another active local. Initializers still read the preceding declaration
before binding the new one. Public signatures and quoted expression
tree parameter labels keep their original names. Async machine fields
keep their existing representation; the lookup key follows the same
checked lexical binding.

Mutable capture analysis and disposable transfer flags use declaration
identity, not the spelling. A changed captured local gets its own
Ref cell; an unrelated nullable local or another lambda parameter with
the same spelling does not. A nested lambda can capture a local in its
enclosing lambda; disjoint sibling scopes do not share cells. A move of
a shadowed disposable does not suppress disposal of the outer object.
Ref/out writeback follows the exact local. The native nullable query
fixture now runs identical source on both backends (block, foreach,
for, and named LINQ lambda shadowing), with no spurious JVM Ref cell.
The JVM regression also covers nested/sibling captures, tuple bindings,
ref/out, quoted parameter labels and compiled delegates, an async
lambda, locals across await, and disposal/transfer. Synthetic implicit
lambda parameters and pattern bindings have not been generalized to
all forms of lexical shadowing in this step.

### Cancellable channel admission for writers

The bundled `ChannelWriter<T>.WriteAsync(T item, CancellationToken token)`
overload preserves the same capacity and full-mode contract as the
existing operation. A pre-cancelled call does not mutate or evict an
accepted item. A blocked eager write stores its owned item and its
original completion authority in the shared channel queue; its token
observation removes that exact queue entry under the admission gate.
Dropping the item and settling its task take place outside the gate.
Admission to the buffer and channel closure compete with cancellation
under the same gate: once a writer has been detached by admission or
closure, its outcome cannot be revoked. Cancellation leaves other
queued writers in order. All completion paths detach token observers.

The native lowering recognizes the exact bundled overload. Direct
`await writer.WriteAsync(item, token)` uses the existing fused,
cancellation-biased send future in the enclosing frame; a saved task
uses the channel-owned eager authority, not a race against an independently
running send or a forwarded task. None keeps the original unobserved
path. JVM uses the same monitored admission queue, exact pending entry
identity and disposable token registration; no external worker is
created. Native support is still the checked copy-valued channel subset,
not an arbitrary generic or void-returning async ABI.

Tests exercise pre-cancelled calls, pending FIFO cancellation, committed
full-mode outcomes, cancellation/closure, actual 128 reader/cancel
races on each runtime, reentrant payload destruction outside the gate,
token observer cleanup on success/cancel/close/drop, eager send before
an unrelated gate and repeated task observation in generated Rust
(debug/release) and actual Java.

### Borrowed jagged native array reads

A checked ordinary `in T[][]` parameter (and deeper rank-one array nesting)
can borrow caller-owned, non-null jagged storage with scalar or generated
Copy value-record leaves. Native uses `&[Vec<T>]` and recursively nested
vectors, retaining uneven row lengths. Indexing and `Length` use the
existing checked Rust slice/index path; a scalar or record leaf is copied,
and an explicit `in` call can borrow a row without an intermediate array.
No fixed depth is introduced by this layout rule. An empty row or invalid
index fails normally; the host ABI requires non-null rows and leaves rather
than inventing a representation for nullable arrays or object identity.

This does not extend owned or mutable jagged storage, escaping row aliases,
nullable rows, arbitrary reference-class elements, nested collection
implementations, or the `[Provide]` wire ABI. The JVM retains its normal
jagged arrays. Tests run authored two-, four- and sixteen-level reads in
actual generated Rust debug/release and Java, with empty/uneven rows,
invalid indices, forwarded borrows, signed extrema, raw float NaN/signed-zero
bits and nested value-record leaves. Counting the system allocator across
10,000 repeated read groups on already allocated native storage observes
zero allocations or reallocations.

### Borrowed nested indexed collection reads

The immutable native host-borrow layout now also accepts exact bundled
`List<List<T>>`, `IReadOnlyList<List<T>>`, `List<IReadOnlyList<T>>` and mixed
rank-one arrays/list layers (`List<T[]>`, `List<T>[]`) for the same scalar
or generated Copy-record leaves. Each non-null indexed row is already
owned by the caller; native recursively describes the storage as nested
vectors with an outer slice. No nested dynamic enumerable/interface object
is allocated or implicitly converted. `Count` and `Length` follow the
actual row lengths, indexing retains bounds checks, and an exact explicit
`in` argument can borrow an indexed row directly. The ordinary flat-list
and jagged array semantics are retained; this is a native host storage
contract, not a conversion of arbitrary JVM interface implementations.

This does not generalize owned nested `List` construction, mutable rows,
escaping aliases, nullable or arbitrary reference leaves, dynamic nested
`IEnumerable`/`IReadOnlyCollection`, general LINQ over nested sequences,
or the wire ABI. The JVM retains its usual collection/reference behavior.
The authored fixture covers two-, four- and sixteen-level lists, indexed
interfaces, mixed array/list rows, exact forwarded borrows, signed extrema,
raw NaN/signed-zero bits, boolean and nested immutable records, empty rows
and invalid bounds, in generated Rust debug/release and real Java. A
System allocator counter sees zero allocations/reallocations across
10,000 repeated read groups on already allocated native storage.

### Lexically borrowed rows

An immutable local can retain an indexed row from a checked readonly
nested host borrow, including a further row of that local:

```ys
public static i32 Read(in List<List<i32>> values, i32 row, i32 column) {
    let selected: List<i32> = values[row];
    return selected[column];
}
```

The native emitter binds a slice of the existing row at the declaration,
so the index is evaluated once. Subsequent indexing, Count/Length, scalar
or Copy-record foreach, existing checked flat LINQ operations, and exact
`in` forwarding use the borrowed row without reconstructing the container.
Both inferred and exact written indexed types are accepted. Nested levels
and mixed array/List/readonly-list layers preserve their original shape.
The checked declaration identity (not a local's spelling) distinguishes a
borrowed row and readonly parameter from a fresh owned local that shadows it.

The row remains readonly even when its checked source type is List or array:
no reassignment, element write, mutating collection call, ref/by-value
argument, returning the row, or moving it into owned storage is added by
this lowering. A plain assignment/copy of an array reference still follows
the existing language ownership rules; this feature only binds rows by
indexing a proved readonly host container. Nullable or dynamic/unknown row
identity, arbitrary reference leaves and general nested mutable ownership
remain outside the native subset. JVM code retains the language's native
reference semantics; unproved aliases are not silently copied on Rust.

The tests use explicit and inferred locals, mixed indexed interfaces,
nested rows, shadowing both a row and an in-parameter, a changed index
variable after capture, an effectful index called once even on a failed bounds
check, foreach and a checked fused Where/Count query.
Real generated Rust (debug/optimized) and Java agree on all tested values
and failure boundaries; allocation counters observe zero new allocations
or reallocations in repeated reads of preallocated borrowed storage.


### Lexically borrowed indexed class elements

An immutable local can name a sealed inline class element indexed from an
exact readonly `in List<T>`, `in IReadOnlyList<T>` or flat `in T[]`:

```ys
public static i32 Read(in List<Entry> items, i32 index) {
    let item = items[index];
    return item.Value;
}
```

The native emitter binds `&YsEntry` to the original element once; an exact
written type is also supported. Readonly methods, readonly properties and
exact `in` forwarding reuse that same loan. The local cannot move into owned
storage, return as an owner, be rebound, or call a mutating method. This does
not add implicit copies of local class instances; mutable collection loans,
arbitrary class aliasing and escaping references are unchanged. Rust debug
and optimized execution and the JVM run the same source, including reads of
an original element changed by its owner and an index changed after capture.

Computed read-only class properties can return the exact bundled
`System.Numerics.Vector2` and `Vector3` values directly. Native getters
use the SDK carriers by value, and JVM getters preserve value-copy
semantics; a caller cannot mutate the class's stored vector through a
returned value. This does not open a new serialized service ABI.

### Readonly collection properties backed by owned storage

A sealed authored class may expose an exact readonly `List<T>` field through
a computed `IReadOnlyList<T>` property. The native backend checks that the
backing field is readonly and its concrete contiguous layout exactly matches
the checked interface element type. It emits a receiver-bound slice, not a
second vector or a dynamic interface object. Count, exact readonly indexing,
lexical element loans, foreach and explicit `in IReadOnlyList<T>` forwarding
use that same borrowed storage. Computed temporaries, mutable backing fields,
mutable/owning element access, and unproven conversions remain rejected.
The JVM retains the original list and element references.
