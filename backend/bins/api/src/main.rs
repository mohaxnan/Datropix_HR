//! API server entry point: config → logging → bind → serve until a shutdown signal.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use api::config::{ApiConfig, KekSetting};
use api::server::{ShutdownOutcome, serve};
use runtime::config::{AppEnv, ProcessEnv};

const DATABASE_CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

#[tokio::main]
async fn main() -> ExitCode {
    let config = match ApiConfig::from_env(&ProcessEnv) {
        Ok(config) => config,
        Err(error) => return fail_before_logging(&error),
    };
    if let Err(error) = runtime::telemetry::init(&config.runtime.log_level) {
        return fail_before_logging(&error);
    }

    let listener = match tokio::net::TcpListener::bind(config.bind_addr).await {
        Ok(listener) => listener,
        Err(error) => {
            tracing::error!(%error, bind_addr = %config.bind_addr, "cannot bind the API address");
            return ExitCode::FAILURE;
        }
    };
    tracing::info!(
        bind_addr = %config.bind_addr,
        app_env = config.runtime.app_env.as_str(),
        version = api::build_info::APP_VERSION,
        "api listening"
    );

    // Lazy: the api starts even while the database is down; `/health` reports it (503).
    let database = db::Database::connect_lazy(&config.database);
    // The group uses that live in modules people cannot call (T-0248: leave type audiences).
    people::groups::uses::register(Arc::new(leave::audience::LeaveTypeGroupUses));
    people::groups::uses::register(Arc::new(attendance::policies::manage::TimePolicyGroupUses));
    people::groups::uses::register(Arc::new(discipline::audience::RuleGroupUses));
    let identity = match config.identity.clone() {
        Some(identity_config) => {
            let clock: Arc<dyn kernel::Clock> = Arc::new(kernel::SystemClock);
            match identity::Identity::new(identity_config, database.clone(), clock) {
                Ok(identity) => Some(Arc::new(identity)),
                Err(error) => {
                    tracing::error!(%error, "cannot build the Keycloak client");
                    return ExitCode::FAILURE;
                }
            }
        }
        None => {
            if !matches!(config.runtime.app_env, AppEnv::Local | AppEnv::Test) {
                tracing::warn!("sign-in is not configured (OIDC_*): nobody can sign in");
            }
            None
        }
    };
    let keyring = match &config.kek {
        Some(KekSetting::Local { key_file }) => match secrets::LocalKek::from_key_file(key_file) {
            Ok(kek) => Some(Arc::new(secrets::Keyring::new(Arc::new(kek)))),
            Err(error) => {
                tracing::error!(%error, "cannot load the local key-encryption key");
                return ExitCode::FAILURE;
            }
        },
        Some(KekSetting::AwsKms { .. }) => {
            tracing::warn!(
                "SECRETS_KEK=aws-kms is not built into this binary yet: field encryption is off"
            );
            None
        }
        None => {
            tracing::warn!(
                "field encryption is not configured (SECRETS_KEK): identity numbers cannot be read or written"
            );
            None
        }
    };
    let backend = match files_backend(&config.files, keyring.as_ref()) {
        Ok(backend) => backend,
        Err(error) => {
            tracing::error!(%error, "cannot build the file storage client");
            return ExitCode::FAILURE;
        }
    };
    let files = files::Files::new(database.clone(), api::file_owners(&database), backend);
    let router = api::build_app_with_files(
        database.clone(),
        identity,
        api::throttle::SignInThrottle::new(config.trusted_proxy_hops),
        keyring,
        files,
    )
    // Notice e-mails (T-0173): the E9 policy of the e-mail settings endpoint. Without this layer (tests) the
    // endpoint is strict.
    .layer(axum::Extension(config.mail_policy));
    let result = serve(
        listener,
        router,
        runtime::shutdown::shutdown_signal(),
        config.runtime.shutdown_timeout,
    )
    .await;
    // Bounded: never let a stuck connection keep the process alive after the grace period.
    if tokio::time::timeout(DATABASE_CLOSE_TIMEOUT, database.close())
        .await
        .is_err()
    {
        tracing::warn!("database pool did not close in time");
    }
    match result {
        Ok(ShutdownOutcome::Graceful) => {
            tracing::info!("api stopped");
            ExitCode::SUCCESS
        }
        Ok(ShutdownOutcome::TimedOut) => ExitCode::FAILURE,
        Err(error) => {
            tracing::error!(%error, "api server failed");
            ExitCode::FAILURE
        }
    }
}

/// What files need to work, or `None` with the reason in the log: the api runs without files.
fn files_backend(
    config: &files::FilesConfig,
    keyring: Option<&Arc<secrets::Keyring>>,
) -> Result<Option<files::Backend>, files::SettingError> {
    match (config.ready(), keyring) {
        (Some(ready), Some(keyring)) => Ok(Some(files::Backend {
            storage: files::Storage::s3(&ready.storage)?,
            keyring: keyring.clone(),
        })),
        _ => {
            tracing::warn!(
                storage = config.storage.is_some(),
                scanner = config.scanner.is_some(),
                encryption = keyring.is_some(),
                "uploaded files are off (FILES_S3_*, FILES_SCANNER and SECRETS_KEK are all needed)"
            );
            Ok(None)
        }
    }
}

/// The logger is not running yet, so the only place to report is stderr.
#[allow(clippy::print_stderr)]
fn fail_before_logging(error: &dyn std::error::Error) -> ExitCode {
    eprintln!("api failed to start: {error}");
    ExitCode::FAILURE
}
