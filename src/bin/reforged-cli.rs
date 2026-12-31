use serde_json::json;
fn main() {
    let mut args = std::env::args().skip(1);
    let op = args.next().unwrap_or_default();
    if op == "--version" {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let result = reforged::Store::open().and_then(|db| db.call(&op, &args.collect::<Vec<_>>()));
    match result {
        Ok(v) => println!("{}", json!({"api":1,"result":v})),
        Err(e) => {
            eprintln!("{}", json!({"api":1,"error":e.to_string()}));
            std::process::exit(1)
        }
    }
}
