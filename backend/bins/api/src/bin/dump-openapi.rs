//! Writes the server's generated OpenAPI document (the same one served at `/openapi.json`)
//! as pretty JSON to stdout, without starting a server or needing a database.
//! Used by `contracts/tools` to diff it against `contracts/openapi.yaml`.

use std::io::Write;
use std::process::ExitCode;

use utoipa::OpenApi;

#[allow(clippy::print_stderr)] // No logger in this one-shot tool; stderr is the error channel.
fn main() -> ExitCode {
    let document = match api::openapi::ApiDoc::openapi().to_pretty_json() {
        Ok(json) => json,
        Err(error) => {
            eprintln!("cannot serialize the OpenAPI document: {error}");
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
