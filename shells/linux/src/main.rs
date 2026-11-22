fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    stream_hub_shell::run_with_args(&args)
}
