# Windows-first language slice

The Rust front end owns name resolution, type checking and conditions. It lowers accepted programs to typed IR with explicit conversions. C emission consumes the IR, not syntax or proof state. The build driver invokes a C toolchain; the executable contains its own Oak runtime support.

The initial grammar is experimental. It supports top-level `function` definitions, typed parameters and initialized locals, return statements, integer arithmetic, integer comparisons and `&&`/`||` in `if` statements, and direct function calls. The console entry point is `function main(process: CurrentProcess) -> Int32`. Its current output API is `process.getOutputStream().writeLine(value)` for `Int32` values. Return values are process exit codes. Stdout failures produce a host error (exit code 2); typed I/O outcomes are not part of this slice.

Parameters use `name: Type`; function return types still use `-> Type`. Declare a local with `name: Type = expression;` or let Oak infer the local's type with `name := expression;`. Both forms create a new binding and require an initializer. The older type-first syntax is not accepted.

An inferred local has the type of its initializer, not the smallest type that could hold the value. If `value` is `Int64`, `copy := value;` is `Int64` even when a condition proves it fits in `Int32`. Use `narrowed: Int32 = value;` to request the conversion; Oak rejects it unless proven exact. Oak can retain range facts about `copy` and use them to prove a later conversion without changing `copy`'s type. Integer literals use `Int32` when they fit, otherwise `Int64`.

Numeric values use signed `Int32` and `Int64`. Literals have exact ranges. Parameters and locals cannot be reassigned unless a local is declared `mutable`. The checker narrows ranges from comparisons, including between two variables: `i < limit` means `i` is below the largest possible `limit`. It can use the false path of an early-return guard (`if (value < Int32.min || value > Int32.max) { return 1; }`). After a branch that can continue, a range covers both taking and skipping it. It rejects an implicit conversion unless the possible range fits. It does not specialize functions based on callers.

## Arithmetic

`+`, `-`, `*`, `/` and `%` work on integers, with `*`, `/` and `%` binding tighter, and parentheses group. Expressions can be used wherever a value can, including conditions and arguments. Unary `-` applies only to literals. Operands and arguments are evaluated from left to right.

Arithmetic means mathematical arithmetic: it never wraps or truncates, and a program compiles only if the result is proven to fit where it goes. Two `Int32` values can be added into an `Int64`, but returning their sum as `Int32` needs a proof. An inferred local takes the wider operand type, so `sum := a + b;` with `Int32` operands is an `Int32` and must be proven to fit; write `sum: Int64 = a + b;` for the wider result. Every intermediate result must be proven to fit in `Int64`.

The checker derives a result's range from its operands' ranges. It does not relate values to each other: `a - a` is not known to be zero. Guards learn about parameters and locals from comparisons. `!=` trims an excluded value at either end of a range, and also remembers that a value is not zero. No other value can be left out of the middle of a range. A product of two nonzero values is also nonzero.

### Division

`/` rounds toward zero, and `%` is what remains, with the sign of the left operand: `-7 / 2` is `-3` and `-7 % 2` is `-1`.

The divisor must be proven not to be zero, by its range or by a guard:

```
if (count == 0) {
    return 0;
}
return total / count;    // count is not zero here
```

A comparison such as `count > 0` proves it too. Inside `unproven`, an unproven divisor is tested while the program runs. A divisor that is always zero is a compile error.

A quotient must fit where it goes, like any other result: `Int32.min / -1` does not fit in `Int32`, and `Int64.min / -1` does not fit in `Int64`. A remainder always fits, and `Int64.min % -1` is `0`.

## Mutable locals and loops

`mutable name: Type = value;` or `mutable name := value;` declares a local that `name = value;` can change. A new value must be proven, or inside `unproven` checked, to fit the local's type. `while (condition) { ... }` repeats while the condition holds.

```
mutable i := 0;
while (i < 10) {
    i = i + 1;    // i is at most 10
}
// i is exactly 10
```

The checker finds the ranges that hold whenever the condition is tested, by this method:

1. Start with the ranges on entry. Run up to two passes over the ranges, adding what each pass can produce.
2. If a bound is still moving, send it to its type's limit until nothing changes.
3. Run one more pass from there to bring limits back inside what the condition and guards allow.
4. Check the loop body against the result. After the loop, the condition is also known to be false.

Nothing is assumed about the number of passes, and Oak does not prove that a loop ends. A quantity that grows with the number of passes, such as a running total, ends up with a wide range and needs a guard or `unproven`. Loops nest at most six deep.

## Unproven blocks

Proof is the default. `unproven { ... }` is for code that is not ready to prove everything: what the checker cannot prove there, it tests while the program runs.

```
function total(a: Int32, b: Int32) -> Int32 {
    unproven {
        sum := a + b;    // tested here
        return sum;      // known to fit
    }
}
```

- Only an unproven narrowing, `Int64` overflow or nonzero divisor is tested. Proven operations cost nothing extra.
- An operation that could never succeed is still a compile error.
- A failed test stops the program with exit code 3 and writes the file name, line and column to stderr. Nothing wraps or truncates. Handling a failure in Oak code is not supported.
- The block covers only the code written in it. Functions called from it keep their own rules.
- Like other blocks, it scopes the names declared in it. What it learns about outer names still holds after it.

The syntax is experimental.

Not in this slice: user-defined types, async, a language server, an interpreter, and additional targets. In particular, the documented source syntax is not a stable compatibility promise.

## Experimental design: input, results and async

None of this section is implemented. Names and syntax may change. "Direction" is what has been decided so far; "Proposals" are suggestions that are not yet agreed.

### Direction

**Input.** `process.getInputStream()` returns a `CharacterReadStream` with:

- `readCharacter() -> Result<Character, StreamError>`
- `readLine() -> Result<String, StreamError>`

A `String` is a block of UTF-8, and a `Character` is a pointer into such a block. Each number type may have a static `parse(CharacterReadStream)`: `Int32.parse` returns `Result<Int32, ParseError>`, and `Int64.parse` returns an `Int64` result.

**Results.** A `Result` is much like a JavaScript promise, but synchronous: it already holds its value or error. `then()`, `catch()`, `finally()`, `onValue()` and `onError()` each return a new `Result`. `await()` returns the value, and compiles only once the `Result` is proven successful or its errors are handled.

- A `catch` that names no error type handles every error. Handling can also cover each error type the `Result` exposes.
- `return` inside a `then` or `catch` block leaves only that block.
- There is no `isError()`. Use the value inside `then`, or handle the error with `catch`. Inspecting an asynchronous result's state would mean waiting for it, much as `await()` does.

```
return Int32.parse(input)
    .then((value) {
        process.getOutputStream().writeLine(value);
        return 0;
    })
    .catch((error) {
        return 1;
    })
    .await();
```

The block syntax in this example is a placeholder.

**Async.** Asynchronous work returns an `AsyncResult`, with no `async` or `await` keywords in the language. When a waiting `AsyncResult` does not have its value or error yet, the next queued one is checked or started. `CurrentProcess` may provide an `AsyncRunner` whose `schedule()` queues work.

### Proposals

**Method types.** `Result<T, E>` holds a `T` or an error from `E`, the set of error types still possible. A callback's parameter type says which errors it handles.

| Method | Callback takes | Callback returns | Result |
| --- | --- | --- | --- |
| `then` | the value | `U` | `Result<U, E>` |
| `then` | the value | `Result<U, F>` | `Result<U, E or F>` |
| `catch` | an error | `T` | `Result<T, E minus that error>` |
| `catch` | an error | `Result<T, F>` | `Result<T, (E minus that error) or F>` |
| `onValue` | the value | nothing or `Result<_, F>` | same value, `E or F` |
| `onError` | an error | nothing or `Result<_, F>` | same error, `E or F` |
| `finally` | nothing | nothing or `Result<_, F>` | same outcome, `E or F` |

`onError` observes an error without handling it. If an `onValue`, `onError` or `finally` callback fails, its error replaces the original outcome.

**Checking.** Inside `unproven`, `await()` compiles with errors still possible and stops the program if one occurs. Silently dropping a `Result` that can fail is a compile error. Blocks can read outer names but not assign them.

**Parsing.** `parse` skips leading whitespace, reads an optional `-` and digits, and leaves the next character unread. `ParseError` distinguishes end of input, not a number, out of range and stream failure. `StreamError` distinguishes end of input, invalid UTF-8 and a failed read.

**Strings.** A `Character` is one Unicode code point. UTF-8 blocks are reference counted, and a `Character` keeps its block alive.

**Scheduling.** Each task has its own stack, such as a Windows fiber, so a waiting task can be set aside and any ready one resumed. Tasks first take turns on one thread.
