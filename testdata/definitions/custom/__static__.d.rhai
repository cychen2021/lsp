module static;

op #(int, int) -> int;

fn closure(_: Plain>>, _: Some Type-Name?) -> Renamed);

fn get default(_: Plain) -> Renamed>;

op over(int, int) -> int;

fn reserved(_: Plain)>) -> Plain; 2];

fn set default(_: Plain, _: Renamed>) -> ;

module sub {
const NESTED: bool;

fn nested() -> ();}

const CONSTANT: int;

const TEXT: string;

op +(Plain, Renamed) -> bool;

/// Block docs. 
fn bar(this: Plain, f: Fn) -> Result<int, Box<EvalAltResult>>;

/// Block docs. 
fn baz(this: Plain, f: Fn) -> Result<int, Box<EvalAltResult>>;

/// Docs with `code`.
///
/// ```rhai
/// let x = foo(1);
/// ```
fn foo(x: int) -> int;

fn get prop(this: Plain) -> int;

fn index$get$(this: Plain, index: int) -> int;

fn index$set$(this: Plain, index: int, value: int) -> ();

fn ranges(a: Range<int >, b: RangeInclusive<int >) -> RangeInclusive<int >;

fn rust_types(a: Vec<Generic<Plain>>, b: HashMap<String, Vec<u8>>, c: Option<(int, Plain) >, d: [u8; 4], e: Arc<Mutex<BTreeMap<String, Generic<[Plain; 2]>>>>, f: string, g: fn(int, &Plain) -> Option<int >, h: Arc<dyn Fn(String) -> bool + Send + Sync >, i: ()) -> Result<HashMap<String, Generic<Plain>>, Box<EvalAltResult>>;

fn set prop(this: Plain, value: int) -> ();

op ~~>(Plain, Renamed) -> bool;