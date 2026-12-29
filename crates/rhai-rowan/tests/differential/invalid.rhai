do { } while { true }

do { } while a = b;

do { }

do { } while a print(a)

do { } while 1

x !in

1 !index

#"a"##

fn int foo() { }

fn .foo() { }

fn int.() { }

fn "Type"() { }

fn `a${b}`.foo() { }

fn int.foo() { } fn "i64".foo() { }

fn foo(a) { } fn foo(b) { }

fn foo(a, a) { }

fn foo { }

fn foo()

fn print() { }

fn default() { }

fn this.foo() { }

private let a = 1;

{ fn foo() { } }

if a { export let b = 1; }

fn foo() { fn bar() { } }

foo!;

foo! + 1

a.foo!()

a::foo!()

a.b::c

a.1

a."b"

a.

a.(b)

a.let

a.print()

a.eval()

a.default

a.this

a.call

let print = 1;

let this = 1;

let default = 1;

let let = 1;

let is = 1;

let shared = 1;

let 1 = 1;

let _ = 1;

let __ = 1;

let _1 = 1;

print

call

this

this.x = 1;

foo(this)

foo()()

(a.b)()

"a"(1)

this(1)

fn foo() { this() }

let x = 1 let y = 2;

let x = { 1 } let y = 2;

let f = || { } let y = 2;

a b

a = b = c

let a = b = c;

foo(a = 1)

(a = 1)

[a = 1]

if a = 1 { }

let x = let y = 1;

let x = return;

foo(let x = 1)

1 + return 1

(return)

import "a" as;

export 1;

export print;

let f = |1| 1;

let f = |a a| 1;

let f = |a, a| 1;

let f = |x| { fn foo() { } };

1 +

1 + * 2

* 2

( )

(1, 2)

(1

[1, 2

[1 2]

foo(1 2)

foo(,)

a[]

a[1, 2]

a[1

#{a 1}

#{a: 1 b: 2}

#{a: 1, a: 2}

#{a: 1, "a": 2}

#{1: 2}

#{let: 1}

#{default: 1}

#{print: 1}

#{`a${b}`: 1}

#{a: 1

{ 1

1 }

if a

if { a } { }

if 1 { }

if "a" { }

if a { } else

if a { } else 1

while () { }

while 'a' { }

while { a } { }

for in a { }

for i a { }

for i in { a } { }

for (a, a) in b { }

for (a) in b { }

for (a, b,) in c { }

for (a, b, c) in d { }

for i in 1 { }

for i in true { }

for i in #{} { }

loop

break;

continue

if a { break; }

loop { let f = || break; }

loop { fn foo() { } }

fn foo() { continue; }

while { break; true } { }

switch x { 1 => }

switch x { 1 => 2 3 => 4 }

switch x { 1, 2 => 3 }

switch x { a => 1 }

switch x { 1 + 1 => 1 }

switch x { _ => 1, 1 => 2 }

switch x { _ if a => 1 }

switch x { _ => 1, _ => 2 }

switch x { 1..5 => 1, 7 => 2 }

switch x { 1..a => 1 }

switch x { "${a}" => 1, `${a}` => 2 }

switch x { 1 if { a } => 1 }

switch x { 1 if 2 => 1 }

switch x 1

switch x { 1 => 2

try { }

try { } catch () { }

try { } catch (a, b) { }

try { } catch (a,) { }

try { } catch (print) { }

const A = 1; A = 2;

const A = 1; { A += 2; }

const A = 1; if a { let A = 2; } A = 1;

1 = 2

"a" = 2

foo() = 1

foo().a = 1

a.foo() = 1

a[0].foo().b = 1

a + b = 1

a && b = 1

-a = 1

[a] = 1

1 && true

"a" || b

#{a: 1}[1]

[1]["a"]

"a"["a"]

[1][1.0]

[1][()]

"\q"

"\x4"

"\xZZ"

"\U00110000"

''

'ab'

'''

'\q'

0x

0b2

0xFFFFFFFFFFFFFFFFF

1e

1e+

1_e

1.a.

a <- b

a<-1

a++

a++b

a--b

a === b

a !== b

a := b

a |> b

a <| b

a -> b

a :; b

a::<b>()

a ~ b

@a

$a

#a

# { }

a?

a ? b : c

a...b

(* comment *)

public fn foo() { }

goto a;

async foo()

else { }

catch { }

=> 1

, 1

)

]

:

a:b

a::1

a::

a::print()

print::a

case

in a

as a

let a = ~1;

let a = \1;

1.true

1.let()

x || |y| y.a

x || |y| f(y)

x || |y| m::a

x || |y| { let a=1; a }

x || |y| |z| y

fn f(){ x || || this }

x || |y| `${y}`

x || |y| #{a: y}

x || |y| f!(y)

x || |y| a()

x || |y| Fn("a")

x || |y| { for a in y { a } }

x || |y| { try {} catch(a) { a } }

x || |y| { import "q" as a; a::b }

x || |y| global::a

x || |y| {let z = |w| w; z}

x || |y| is_def_var("a")

x || |y| y?.a

x || |y| {export y as a}

switch 1 { |x| a => 1 }

switch 1 { |x| x => 1 }

switch 1 { [|x| x] => 1 }

switch 1 { [|x| a] => 1 }

switch 1 { |x|; => 1 }

let a = |x| ; b

|x| ; b

{ |x|; b }

|x|; ()

|x|;(1)

let f = |x|
; f

a = |x|; b

foo(|| ; + 1)

!|x|; + 1

-|x|; + 1

a + |x|; + 1

a + |x|; b

|x| |y|; + 1

foo(|x| |y|; + 1)

1._

1..

1...x

1.._

0x1....

1_....2

1.......2

[1....]

1....

a[1....2]

(m)::

(m).a::b

(let)::b

(m;)::b

(m,n)::b

()::b

(`a`)::b

(|x| m)::b

x.(m)::b

x.y::b

(m)::print()

(m)::a {}

(m)::1

(m)::a!

(-m)::a

(m())::a

(m)?::a

export (m)::a

(m)[0]::a

(m)::(a)

(m)::(a)::b

m::(a)::b

(m)::a()()

x || |y| (a::c)::b

x || |y| a!()

x || |y| y[0].a

x || |y| {fn q(){a}}

|x|; - 1

foo(|x|; - 1)

|x|; /*c*/ + 1

switch 1 { (|x| x) => 1 }

1...

1. ...

[1...]

a....5

1..=

1...foo()

!in

1 !in 1....2

while (|x| x) {}

do {} while |x| x

switch 1 {1 if |x| x => 1}

|a| {1} || 2

|a| if a {1} else {2} && b

|a| if a {1} else {2} && c || |z| z

(m)::this

(m)::in

fn f(){ x || |y| this.a }
