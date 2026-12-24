#![forbid(unsafe_code)]
fn main() -> anyhow::Result<()> {
    lastseen::run_eval(std::env::args_os().skip(1))
}
