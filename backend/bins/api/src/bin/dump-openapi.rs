//! Writes the server's generated OpenAPI document (the same one served at `/openapi.json`)
//! as pretty JSON to stdout, without starting a server or needing a database.
//! Used by `contracts/tools` to diff it against `contracts/openapi.yaml`.

use std::io::Write;
use std::process::ExitCode;

/// Stack of the thread that builds the document: the unoptimized router builder (one frame per
/// registered route) outgrows the 1 MB main-thread stack of Windows (T-0126).
const BUILD_STACK: usize = 64 * 1024 * 1024;

#[allow(clippy::print_stderr)] // No logger in this one-shot tool; stderr is the error channel.
fn main() -> ExitCode {
    let built = std::thread::Builder::new()
        .stack_size(BUILD_STACK)
        .spawn(|| api::openapi::document().to_pretty_json())
        .map(std::thread::JoinHandle::join);
    let document = match built {
        Ok(Ok(Ok(json))) => json,
        Ok(Ok(Err(error))) => {
            eprintln!("cannot serialize the OpenAPI document: {error}");
            return ExitCode::FAILURE;
        }
        _ => {
            eprintln!("cannot build the OpenAPI document");
            return ExitCode::FAILURE;
        }
    };
    let mut stdout = std::io::stdout().lock();
    match stdout
        .write_all(document.as_bytes())
        .and_then(|()| stdout.write_all(b"\n"))
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("cannot write the OpenAPI document: {error}");
            ExitCode::FAILURE
        }
    }
}
