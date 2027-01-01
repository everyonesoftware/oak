# Windows-first language slice

The Rust front end owns name resolution, type checking and conditions. It lowers accepted programs to typed IR with explicit conversions. C emission consumes the IR, not syntax or proof state. The build driver invokes a C toolchain; the executable contains its own Oak runtime support.

The initial grammar is experimental. It supports top-level `function` definitions, typed parameters and initialized locals, return statements, integer arithmetic, integer comparisons and `&&`/`||` in `if` statements, and direct function calls. The console entry point is `function main(process: CurrentProcess) -> Int32`. Its current output API is `process.getOutputStream().writeLine(value)` for `Int32` values. Return values are process exit codes. Stdout failures produce a host error (exit code 2); typed I/O outcomes are not part of this slice.

Parameters use `name: Type`; function return types still use `-> Type`. Declare a local with `name: Type = expression;` or let Oak infer the local's type with `name := expression;`. Both forms create a new binding and require an initializer. The older type-first syntax is not accepted.

An inferred local has the type of its initializer, not the smallest type that could hold the value. If `value` is `Int64`, `copy := value;` is `Int64` even when a condition proves it fits in `Int32`. Use `narrowed: Int32 = value;` to request the conversion; Oak rejects it unless proven exact. Oak can retain range facts about `copy` and use them to prove a later conversion without changing `copy`'s type. Integer literals use `Int32` when they fit, otherwise `Int64`.

Numeric values use signed `Int32` and `Int64`. Literals have exact ranges. Parameters and locals cannot be reassigned unless a local is declared `mutable`. The checker narrows ranges from comparisons, including between two variables: `i < limit` means `i` is below the largest possible `limit`. It can use the false path of an early-return guard (`if (value < Int32.min || value > Int32.max) { return 1; }`). After a branch that can continue, a range covers both taking and skipping it. It rejects an implicit conversion unless the possible range fits. It does not specialize functions based on callers.

## Arithmetic

`+`, `-` and `*` work on integers, with `*` binding tighter, and parentheses group. Expressions can be used wherever a value can, including conditions and arguments. Unary `-` applies only to literals. Operands and arguments are evaluated from left to right.

Arithmetic means mathematical arithmetic: it never wraps or truncates, and a program compiles only if the result is proven to fit where it goes. Two `Int32` values can be added into an `Int64`, but returning their sum as `Int32` needs a proof. An inferred local takes the wider operand type, so `sum := a + b;` with `Int32` operands is an `Int32` and must be proven to fit; write `sum: Int64 = a + b;` for the wider result. Every intermediate result must be proven to fit in `Int64`.

The checker derives a result's range from its operands' ranges. It does not relate values to each other: `a - a` is not known to be zero. Guards learn about parameters and locals from comparisons. `!=` trims an excluded value only at either end of a range.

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

- Only an unproven narrowing or `Int64` overflow is tested. Proven operations cost nothing extra.
- An operation that could never succeed is still a compile error.
- A failed test stops the program with exit code 3 and writes the file name, line and column to stderr. Nothing wraps or truncates. Handling a failure in Oak code is not supported.
- The block covers only the code written in it. Functions called from it keep their own rules.
- Like other blocks, it scopes the names declared in it. What it learns about outer names still holds after it.

The syntax is experimental.

Not in this slice: division, user-defined types, async, a language server, an interpreter, and additional targets. In particular, the documented source syntax is not a stable compatibility promise.
