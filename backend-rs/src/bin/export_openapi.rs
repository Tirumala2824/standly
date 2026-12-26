use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let spec = standly_api::openapi::openapi_json();
    let args: Vec<String> = env::args().collect();
    if let Some(out_path) = args.get(1) {
        let path = PathBuf::from(out_path);
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).expect("create output parent directory");
            }
        }
        fs::write(&path, format!("{spec}\n")).expect("write OpenAPI spec");
    } else {
        println!("{spec}");
    }
}
