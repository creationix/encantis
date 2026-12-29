# Encantis Grammar

This document gives the syntax of Encantis: every form the parser accepts, as a grammar rule with examples. The parser runs the Ohm grammar [`packages/compiler/encantis-grammar.ohm`](../packages/compiler/encantis-grammar.ohm), and the rules here are its rules, under the same names and with their alternatives in the same order. What each form means (its types, what is an error, what traps, what it compiles to) is in the language reference, [`docs/encantis.md`](encantis.md).

## Notation

- Rules have the Ohm grammar's names. A rule whose name starts with a capital is syntactic: whitespace and comments may stand between its parts. One whose name starts with a lower-case letter is lexical: it is written as one piece, with nothing between its parts.
- `"x"` is the text `x`. `a b` is `a` then `b`. `a | b` tries `a` first and `b` only where `a` does not match: alternatives are ordered, and the first that matches is taken. `a?` is optional, `a*` repeats zero or more times, `a+` one or more times, and `( )` groups.
- `~a` matches nothing and only where `a` does not follow; `&a` matches nothing and only where `a` follows.
- `ListOf<X, ",">` is zero or more `X` separated by commas, and `NonemptyListOf<X, ",">` one or more.
- A keyword in quotes, such as `"let"`, matches only as a whole word: the Ohm grammar has a rule for each (`let = "let" ~identChar`), so `letter` is a name and not `let` followed by `ter`. A few small lexical rules of the Ohm grammar (`binaryDigit`, `hexByte`, `unsignedName`, ...) are written out in place here.
- `-- text` is a comment. An Ohm case name (`-- named`) is shown where it is the name a message uses.

---

## Lexical Structure

### Whitespace and Comments

```ebnf
space        = " " | "\t" | "\n" | "\r" | comment
comment      = lineComment | blockComment
lineComment  = "//" (~"\n" any)*
blockComment = "/*" (~"*/" any)* "*/"
```

```encantis
// A line comment

/*
 * A block comment
 */

func add(a: i32, b: i32) -> i32 {  // a comment at the end of a line
  return a + b
}
```

Block comments do not nest. A line break is whitespace like any other, and a statement ends only where what it holds can go no further: `let a = x` with `-1` on the next line is `let a = x - 1`. A `(` that starts a line is the exception: it starts a statement, so `f()` with `(a, b) = v` on the next line is two statements, never the call `f()(a, b)` (`parenOnNextLine`, below). A type name followed by `(` is the exception: a generic type applied is written with no space before its parenthesis (below), so a type can end a line.

### Identifiers

```ebnf
ident      = ~keyword lowerStart identChar*
typeIdent  = upperStart identChar*
lowerStart = "a".."z"
upperStart = "A".."Z"
identChar  = asciiLetter | digit | "_"
asciiLetter = "a".."z" | "A".."Z"
```

An identifier (a function, a variable, a parameter, a field) starts with a lower-case letter; a type identifier starts with a capital. Both go on with letters, digits and `_`:

```encantis
count
user_name
my_value
prime32_1
Point
Vector3D
```

A `-` is never part of a name: `n-1` is `n` minus 1. The letters are ASCII.

### Keywords

```ebnf
keyword = ( "if" | "elif" | "else" | "while" | "for" | "in" | "loop" | "do" | "match"
          | "break" | "continue" | "return" | "when" | "defer"
          | "func" | "let" | "set" | "global" | "data" | "def" | "type" | "enum"
          | "import" | "export" | "memory" | "inline" | "mut" | "extern"
          | "as" | "to" | "asbits" | "within" | "true" | "false" | "none" | "sizeof" | "comptime" ) ~identChar
```

A keyword is not an identifier, though a longer name that starts with one is (`format`, `iffy`, `types`). `match` and `set` were removed from the language and stay reserved: a statement that starts with either is a syntax error that says what to write instead (reference 1.4). `comptime` is a keyword: it marks the compile-time parameters of a generic function or a generic type and cannot name a function, a variable or a parameter. `test` and `assert` are not reserved: each is a keyword only where it starts a test or an `assert` statement, and anywhere else it is a name.

### Number Literals

```ebnf
numberLiteral  = floatLiteral ~numberTail | intLiteral ~numberTail | malformedNumber
numberTail     = letter | digit | "_"
numberLiteral_int also needs no "." digit after it, so 1.0foo is no 1 followed by .0foo
malformedNumber = "-"? digit+ ("." digit+)? (("e" | "E") ("+" | "-")? digit*)? numberTail*
                                                -- an error: 0d12, 0o17, 0b102, 0x1g, 12a, 1e-10, 1.0foo
intLiteral     = "-"? ( hexLiteral | binaryLiteral | decimalLiteral )
decimalLiteral = digit+
hexLiteral     = "0x" hexDigit+                 -- hexDigit: 0-9, a-f, A-F
binaryLiteral  = "0b" ("0" | "1")+
floatLiteral   = "-"? digit+ "." digit+ exponent?
exponent       = ("e" | "E") ("+" | "-")? digit+
```

```encantis
42              // decimal
0xFF            // hexadecimal (255)
0b1010          // binary (10)
-123            // negative

3.14159
-2.5
1.0e10          // an exponent needs the digits and the point before it
6.022e23
-1.5e-10
```

A float has digits on both sides of its point: `1.` and `.5` are not numbers, and neither is `1e10`. A literal's type is written after it with a colon, `42:i64`, `2.5:f32` (`CastExpr`, below).

### String Literals

```ebnf
stringLiteral = utf8String | hexString | malformedString
utf8String    = "\"" dqChar* "\""
hexString     = "x\"" (hexDigit hexDigit | blank)* "\""
blank         = " " | "\t" | "\n" | "\r"   -- no comment between the quotes
malformedString = ("x" | "b") "\"" dqChar* "\""   -- a near miss: an error
dqChar        = escapeSeq | ~("\"" | "\\") any
escapeSeq     = "\\" "x" hexDigit hexDigit       -- hex: the byte HH
              | "\\" escapeChar                  -- simple
escapeChar    = "n" | "t" | "r" | "\\" | "\"" | "'"
```

A string is written in double quotes and is bytes in memory:

```encantis
"Hello, world!"
"escapes: \n \t \r \\ \" \'"
"\x48\x69"          // \xHH is the byte HH
"é"                 // a character is its UTF-8 bytes: two here
x"48 65 6C 6c 6F"   // hex bytes, either case; spaces between them are ignored
```

A hex string whose content is not hex bytes is an error at the literal (`x"abc" is no hex string`), never a name `x` followed by a string, and so is a string with `b` before it.

### Codepoint Literals

```ebnf
codepointLiteral = "'" sqChar* "'"
sqChar           = escapeSeq | ~("'" | "\\") any
```

Single quotes hold one codepoint, not a string: one character or escape, which is the integer literal of its value. The escapes are a string's, with `\xHH` the codepoint HH. `''` and several characters (`'ok'`) are errors.

```encantis
'a'             // 97
'é'             // 233
'😀'            // 128512
```

### Boolean Literals and `none`

```ebnf
boolLiteral = "true" | "false"
noneLiteral = "none"
literal     = numberLiteral | stringLiteral | codepointLiteral | boolLiteral | noneLiteral
```

`none` is the none of every optional (`?*T`, `?[]T`), its type given by where it is used (reference 2.5). It is a keyword, so it names nothing else.

---

## Modules and Declarations

```ebnf
Module      = Declaration*
Declaration = ImportDecl | ExportDecl | FuncDecl | TypeDecl | EnumDecl
            | DataDecl | DefDecl | GlobalDecl | MemoryDecl | TestDecl
```

A module, one source file, is a list of declarations in any order. Statements stand only in function bodies and tests.

### Imports

```ebnf
ImportDecl      = "import" stringLiteral "(" ImportListItem+ ")"    -- group
                | "import" stringLiteral ImportGroupItem            -- single
ImportListItem  = ImportGroupItem | ImportName
ImportName      = importedName                                      -- name
                | stringLiteral                                     -- noName: an error
ImportGroupItem = stringLiteral ImportItem
ImportItem      = "func" typeIdent ParamList "->" "type"            -- typeFunc: a generic type
                | "func" ident? FuncSignature                       -- func
                | "global" ident TypeAnnotation                     -- global
                | "def" ident                                       -- def
                | TypeDecl                                          -- type: a brand
```

The first string names the module: a host module (`"env"`, `"wasi_snapshot_preview1"`), or another source file when it starts with `./`, `../` or `/`. The second names what is imported, and the declaration after it gives the name it is known by here and its signature. In parentheses, a name of another source file may stand alone, and is then what that file declares. `importedName` is a string that holds an `ident` or a `typeIdent` and nothing else; any other string alone is an error that says to give it a name.

```encantis
import "env" "log" func log(msg: []u8)

import "wasi_snapshot_preview1" (
  "fd_write" func fd_write(fd: i32, iovs: [][]u8, nwritten: *mut u32) -> i32
  "fd_read" func fd_read(fd: i32, iovs: [][]mut u8, nread: *mut u32) -> i32
)

import "env" "memory_offset" global offset: i32

import "./containers" ("Vec" "vec" "push")
```

**Generics from another source module:** where its declaration is written, a generic function is imported with its signature, comptime parameters included, and a generic type as the function it is, with no body: `func`, its upper-case name, its parameter list and `-> type`. This is the only import item whose name is upper-case.

```encantis
import "./containers" (
  "Vec" func Vec(comptime T: type) -> type
  "vec" func vec(comptime T: type, cap: u32) -> *mut Vec(T)
  "push" func push(comptime T: type, v: *mut Vec(T), x: T)
)
```

An imported function may be written without a name, but then nothing can call it.

**A type from another source module** is imported by its name, or by writing its declaration again, under the name it has here (the reference, 7.1). An enum's declaration is no import item, and neither is a variant's: both are imported by name.

```encantis
import "./ropes" (
  "Point" "Shape" "Circle"
  "RopeId" type Rope = brand u32
  "length" func length(id: Rope) -> u32
)
```

### Exports

```ebnf
ExportDecl = "export" TypeDecl                   -- type: by its name
           | "export" EnumDecl                   -- enum: by its name, and its variants by theirs
           | "export" stringLiteral Exportable   -- named
           | "export" Exportable                 -- unnamed
Exportable = FuncDecl | GlobalDecl | DefDecl | MemoryDecl
```

```encantis
export func add(a: i32, b: i32) -> i32 => a + b    // exported as "add"
export "_start" func main() { }                    // exported as "_start"
export global counter: i32 = 0
export def stone = 2                               // for other source files only
export memory                                      // exported as "memory"
export memory 8
export "mem" memory 8
export type RopeId = brand u32                     // exported as "RopeId"
export enum Shape { Dot, Circle(r: f32) }          // exported as "Shape", "Dot" and "Circle"
```

An export without a string takes the declaration's name. A type and an enum are exported only so: `export "P" type Point = ...` is a syntax error. A function without a name, and one named with a capital (`func Area(w: u32) -> u32`, `upperName`), parse so that the checker can say what is wrong: a function has a lower-case name (the reference, 3.4).

### Functions

```ebnf
FuncDecl      = "func" typeIdent ParamList "->" "type" "=>" brand Type -- typeFuncBrand: a generic brand
              | "func" typeIdent ParamList "->" "type" "=>" Type   -- typeFunc: a generic type
              | "func" typeIdent ParamList ("->" Type)? Body       -- upperName: a near miss
              | "inline"? "func" ident? FuncSignature Body        -- func
FuncSignature = ParamList ("->" Type)?                             -- params
              | BaseType ("->" Type)?                              -- plain: an unnamed input
ParamList     = "(" ListOf<Param, ","> ")"
Param         = "comptime" typeIdent ":" TypeClasses -- comptimeType: a type parameter
              | "comptime" ident ":" TypeClasses    -- comptimeTypeLower: a near miss
              | "comptime" ident TypeAnnotation     -- comptimeValue: a function or value parameter
              | "comptime" typeIdent TypeAnnotation -- comptimeValueUpper: a near miss
              | typeIdent ":" TypeClasses           -- typeNoComptime: a near miss
              | Field                               -- plain
TypeClasses   = "type"                              -- any: a type parameter of no class
              | NonemptyListOf<typeClass, "+">      -- classes: one; several joined by + are a near miss
typeClass     = ("int" | "float" | "eq" | "ord") ~identChar
FieldList     = NonemptyListOf<Field, ",">
Field         = ident TypeAnnotation                -- named
              | Type                                -- anonymous
TypeAnnotation = ":" Type
Body          = Block                               -- block
              | "=>" Expr                           -- arrow
Block         = "{" Statement* "}"
```

```encantis
func add(a: i32, b: i32) -> i32 {
  return a + b
}

func double(x: i32) -> i32 => x * 2               // an arrow body is the result

func divmod(a: i32, b: i32) -> (quotient: i32, remainder: i32) {
  return (quotient: a / b, remainder: a % b)
}

func get_pi() -> f64 => 3.14159
func reset() { }                                  // no result

func negate i32 -> i32 => 0                       // the plain form: an unnamed input

inline func square(x: f32) -> f32 => x * x        // each call is the body, put in at the call
```

There is no lambda: a function is declared at module level, in a test, or as a statement in a body (a nested function, reference 3.4). The result after `->` is a type; `-> (q: i32, r: i32)` is a tuple type with two named fields.

`inline` before `func` makes a function inline: each call of it compiles to its body, put in where the call is (reference 3.5). The checker takes `inline` only on a function at module level.

**Compile-time parameters** (generic functions):

```encantis
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func scale(comptime T: int, x: T) -> T => x * 3
func at(xs: []T, comptime T: type, i: u32) -> T => xs.ptr[i]
func sum(comptime n: u32, xs: *[n]u32) -> (total: u32) {
  total = 0
  for x in xs { total += x }
}
func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) { }
```

A type parameter is `comptime T: type`, or names one class after the colon (`comptime T: int`, `comptime T: float`): what the body may do with a `T` (reference 8.3). The classes nest, so one is always enough; classes joined by `+` (`comptime T: int + ord`) are parsed so that the compiler can say which one to write (`int`, which includes `ord`). The class names are not reserved: they are classes only there.

A `comptime` parameter of a function type is given the name of a function, and one of an integer type (`comptime n: u32`) a number. The checker tells them apart by the type; a parameter of any other type is an error.

`comptime` can only be written in the parameter list of a declaration or of an import item. A struct type, a result, an enum payload and a function type are lists of fields, not of parameters, so `type P = (comptime T: type)` and `-> (comptime T: type)` are syntax errors, and `type` is not a type anywhere else (`let t: type` is a syntax error too).

Three near misses, `comptime t: type` (a lower-case type parameter), `T: type` (no `comptime`) and `comptime N: u32` (an upper-case value parameter, with `[N]T` where it is used), are parsed so that the compiler can say what to write instead.

**Generic types** (a function from types to a type):

```encantis
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func Pair(comptime A: type, comptime B: type) -> type => (first: A, second: B)
func Ring(comptime n: u32, comptime T: type) -> type => (head: u32#n, items: *mut [n]T)
```

The name is upper-case, the result is the keyword `type`, and the body is one type after `=>`: there is no block body. Its parameters are type parameters and value parameters. It may be exported like a function. Only a generic type has a result of `type`; `func vec(...) -> type` with a lower-case name is a syntax error.

### Type Declarations

```ebnf
TypeDecl = "type" typeIdent "=" "extern" "(" FieldList ")"
         | "type" typeIdent "=" brand Type                -- brand
         | "type" typeIdent "=" Type
brand    = "brand" ~identChar
```

`brand` before a type's body makes it a brand, a type of its own ([reference 2.13](encantis.md#213-brands)): `type RopeId = brand u32`, `func Set(comptime K: type) -> type => brand (items: []K, n: u32)`. It is no keyword: anywhere else `brand` is a name.

```encantis
type Point = (x: f64, y: f64)        // a struct
type Pair = (i32, i32)               // a tuple
type BinaryOp = (i32, i32) -> i32    // a function type
type BytePtr = *u8                   // a pointer
type Buffer = [1024]u8               // a fixed array
type Ciovec = extern (buf: [*]u8, buf_len: u32)   // a struct with C's layout
```

A type's name is upper-case. `extern` before a struct's parentheses gives it wasm32's C layout in memory (reference 9.6); it is written only there, as all of a type declaration's body, and `extern (u32)` is a struct of one field, not a `u32`.

### Enum Declarations

```ebnf
EnumDecl    = "enum" typeIdent "{" EnumVariant* "}"
EnumVariant = typeIdent ("(" FieldList ")")? ","?
```

```encantis
enum Shape {
  Empty,
  Circle(r: f64),
  Rect(w: f64, h: f64)
}
```

An enum is a type: its name is used where a type is, and each variant is a value, `Empty` or `Circle(1.5)` (reference 2.9). An enum declaration stands at module level only, and an enum with type parameters is a syntax error. The commas between variants are optional, and a variant's field list is a struct's, never empty (`Empty()` is a syntax error).

### Definitions

```ebnf
DefDecl = "def" ident "=" Expr
```

```encantis
def pi = 3.14159:f64
def max_size = 1024:u32                   // a type is written on the value
def enabled = true
def next = 'a' + 1
```

A `def` names a compile-time value, a number or a bool, written in place wherever the name is used. A string or an array is not one: `data` lays those out in memory.

### Data

```ebnf
DataDecl  = "data" ident ":" Type DataPlace? "=" Expr   -- typed
          | "data" ident DataPlace? "=" Expr            -- bare
DataPlace = "@" Expr                                    -- the address it is placed at
```

```encantis
data greeting = "Hello, world!"           // *[13]u8
data table = [1:u64, 2, 3, 4]             // *[4]u64
data buf = mut [0:u8; 1024]               // *mut [1024]u8
data names: [][]u8 = ["Ada", "Grace"]     // a slice of slices
data screen @ 0x10000 = mut [0:u8; 4096]  // placed at that address
```

### Globals

```ebnf
GlobalDecl      = "global" PatternWithType ("=" Expr)?
PatternWithType = Pattern TypeAnnotation?
```

```encantis
global counter: i32 = 0
global limit: u32 = 100
global origin = 0:u32               // the type from the value
global name: []u8 = "default"
global gen: *mut Rng                // set before it is read
```

Without a value a global needs a type of which no value can be written without an address: `global counter: i32` is an error that says to write `= 0`. A global holds one variable. The grammar takes a pattern, `global (a, b) = (1, 2)`, which the compiler refuses (`global destructuring is not supported yet`).

### Memory

```ebnf
MemoryDecl = "memory" intLiteral   -- sized
           | "memory"              -- bare
```

```encantis
memory          // the compiler sizes it from the program's data, with no maximum
memory 8        // at least 8 pages of 64 KiB
```

### Tests

```ebnf
TestDecl  = "test" stringLiteral TestBlock
TestBlock = "{" TestItem* "}"
TestItem  = TestDecl | ImportDecl | DataDecl | DefDecl | FuncDecl | Statement
```

```encantis
test "parsing" {
  def limit = 10
  func twice(x: u32) -> u32 => x * 2

  test "small numbers" {
    assert twice(3) == 6
  }
  test "the limit" {
    assert twice(limit) == 20
  }
}
```

A test holds statements, declarations of its own and nested tests (reference, chapter Tests). Every test has a name. The compiler runs only tests that hold statements and no nested tests: the statements beside nested tests parse and are never run.

---

## Types

```ebnf
Type = BaseType "->" Type   -- func: a function type, right-associative
     | BaseType             -- base

BaseType = "?" "[*]" "mut" Type                          -- optManyPointerMut
         | "?" "[*]" Type                                -- optManyPointer
         | "?" "[]" "mut" Type                           -- optSliceMut
         | "?" "[]" Type                                 -- optSlice
         | "?" "*" "mut" Type                            -- optPointerMut
         | "?" "*" Type                                  -- optPointer
         | "?" typeApplyHead NonemptyListOf<TypeArg, ","> ")" -- optApply
         | "?" typeIdent                                 -- optNamed
         | "[" arrayFraming "]" "mut" Type               -- arrayMut: an error
         | "[" arrayFraming "]" Type                     -- array
         | ~BracketForm "[" Expr "]" "mut" Type          -- lengthMut: an error, or a writable table
         | ~BracketForm "[" Expr "]" Type                -- length
         | ~BracketForm "[" typeIdent "]" "mut" Type     -- lengthUpperMut: a writable table
         | ~BracketForm "[" typeIdent "]" Type           -- lengthUpper: a table, or a near miss
         | "[*]" "mut" Type                              -- manyPointerMut
         | "[*]" Type                                    -- manyPointer
         | "[]" "mut" Type                               -- sliceMut
         | "[]" Type                                     -- slice
         | "*" "mut" Type                                -- pointerMut
         | "*" Type                                      -- pointer
         | "(" FieldList? ")"                            -- composite
         | rangedHead Expr ")"                           -- rangedComputed
         | rangedUnsigned                                -- rangedPrimitive
         | PrimitiveType                                 -- primitive
         | typeApplyHead NonemptyListOf<TypeArg, ","> ")" -- apply
         | typeIdent                                     -- named

BracketForm    = "[" ("*" | "!" | "#" | "?")
arrayFraming   = ~("0" ("x" | "b")) digit+               -- explicit
               | "!"                                     -- nullTerminated
typeApplyHead  = typeIdent "("
TypeArg        = Type &("," | ")")                       -- type
               | Expr                                    -- value
numberName     = "i64" | "i32" | "i16" | "i8" | unsignedName | "f32" | "f64"
PrimitiveType  = numberName | "bool"
rangedUnsigned = unsignedName "#" (digit+ | ident)
rangedHead     = unsignedName "#("
unsignedName   = "u512" | "u256" | "u128" | "u64" | "u32" | "u16" | "u8"
```

`mut` after `[]`, `[*]` and `*` makes a pointer or slice writable. `mut` after the brackets of a fixed array (`[N]mut T`, `*[!]mut T`) parses only to be refused with where it goes: `[3]mut u8 is no type: mut is written after *, [] or [*], as in *mut [3]u8`.

**Nesting.** Brackets (`(`, `[`, `{`), and prefixes before what they apply to (`-`, `~`, `!`, `&`, `*`, `?`, `mut`, `[]`, `[*]`, `[N]`), nest at most 128 deep: a prefix counts until its operand, and one before a bracket as long as the bracket is open. Deeper source is the error `nested more than 128 deep` at the first place it goes deeper, and is not parsed.

### Primitive and Ranged Types

```encantis
i8  i16  i32  i64                       // signed integers
u8  u16  u32  u64  u128  u256  u512     // unsigned integers
f32  f64                                // floats
bool
```

An unsigned integer type can carry an upper bound: `u32#N` holds the values `0` to `N - 1`.

```encantis
u8#16                  // 0 to 15
u32#6                  // 0 to 5
u32#n                  // a bound that is a name: a def, or a value parameter
u32#(n + 1)            // any other constant, in parentheses
```

A name after `#` is lexical, as an identifier is, so `u32#n_1` is the bound named `n_1`: write `u32#(n - 1)`. There is no space before or after the `#`.

### Tuples and Structs

```encantis
(i32, i32)             // a tuple of two
()                     // no value: the result of a function that returns nothing
(x: f64, y: f64)       // a struct
(name: []u8, age: u32)
(v: f64)               // a struct of one field
```

**Grouping:** one type without a name in parentheses is that type, wherever a type is written: `(u32)` is `u32`, `((i32, i32))` is `(i32, i32)`, and `(Point)(1.0, 2.0)` constructs a `Point`. There is no tuple of one element. After `->` the parentheses list the results, so `-> ((q: i32, r: i32))` is one result that is a struct, where `-> (q: i32, r: i32)` lists two result fields.

### Pointers, Slices and Many-Pointers

```encantis
*i32                   // a pointer to one i32, read-only
*mut Point             // a pointer through which a Point is written
**u8                   // a pointer to a pointer
[]u8                   // a slice: an address and a length
[]mut u8               // a slice through which bytes are written
[*]u8                  // a many-pointer: an address, no length
?*Node                 // an optional pointer: a pointer or none, one word, 0 for none
?[]u8                  // an optional slice
?Text                  // a named type made optional: a name for a pointer or a slice
*[]u8                  // a pointer to a slice
[][]u8                 // a slice of slices
```

### Array Types

An array type is a bracket form followed by the element type. A length is a decimal number or any compile-time constant expression: `[n]T`, `[k * 2]T`, `[(n + 31) / 32]u32`, `[sizeof(T) * 4]u8`, `[0x10]u8`. The bracket forms of `arrayFraming` are tried first; whatever else stands between the brackets is read as an expression, unless it starts with `*`, `!`, `#` or `?`, as the forms `[*]` and `[!]` do (`[?]T` and `[#]T` were removed, and say so: a sequence is stored as a `[]T`). A near miss of one of those, `[*:0]u8` or `[!u8]`, is a syntax error at the place that form went wrong. A length with a radix prefix is read as an expression, so `[0x10]u8` is sixteen bytes.

```encantis
[5]u8                  // five bytes held by value, in registers
[n]u32                 // a length that is a def or a value parameter
*[16]u8                // a pointer to 16 bytes
*mut [16]u8            // the same, writable
*[!]u8                 // a pointer to bytes ending at a zero byte
*[2][3]i32             // a pointer to 2 rows of 3, in place
*[2]*[3]i32            // a pointer to a table: 2 pointers to rows of 3
[*][5]u8               // a many-pointer to rows of 5
[][3]i32               // a slice of rows of 3
```

Only `[N]T` with a length is a value; every other bracket form is a pointer or a slice. An element that is a fixed array lies in place, rows one after another, wherever it is (reference 2.5, Nesting); a table of row pointers is written as one, `*[N]*[M]T`. A terminated array (`[!]T`) is held as its pointer, and the checker takes one only right after a `*`: `[!]u8` and `[][!]u8` are errors that say to write the `*` (`*[!]u8`, `[]*[!]u8`).

### Generic Types Applied

**A generic type applied**, `Vec(u32)`, `Map(K, Vec(V))`, `*mut Vec(T)`, `Ring(8, u32)`, is a type wherever a type is written. There is no space between the name and the parenthesis: a type can end a line, and the next one can start with a parenthesis. An argument is a type where it parses as one, and otherwise an expression, a number for a value parameter (`Ring(8, u32)`, `Bits(n * 2)`).

### Function Types

```encantis
i32 -> i32                    // one input, one result
(i32, i32) -> i32             // two inputs
(x: i32) -> (result: i32)     // one named input and one named i32 result
i32 -> i32 -> i32             // i32 -> (i32 -> i32)
(i32 -> i32) -> i32           // a function that takes a function
() -> ()                      // nothing in, nothing out
```

---

## Statements

```ebnf
Statement = FuncDecl | LetStmt | WhileStmt | ForStmt | LoopStmt | DoStmt
          | ReturnStmt | BreakStmt | ContinueStmt | DeferStmt | AssertStmt
          | PatternAssignStmt | AssignmentStmt | ExpressionStmt
```

A `func` in a body declares a nested function (reference 3.4); it has the module rule's forms, and the checker refuses the generic ones there, and `inline`. `func` and `inline` are keywords, so no other statement starts with them.

Function syntax Encantis does not have gets a syntax error that says what to write instead, in place of the list of what was expected: a lambda (`|x| x > n`, `|| true`, `(x) => x + 1`, `x => x + 1`, `(x: u32) -> u32 => ...`), `fn` where a declaration or an argument starts (`fn twice(x: u32) ...`, `fn(x) { ... }`), `func` where an expression is wanted, and `export` inside a body or a test. Reference 3.4 lists the rules; every other syntax error keeps the list.

### Let

```ebnf
LetStmt     = "let" PatternWithType ("=" Expr)?
bindingName = ident | discard
discard     = "_" ~identChar                      -- binds nothing
```

Without a value a `let` needs one name and its type. In `let ptr: *u8`, `ptr` must be assigned before it is read.

```encantis
let x = 42                    // the type from the value
let y: i32 = 100
let (a, b) = (10, 20)         // by position
let (q, r) = divmod(17, 5)
let (x:, y:) = point          // fields by name
```

Several names take parentheses: `let q, r = divmod(17, 5)` is a syntax error that says to write `let (q, r) = ...`.

### Assignment

```ebnf
PatternAssignStmt = "(" PatternList ")" "=" ~"=" Expr
AssignmentStmt = LValue assignOp Expr
LValue         = ident AccessSuffix*
assignOp       = "<<<=" | ">>>=" | "<<=" | ">>="
               | "+=" | "-=" | "*=" | "/=" | "%="
               | "&=" | "|=" | "^="
               | "="
```

```encantis
x = 42
count += 1
bits &= 0xFF
value <<<= 13                 // rotate left
p.x = 1.0                     // a field
buf[i] = 0                    // an element
ptr.* = v                     // through a pointer
grid[r][c] = 1
buf[0..4] = src[i..i+4]      // a range copy, checked at run time
buf[..] = 0                   // a range fill
(a, b) = (b, a)               // through a pattern: the whole value is read before either is assigned
(q, _) = divmod(18, 5)
```

The target of `AssignmentStmt` is a name followed by accesses. `PatternAssignStmt` assigns variables that exist through a pattern, as `let` declares new ones; since a statement may start with `(`, a `(` at the start of a line never continues the line before (`PostfixExpr`, below). `set (a, b) = ...` was this statement before, and is a syntax error that says to drop `set`.

### Loops

```ebnf
WhileStmt  = "while" "let" LetPattern "=" Expr Block  -- whileLet
           | "while" Expr Block                       -- while
ForStmt    = "for" ForBinding "in" Expr Block
ForBinding = bindingName "," "&"? bindingName   -- withIndex
           | "&"? bindingName                   -- valueOnly
LoopStmt   = "loop" ident? Block                  -- a label: reference 5.3
DoStmt     = "do" ident? Block
```

```encantis
while count < 10 {
  count += 1
}

while let n = at {              // as long as the pattern of an if let matches
  at = n.next
}

for i in 10 { total += i }       // 0 to 9
for item in items { use(item) }  // the elements of a slice or a *[N]T
for i, item in items { }         // with the index first
for &p in particles { p.x += 1 } // each element's address, a *T
for i, &p in particles { }       // & goes on the element's name only

loop {
  break when done
}

loop again {                     // a loop with a label
  continue again when retry
  break
}

do found {                       // wasm's block: break leaves it
  for x in xs {
    break found when x == key
  }
  missing()
}
```

The pattern of a `while let` is an `if let`'s ([Patterns](#patterns)). No `elif` or `else` follows its block.

A label (`again`, `found`) names a `loop` or a `do` for the `break` and `continue` inside it; `while` and `for` have none. Labels are a namespace of their own (reference 5.3).

### Return, Break and Continue

```ebnf
ReturnStmt   = "return" Expr? WhenClause?
BreakStmt    = "break" #(branchLabel)? WhenClause?
ContinueStmt = "continue" #(branchLabel)? WhenClause?
WhenClause   = "when" Expr
branchLabel  = labelSpace* ident &(labelSpace* labelEnd)
labelEnd     = "when" ~identChar | "\n" | "\r" | "}" | "//" | "/*" | end
labelSpace   = " " | "\t" | oneLineComment
```

A name after `break` or `continue` is its label only where it ends the statement on that line: followed by `when`, the end of the line, `}` or a comment. Any other name starts the next statement: `break x = 1` is a `break` and an assignment, `break f()` a `break` and a call, and a name on the next line is a statement of its own. A `return`'s value is not held to its line.

```encantis
return 42
return (x, y)                 // two values
return                        // named results or no result
return 0 when x == 0          // only when the condition holds
break when done
continue when skip
break found                   // to the do or loop named found
continue again when retry     // to the head of the loop named again
```

### Defer and Assert

```ebnf
DeferStmt  = "defer" Expr                         -- the checker takes a call only
AssertStmt = "assert" Expr
```

```encantis
defer reset(m)                // a call; runs when the block exits, newest first
assert n % 2 == 0             // traps when false
```

### Expression Statements

```ebnf
ExpressionStmt = Expr
```

A call or an `if` stands as a statement. The value of a call, if any, is dropped. The name `unreachable` alone as a statement traps unless a declaration gives it another meaning.

---

## Patterns

```ebnf
Pattern     = "(" PatternList ")"   -- tuple
            | ident                 -- ident
            | discard               -- discard: a part that binds nothing
PatternList = NonemptyListOf<PatternElem, ",">
PatternElem = ident ":" bindingName -- namedExplicit: the field, then the variable, or _ for none
            | ident ":"             -- namedShort: a variable named like the field
            | Pattern               -- positional
```

```encantis
let (a, b) = get_pair()           // by position
let ((a, b), c) = nested()        // positions nest
let (x:, y:) = point              // by name: x and y
let (x: px, y: py) = point        // by name, into px and py
let (x:, y: pos_y) = point        // mixed
```

A field taken by name is bound to a variable, or to none with `_`: a pattern does not nest after `name:`.

---

## Expressions

### Precedence

From the loosest binding to the tightest:

| Level | Operators | Rule |
|---|---|---|
| 1 | `??` | `CoalesceExpr` |
| 2 | `\|\|` | `OrExpr` |
| 3 | `&&` | `AndExpr` |
| 4 | `!` | `NotExpr` |
| 5 | `==` `!=` `<` `>` `<=` `>=` | `CompareExpr` |
| 6 | `\|` | `BitOrExpr` |
| 7 | `^` | `BitXorExpr` |
| 8 | `&` | `BitAndExpr` |
| 9 | `<<` `>>` `<<<` `>>>` | `ShiftExpr` |
| 10 | `+` `-` `+\|` `-\|` | `AddExpr` |
| 11 | `*` `/` `%` `*\|` | `MulExpr` |
| 12 | `-` `~` `&` `mut` (prefix) | `UnaryExpr` |
| 13 | `as`, `asbits`, `to`, `within`, `:` | `CastExpr` |
| 14 | `.`, `[ ]`, `( )` (suffix) | `PostfixExpr` |

```ebnf
Expr         = CoalesceExpr
CoalesceExpr = PostfixExpr "??" OrExpr        -- coalesce
             | OrExpr
OrExpr       = OrExpr "||" AndExpr            -- or
             | AndExpr
AndExpr      = AndExpr "&&" NotExpr           -- and
             | NotExpr
NotExpr      = "!" NotExpr                    -- not
             | CompareExpr
CompareExpr  = CompareExpr compareOp BitOrExpr -- compare
             | BitOrExpr
compareOp    = "==" | "!=" | "<=" | ">=" | "<" | ">"
BitOrExpr    = BitOrExpr "|" ~"|" BitXorExpr   -- or
             | BitXorExpr
BitXorExpr   = BitXorExpr "^" BitAndExpr      -- xor
             | BitAndExpr
BitAndExpr   = BitAndExpr "&" ~"&" ShiftExpr  -- and
             | ShiftExpr
ShiftExpr    = ShiftExpr shiftOp AddExpr      -- shift
             | AddExpr
shiftOp      = "<<<" | ">>>" | "<<" | ">>"
AddExpr      = AddExpr addOp MulExpr          -- add
             | MulExpr
addOp        = "+" | "-"
MulExpr      = MulExpr mulOp UnaryExpr        -- mul
             | UnaryExpr
mulOp        = "*" | "/" | "%"
UnaryExpr    = "-" UnaryExpr                  -- neg
             | "~" UnaryExpr                  -- complement
             | "&" UnaryExpr                  -- ref
             | "mut" UnaryExpr                -- mut
             | CastExpr
conversion   = "as" | "to" | "asbits" | "within"
CastExpr     = PostfixExpr conversion Type   -- cast
             | PostfixExpr TypeAnnotation     -- annotation
             | PostfixExpr
PostfixExpr  = PrimaryExpr (~parenOnNextLine PostfixOp)*
parenOnNextLine = (" " | "\t" | lineComment | oneLineComment)* ("\n" | "\r" | blockComment) space* "("
oneLineComment = "/*" (~"*/" ~"\n" ~"\r" any)* "*/"
PostfixOp    = AccessSuffix
             | "(" ArgList? ")"                -- call
```

A `(` at the start of a line is never a call of what ends the line before: it starts a statement, `(a, b) = v` (reference 1.6). `g(\n  a)` and `a +\n  (b)` still continue, since what ends their line asks for more.

Binary operators group from the left: `a - b - c` is `(a - b) - c`. Some consequences of the levels:

- `comptime` begins no expression.
- The left side of `??` is a postfix expression (an index, a call, a member, a name, a parenthesized expression), and its right side is anything of level 2 or tighter: `xs[i] ?? 0 + 1` is `xs[i] ?? (0 + 1)`. `??` does not chain: `a ?? b ?? c` is a syntax error, so write `a ?? (b ?? c)`.
- `!` binds more loosely than a comparison: `!a == b` is `!(a == b)`.
- Each conversion keyword takes a type. Chaining conversions requires parentheses, as in `(x to f32) asbits u32`.
- A cast binds more tightly than a prefix operator: `-x as u32` is `-(x as u32)`, and `&p[1] as [*]u8` is `&(p[1] as [*]u8)`; write `(&p[1]) as [*]u8` for the address cast.
- `x:u32.f()` reads `u32.f()` as the type, which is a syntax error: write `(x:u32).f()`.

### Operators

```encantis
a + b      a - b      a * b      a / b      a % b     // arithmetic; integers wrap
a & b      a | b      a ^ b      ~a                   // bitwise
a << b     a >> b                                     // shifts; >> keeps the sign of a signed value
a <<< b    a >>> b                                    // rotations
a == b     a != b     a < b      a <= b    a > b    a >= b
a && b     a || b     !a                              // bools; && and || skip the right side when they can
-x                                                    // negation
&x                                                    // an address (of a literal: a constant cell)
mut [0:u8; 16]                                        // a writable cell of its own: in a data's value only
xs[i] ?? 0                                            // the element, or 0 when i is out of range
```

### Casts and Type Annotations

```encantis
42:i32                        // a constant given its type
value as u32                  // a view or widening
value to f64                  // a value conversion
value asbits f32              // reinterpret the same bits
value within i32              // truncate and saturate
ptr as *u8                    // a pointer cast
```

### Accesses

```ebnf
AccessSuffix = "." digit+                         -- tupleIndex
             | "." "*"                            -- deref
             | "." PrimitiveType ~identChar       -- typePun
             | "." ident                          -- field
             | "[" Expr? ".." Expr? "]"           -- slice
             | "[" Expr "]"                       -- index
```

```encantis
point.x                       // a field, or a method: p.scale(2.0)
pair.0                        // a tuple element by position
ptr.*                         // what a pointer points to
bytes.u32                     // a type pun: the pointer as a [*]u32
xs[i]                         // an element
matrix[i][j]
s[2..5]                       // a range: elements 2 to 4
s[..n]    s[n..]    s[..]     // from the start, to the end, all
```

The name after the dot is a whole identifier, by the same rule as everywhere else: letters, digits and `_`. A member is a type pun only when that whole name is a primitive type's: `p.u32` and `p.u8[4]` are; `s.boolish`, `p.i8_le`, `v.u32s()` and `p.u32_1` name a field or a method. A `-` after a member is a subtraction: `p.u32-1` is `p.u32 - 1`.

### Primary Expressions

```ebnf
PrimaryExpr = IfExpr
            | ArrayLiteral
            | "sizeof" "(" Type ")"               -- sizeof
            | "(" ArgList ")"                     -- tupleOrStruct
            | "(" Expr ")"                        -- group
            | "(" ")"                             -- unit
            | typeIdent ~parenOnNextLine "(" ArgList? ")"  -- constructor
            | typeIdent                           -- variant
            | literal
            | ident
ArrayLiteral = "[" Expr ";" Expr "]"              -- repeat: value; count
             | "[" ListOf<Expr, ","> ","? "]"     -- list
```

```encantis
42    3.14    "hello"    'a'    true                // literals
()                                                  // no value
(1, 2)                                              // a tuple
(x: 1, y: 2)                                        // a struct
(x:, y:)                                            // fields named like variables: (x: x, y: y)
[1, 2, 3]                                           // an array
[0:u8; 1024]                                        // 1024 zero bytes
Point(1.0, 2.0)                                     // a constructor
Point(y: 2.0, x: 1.0)                               // fields by name
Red                                                 // a unit variant
Rgb(1, 2, 3)                                        // a variant with a payload, a constructor
Vec(u32)(p, 0, 16)                                  // the constructor of a generic type applied
sizeof(u64)                                         // the size of a type in bytes
```

A capitalised name alone (`-- variant`) is a name, as a lower-case one is: a unit variant of an enum (reference 2.9), or, where a type is wanted (an argument for a type parameter, a method call's receiver, `Point.size()`), a type's name, which the checker reads as the type. Tried after `-- constructor`, so `Rgb(1, 2, 3)` stays a constructor; and as for every expression, a line that starts with `(` continues it as a call (1.6). A type that is called constructs a value of it. `Vec(u32)(p, 0, 16)` parses as a call of a call; the checker reads the inner one as the type. A named argument of a constructor and a named element of a tuple literal are the same syntax and mean the same: the value of the field of that name, whatever its place, while an element without a name is the field at its place. Values are computed in the order they are written (reference 2.8).

### Calls and Arguments

```ebnf
ArgList       = NonemptyListOf<Arg, ",">
Arg           = ident ":" Expr                 -- named
              | ident ":"                      -- shorthand
              | TypeLit &("," | ")")           -- type
              | Expr &("," | ")")              -- positional
              | Type &("," | ")")              -- otherType
              | Expr                           -- unfinished
TypeLit       = &typeOnlyStart BaseType
typeOnlyStart = "?" | "*" | "[*]" | "[]" | arrayPrefix | rangedHead | rangedUnsigned
arrayPrefix   = "[" arrayFraming "]"
```

```encantis
add(1, 2)                     // a function takes its arguments by position
Point(x: 1.0, y: 2.0)         // a constructor takes names too
Point(x:, y:)                 // shorthand: x: x, y: y
p.scale(2.0)                  // a method call: scale(p, 2.0), where p has no member scale
v.items().sort(less)          // calls chain
(4:u32).double()              // a literal with its type written on it is a receiver in parentheses
```

A function's arguments are positional: a name before one parses, and the checker refuses it (`'add' takes positional arguments`). Names are for a constructor's fields.

**Method calls.** `x.f(a)` is a member access followed by a call: no rule of its own. The checker reads it as `f(x, a)` where `x` has no member `f`, so whether it is a method call depends on the type of `x`, not on how it is written.

**Type arguments.** A call of a generic function may pass a type where the parameter is `comptime T: type`:

```encantis
max(u32, a, b)                // u32 is an identifier, read as a type by its position
pick((i32, i32), c, p, q)     // a tuple of identifiers, read as a type by its position
head([]u8, xs)                // []u8 can only be a type: parsed as one
head(*mut Point, xs)
first(Point, ps)              // a bare type name is an expression (as Red is), read as a type by its position
apply((u32) -> u32, f)        // a function type is parsed as a type
pick((name: []u8, at: Point), a, b)   // and a struct type whose fields are not all expressions
```

An argument is parsed as a type when it starts in a way no expression can (`?`, `*`, `[*]`, `[]`, `[N]`, `u8#16`, `u8#n`, `u8#(`), or when it is no expression but is a type, such as a function type or a struct type with a field type like `[]u8`; the type is followed by `,` or `)`. Everything else stays an expression: `u32`, `Point` (a capitalised name is one, since a unit variant is written so), `(i32, i32)`, `(q: i32, r: i32)`, `(at: Point)` (the name `at` given a type, in parentheses), `Point(1, 2)`, `[4]`, `[]`. A capitalised name is read as a type unless it names a variant: `Solid(Red)` and `(Red, Blue)` are values. The checker reads such an expression as a type where the parameter is a type parameter, so a type argument is always written as it would be after a colon. So a struct type with named fields is written in place like any other type argument: `(q: i32, r: i32)` is an expression read as a type, and `(name: []u8, at: Point)` is parsed as a type because it is no expression.

A generic type applied is an expression of the same kind: `first(Vec(u32), vs)` parses as a call inside a call, and is read as a type by its position. Its own arguments follow the same rule, so `first(Vec([]u8), vs)` works too. A call with numbers among its arguments, `Ring(8, u32)`, is read as a type where its callee is a generic type in scope, each number given to a value parameter; `Cell(1, 2)` with `Cell` a struct type stays a value.

**Value arguments.** Where the parameter is `comptime n: u32`, the argument is an expression, a compile-time constant: `sum(8, xs)`, `sum(2 + 2, xs)`, `fill(n * 2, xs, 7)`.

### If

```ebnf
IfExpr     = "if" "let" LetPattern "=" Expr Block ElifBranch* ElseBranch?     -- ifLet
           | "if" Expr Block ElifBranch* ElseBranch?                          -- if
ElifBranch = "elif" "let" LetPattern "=" Expr Block                           -- elifLet
           | "elif" Expr Block                                                -- elif
ElseBranch = "else" Block
LetPattern     = typeIdent "(" LetPatternList ")"   -- constructor
               | typeIdent                          -- variant
               | bindingName                        -- binding: a name, or _ for the test alone
LetPatternList = NonemptyListOf<LetPatternElem, ",">
LetPatternElem = ident ":" bindingName              -- named
               | ident ":"                          -- namedShort
               | bindingName                        -- positional
```

```encantis
if x > 0 {
  return x
} elif x < 0 {
  return -x
}

let sign = if x > 0 { 1 } elif x < 0 { -1 } else { 0 }

if let name = names[i] { print(name) } else { print("none") }
let n = if let p = maybe { p.* } else { 0 }

let area = if let Circle(r) = s { 3 * r * r } elif let Rect(w:, h:) = s { w * h } elif let Empty = s { 0 }
```

Each branch is a block: `if c => r = 1` is a syntax error, as is `else if`. An `elif let` branch binds its name in its own body, as an `if let` does. The pattern of an `if let` or `elif let` is a name, `_`, which binds nothing, or a variant pattern of an enum, `if let Rgb(r, _, b) = c`, each part a name or `_`, all by position or all by field name (reference 6.3). A chain of `if let`s over one enum variable that names every variant needs no `else` (reference 6.3). There is no `match`: an `if` chain takes its place.

---

## Complete Examples

### Hello World

A WASI program, run with `encantis run hello.ents`:

```encantis
import "wasi_snapshot_preview1" "fd_write"
  func fd_write(fd: i32, iovs: [][]u8, written: *mut u32) -> i32

export memory

data written = mut 0:u32

export "_start" func main() {
  fd_write(1, &["Hello, World!\n"], written)
}
```

### Math Functions

```encantis
func clamp(x: i32, lo: i32, hi: i32) -> i32 => if x < lo { lo } elif x > hi { hi } else { x }

func fibonacci(n: u32) -> u32 => if n < 2 { n } else { fibonacci(n - 1) + fibonacci(n - 2) }

func gcd(a: u32, b: u32) -> u32 {
  while b != 0 {
    (a, b) = (b, a % b)
  }
  return a
}
```

### Structs and Tuples

```encantis
type Point = (x: f64, y: f64)
type Polar = (distance: f64, slope: f64)

func to_polar(point: Point) -> Polar {
  let (x:, y:) = point
  let distance = sqrt(x * x + y * y)
  let slope = if x == 0.0 { 0.0 } else { y / x }
  return (distance:, slope:)
}
```

### Arrays and Loops

```encantis
func sum(arr: []i32) -> (total: i32) {
  total = 0
  for value in arr {
    total += value
  }
}

func find_max(arr: []f64) -> (largest: f64) {
  largest = arr[0] ?? 0.0
  for value in arr {
    if value > largest { largest = value }
  }
}
```
