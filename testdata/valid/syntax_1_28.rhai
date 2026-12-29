// Syntax that was added or was not supported before Rhai 1.28.
let x = 0;

do { x += 1; } while x < 10;

do   { x -= 1; }   until x   ==   0;

if x !in [1,2,3] { print(#"raw "string" \n"#); }

let raw = ##"with "# in it"##;
let multi_line = #"first
second"#;

fn int.double() { this*2 }
fn "Custom::Type".update(value) { this.value=value; }
private fn helper() {}

helper!();
let result = foo!(1,2) + 1;

const NOTHING;
export x;
export raw as text;

let first = text[..3];
let rest = text[3..];
let middle = text[1..=2];

let add = |a| x += a;
let value = maybe ?? return;

switch x {
  1|2|3 => { x = 1 }
  4..10 => x = 2,
  "a" if x > 1 => (),
  _ => throw "error"
}
