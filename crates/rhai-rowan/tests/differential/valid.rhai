do { x += 1; } while x < 10;

do { x += 1; } until x >= 10

let y = do { break 5; } while true;

if 1 !in [1, 2] { }

let a = !index;

let a = !inside && !in_;

let a = x!in y;

let a = #"raw "string" \n"#;

let a = ##"raw "# string"##;

let a = #"multi
line"#;

fn int.foo() { this + 1 } fn float.foo() { this }

fn "Type".foo(x) { this.x = x; }

fn "module::Type".foo() { }

fn #"Type"#.foo() { }

fn `Type`.foo() { }

private fn int.foo(a, b,) { }

fn foo() { } fn foo(a) { } fn int.foo() { } fn "x".foo() { }

foo!();

foo!(1, 2,) + 1

let x = foo!(1).bar;

print!("a");

const X;

let x; let y;

import "a" as b; import "a"; import "a" + "b" as c;

export x; export y as z; export let a = 1; export const B = 2;

exit();

let exit = exit(1);

let a = 1e5 + 1.5E+3 + 1_000.5e-1_0 + 1_0.5_0 + 0XFF + 0O17 + 0B1;

1.foo(); 1.5.foo(); 1..2; 1.0..2.0; 1. + 2;

99999999999999999999

0xFFFFFFFFFFFFFFFF

let a = x[..]; x[1..]; x[..=1]; x[1..=]; foo(.., 1..); [..]; (..);

for i in 0..10 { } for (i, n) in 0..10 { break; continue; }

for c in "string" { }

`a ${let x = 1; x} b ${`nested ${1}`} ``escaped`` \${not_interpolated}`

`${}`

"a""b"

"\x41\u0041\U00000041\t\n\r\\\""

let a = '\''; let b = '"'; let c = '\x41'; let d = '\\';

"ends with backslash \\"

"ends with a quote \""

let f = |x| x += 1;

let f = |x| { x }.call(1);

let f = || { }; let g = | | 1; let h = |a, b,| a + b;

let f = |x| if x { 1 } else { 2 };

let f = |x| return x;

let f = || let x = 1;

let x = a ?? return; let x = a ?? throw "x"; loop { let x = a ?? break; let x = a ?? continue; }

if a { } -1

if a { } [1, 2]

{ 1 } (2)

let a = if b { 1 } else { 2 } + 3;

let a = if b { [1] }[0];

let a = { 1 } + { 2 };

let a = switch b { 1 => 2, _ => 3 } + 1;

let a = while b { break 1; } + 1; let a = loop { break 1; }; let a = for i in x { break i; };

switch x { }

switch x { 1 | 2 | 3 => 1, 4..10 => 2, "a" if x > 1 => { } 'c' => a = 1, () => return, [1, #{a: 1}] => let y = 1, _ => throw }

switch x { 1 => { 1 } 2 => if a { 1 } _ => 3 }

switch x { -1 => 1, +1 => 2, (3) => 3, 1.5 => 4, true => 5, `a` => 6 }

switch x { ..5 => 1, 5.. => 2, -5..=-1 => 3 }

switch x { 5..1 => 1, 7 => 2 }

switch { x } { 1 => 2 }

#{a: 1, "b c": 2, `d`: 3, #"e"#: 4,}.a

#{}

[1, 2, 3,][0]

()

a.b.c = 1; a[0] = 1; a.b[0].c += 1; a?.b = 1; a?[0] = 1; (a) = 1; a::b = 1;

a[foo()].b = 1;

fn foo() { this = 1; this.a = 1; this[0] = 1; }

let f = || this.x;

a.type_of(); a.call(1); a.curry(1); a.is_shared(); type_of(a); Fn("a").call(); is_def_fn("a", 1); is_def_var("a");

(foo)(1)

a::b::c(); a::b::C; global::X

try { } catch { } try { } catch (e) { }

return; 1

return 1

throw

throw #{a: 1};

let x = [1, a ?? return, 2];

fn foo() { return } ;;;

{ ; ; }

let a = -b.c ** -2 ** 3;

let a = !b in c;

a = - - 1;

a << 1 >> 2 & 3 | 4 ^ b && true || false

"a"[0]; [1][0]; 1[0]; #{a: 1}["a"]; [1][0..1]; "a"[x];

const A = 1; let A = 2; A = 3;

const A = 1; { let A = 2; A = 3; }

const A = 1; let f = || A = 2;

const A = 1; A.b = 2; A[0] = 1;

while (true) { } while !a { } while a && b { } if a == b { }

while #{} == a { }

let x = 1 /* comment */ + /* comment */ 2 // comment

a
  .b()
  ?.c
  [0]

if a { } else if b { } else { }

`string`.len()

true.foo; 'c'.foo(); ().foo(); 1.5.foo();

let print_ = 1; let is_ = 2; let _a = 3; let __b1 = 4;

x || |y| a

x || |y| { a; let a=1; }

x || |y| |z| a

x || |y| `${a}`

x || |y| a.call()

x || |y| a = 1

x || |y| { for a in y { b } }

x || |y| { {let a=1;} a }

x || |y| (a)::b

x || |y| { switch y { 1 if a => 2, _ => 3 } }

x || |y| {let z = |w| a; z}

const C=1; x || |y| C

x || |y| y[a]

x || |y| x

x || |y| type_of(a)

x || |y| y.f(a)

x || |y| { let y = a; }

if |x| a {}

!|x|x && y

[1][|x| x]

#{}[|x| x]

"a"[|x| x]

1[|x| x]

[1][|x| a]

a[|x| x]

(|x| x)[1]

for x in |y| y {}

for x in |y| a {}

|x|;

|x|; |y| y

fn f() { |x|; }

switch 1 { 1 => |x|;, _ => 2}

switch 1 { 1 => |x|;}

(|x| ;).a

|x|; .a

|x|;[1]

if a { |x|; }

foo(|| ;)

a + |x|;

|x| |y|;

1..5

1.. 5

1.. ..5

1 .. ..5

..  ..5

(global)

(m::a)

((m)::a)::b

(m)::a.c

(m)
::a

( /*c*/ m)::a

(m)::a::f()

foo((m)::a)

if (m)::a {}

fn f(){(m)::a}

1 + (m) :: a * 2

-(m)::a

(m)::a += 1

switch (m)::a {}

(m::a)()

x || |y| (a)()

x || |y| (a)(1)

x || |y| ((a))::b

x || |y| a?[0]

x || |y| #{b: a}

x || |y| -a

x || |y| a.b

(m)::a = 1

(m)::a::b(1)

((m)::a)::b(1)

|x|; * 1

foo(|x|; * 1)

switch 1 { Fn("a") => 1 }

1..=5

let x = 1..; x

while (|x| a) {}

(m) ::a

(  m  )  ::  a

{ (m)::a }
