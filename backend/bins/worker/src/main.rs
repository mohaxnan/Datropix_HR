//! Background worker: runs the Postgres job queue (ADR-0010) through the `jobs` crate until a
//! shutdown signal, then lets running jobs finish within `SHUTDOWN_TIMEOUT_SECONDS`.

mod config;

use std::process::ExitCode;
use std::sync::Arc;

use config::WorkerProcessConfig;
use jobs::{JobKind, JobOptions, JobsError, Registry, Retry, Worker, WorkerConfig};
use runtime::config::ProcessEnv;
use uuid::Uuid;

#[tokio::main]
async fn main() -> ExitCode {
    let config = match WorkerProcessConfig::from_env(&ProcessEnv) {
        Ok(config) => config,
        Err(error) => return fail_before_logging(&error),
    };
    if let Err(error) = runtime::telemetry::init(&config.runtime.log_level) {
        return fail_before_logging(&error);
    }

    // Connections open on first use: the worker starts (and logs) even while the database is
    // still coming up; claims fail and are retried every poll interval until it is reachable.
    let database = db::Database::connect_lazy(&config.database);
    // The group uses that live in modules people cannot call (T-0248: leave type audiences).
    people::groups::uses::register(Arc::new(leave::audience::LeaveTypeGroupUses));
    people::groups::uses::register(Arc::new(attendance::policies::manage::TimePolicyGroupUses));
    people::groups::uses::register(Arc::new(discipline::audience::RuleGroupUses));
    let mut worker_config = WorkerConfig::new(format!("worker-{}", Uuid::now_v7()));
    worker_config.shutdown_grace = config.runtime.shutdown_timeout;
    let files = match files_handlers(&config) {
        Ok(files) => files,
        Err(error) => {
            tracing::error!(%error, "worker failed to start: uploaded files");
            return ExitCode::FAILURE;
        }
    };
    let mail = match mail_handler(&config) {
        Ok(mail) => mail,
        Err(error) => {
            tracing::error!(%error, "worker failed to start: notice e-mails");
            return ExitCode::FAILURE;
        }
    };
    let worker = match registry(&database, &config.web_origin, files, mail)
        .and_then(|registry| Worker::new(database.clone(), registry, worker_config.clone()))
    {
        Ok(worker) => worker,
        Err(error) => {
            tracing::error!(error = %error, "worker failed to start");
            return ExitCode::FAILURE;
        }
    };

    tracing::info!(
        app_env = config.runtime.app_env.as_str(),
        version = env!("CARGO_PKG_VERSION"),
        worker_id = %worker_config.worker_id,
        "worker started"
    );
    worker.run(runtime::shutdown::shutdown_signal()).await;
    database.close().await;
    tracing::info!("worker stopped");
    ExitCode::SUCCESS
}

/// Storage, scanner and key of the file jobs, or `None` with the reason in the log.
fn files_handlers(
    config: &WorkerProcessConfig,
) -> Result<Option<files::jobs::ScanHandler>, Box<dyn std::error::Error>> {
    let (Some(ready), Some(key_file)) = (config.files.ready(), &config.local_kek_file) else {
        tracing::warn!(
            storage = config.files.storage.is_some(),
            scanner = config.files.scanner.is_some(),
            encryption = config.local_kek_file.is_some(),
            "file jobs are off (FILES_S3_*, FILES_SCANNER and SECRETS_KEK are all needed)"
        );
        return Ok(None);
    };
    let kek = secrets::LocalKek::from_key_file(key_file)?;
    Ok(Some(files::jobs::ScanHandler {
        backend: files::Backend {
            storage: files::Storage::s3(&ready.storage)?,
            keyring: Arc::new(secrets::Keyring::new(Arc::new(kek))),
        },
        scanner: ready.scanner.build(),
    }))
}

/// The notice e-mail sender (T-0173): the real SMTP client, the E9 policy, and the key that opens the stored
/// SMTP password (none without `SECRETS_KEK=local`: a server with a password then cannot be used).
fn mail_handler(
    config: &WorkerProcessConfig,
) -> Result<alerts::email::deliver::DeliverHandler, Box<dyn std::error::Error>> {
    let keyring = match &config.local_kek_file {
        Some(key_file) => Some(Arc::new(secrets::Keyring::new(Arc::new(
            secrets::LocalKek::from_key_file(key_file)?,
        )))),
        None => None,
    };
    Ok(alerts::email::deliver::DeliverHandler {
        keyring,
        transport: Arc::new(alerts::email::smtp::LettreTransport),
        policy: config.mail_policy,
        web_origin: config.web_origin.clone(),
    })
}

/// The composition root: every module registers its job handlers, external writes, event
/// subscriptions and system tasks here (architecture/module-boundaries.md: bins wire, crates own
/// the logic). Built-in kinds (outbox dispatch, external read-back) need no registration.
fn registry(
    database: &db::Database,
    web_origin: &str,
    files: Option<files::jobs::ScanHandler>,
    mail: alerts::email::deliver::DeliverHandler,
) -> Result<Registry, JobsError> {
    let mut registry = Registry::new();
    // The payslip files of a run (T-0244 S4) are kept with the same storage and key as uploaded files.
    let files_backend = files.as_ref().map(|scan| scan.backend.clone());
    // Notice e-mails (T-0173): every mail is sent by one job per outbox row, once (an external write; a retry
    // allowed by D1 / ADR-0010 is a new job with its own time), and the per-minute collector of each company
    // groups new notices into one mail per person (idempotent).
    registry.register_job(
        alerts::email::outbox::DELIVER_JOB,
        mail,
        JobOptions::default(),
    )?;
    registry.register_job(
        alerts::email::outbox::COLLECT_JOB,
        alerts::email::collect::CollectHandler,
        JobOptions::default(),
    )?;
    // The daily and weekly digest (T-0173 S3): one mail per DAILY / WEEKLY member and period, idempotent.
    registry.register_job(
        alerts::email::outbox::DIGEST_JOB,
        alerts::email::digest::DigestHandler,
        JobOptions::default(),
    )?;
    // Uploaded files (T-0111): check a quarantined file, delete bytes that may go. Not set up =
    // no handler: the jobs wait in the queue until a worker has the settings.
    if let Some(scan) = files {
        let sweep = files::jobs::SweepHandler {
            storage: scan.backend.storage.clone(),
        };
        registry.register_job(files::SCAN_JOB, scan, JobOptions::default())?;
        registry.register_job(files::SWEEP_JOB, sweep, JobOptions::default())?;
    }
    // Approvals (T-0113): step timeouts. A subject is an employee (people directory, T-0118); a
    // subject that is not an employee is still read as a membership.
    let approvals = approvals::Approvals::new(
        database.clone(),
        Arc::new(people::directory::PeopleDirectory),
        Arc::new(kernel::SystemClock),
    );
    registry.register_job(
        approvals::STEP_TIMEOUT,
        approvals::timeout::StepTimeoutHandler::new(approvals.clone()),
        JobOptions::default(),
    )?;
    // What the path of an approved request does then: notices and e-mails (T-0236).
    registry.register_job(
        approvals::after_actions::AFTER_ACTIONS,
        approvals::after_actions::AfterActionsHandler::new(approvals),
        JobOptions::default(),
    )?;
    // The decision job of every module with built-in request kinds; each is subscribed below, from the
    // kinds' descriptors (`approvals::kinds`, T-0234).
    // Leave (T-0118): every approvals decision is applied to its leave request (idempotent job).
    registry.register_job(
        leave::decision::DECISION_JOB,
        leave::decision::DecisionHandler {
            payroll_locks: Arc::new(payroll::time_locks::LockedMonths),
        },
        JobOptions::default(),
    )?;
    // The requests to change an approved leave (T-0153), applied with payroll's locked months; and every hour the first
    // punch after a leave, which sends the confirmation of the return for a company that asks for it.
    registry.register_job(
        leave::change_decision::DECISION_JOB,
        leave::change_decision::ChangeDecisionHandler {
            leave: leave::Leave::new(database.clone(), Arc::new(kernel::SystemClock))
                .with_pay_runs(Arc::new(payroll::time_locks::LockedMonths))
                .with_settlements(Arc::new(eos::leavers::KnownLeavers)),
        },
        JobOptions::default(),
    )?;
    registry.register_job(
        leave::returns::FIRST_PUNCH_JOB,
        leave::returns::FirstPunchHandler {
            leave: leave::Leave::new(database.clone(), Arc::new(kernel::SystemClock))
                .with_pay_runs(Arc::new(payroll::time_locks::LockedMonths))
                .with_settlements(Arc::new(eos::leavers::KnownLeavers)),
            access: Arc::new(access::RoleAccess),
        },
        JobOptions::default(),
    )?;
    // Attendance (T-0120): every approvals decision is applied to its correction (idempotent job); on a
    // confirmed day it becomes a difference, judged with leave and holidays (T-0149).
    let calendar: Arc<dyn attendance::AbsenceCalendar> = Arc::new(leave::calendar::LeaveCalendar);
    // A decision about a monthly sheet sent for review (T-0244 S6) confirms it or opens it again; the pay run of
    // the month says whether it may still be opened.
    registry.register_job(
        attendance::decision::DECISION_JOB,
        attendance::sheet::ReviewDecisionHandler {
            decisions: attendance::decision::DecisionHandler {
                calendar: calendar.clone(),
            },
            payroll_locks: Arc::new(payroll::time_locks::LockedMonths),
        },
        JobOptions::default(),
    )?;
    // The monthly sheets (T-0149): days after a closing day, and "your month has open days".
    registry.register_job(
        attendance::sheet::MONTH_END_JOB,
        attendance::sheet::MonthEndHandler {
            calendar,
            clock: Arc::new(kernel::SystemClock),
            payroll_locks: Arc::new(payroll::time_locks::LockedMonths),
        },
        JobOptions::default(),
    )?;
    // Payroll (T-0121): every approvals decision is applied to its payroll run (idempotent job); it
    // also hears a returned run.
    registry.register_job(
        payroll::decision::DECISION_JOB,
        payroll::decision::DecisionHandler,
        JobOptions::default(),
    )?;
    // Payroll run actions asked with an Idempotency-Key (T-0244 S4): calculate, send, lock, run as the member who
    // asked (his rights checked again here). PAYROLL_BUSY and server errors are tried again (the job's own limit).
    let run_actions = payroll::run_operations::RunActionHandler {
        module: payroll::Payroll::new(
            database.clone(),
            Arc::new(kernel::SystemClock),
            Arc::new(leave::calendar::LeaveCalendar),
            None,
        )
        .with_leavers(Arc::new(eos::leavers::KnownLeavers)),
        access: Arc::new(access::RoleAccess),
    };
    let run_action_options = JobOptions {
        backoff: jobs::Backoff {
            base: std::time::Duration::from_secs(10),
            max: std::time::Duration::from_secs(120),
        },
        timeout: std::time::Duration::from_secs(15 * 60),
    };
    for action in payroll::run_operations::RunAction::ALL {
        registry.register_job(action.kind(), run_actions.clone(), run_action_options)?;
    }
    // The payslip PDFs of a whole run (T-0244 S4): one file per employee, as the member who asked; without the file
    // settings every such operation fails 503. Their removal after payroll::payslip_files::KEPT_DAYS days.
    registry.register_job(
        payroll::payslip_files::PAYSLIP_FILES_JOB,
        payroll::payslip_files::PayslipFilesHandler {
            module: run_actions.module.clone(),
            access: Arc::new(access::RoleAccess),
            files: files_backend,
        },
        JobOptions {
            timeout: std::time::Duration::from_secs(30 * 60),
            ..run_action_options
        },
    )?;
    registry.register_job(
        payroll::payslip_files::EXPIRE_JOB,
        payroll::payslip_files::ExpireHandler,
        JobOptions::default(),
    )?;
    // The notice of a payslip on the day its pay group shares it (T-0280 S1).
    registry.register_job(
        payroll::pay_group_settings::SHARE_JOB,
        payroll::pay_group_settings::ShareHandler,
        JobOptions::default(),
    )?;
    // The refused rows of the last file of entries, 30 days after it was saved (T-0280 S5).
    registry.register_job(
        payroll::entry_file_record::EXPIRE_JOB,
        payroll::entry_file_record::ExpireHandler,
        JobOptions::default(),
    )?;
    // Loans (T-0122): approved → ACTIVE, rejected / cancelled → closed with the schedule cancelled.
    // An approved loan change (T-0154) is applied with payroll's locked months (T-0163).
    registry.register_job(
        loans::decision::DECISION_JOB,
        loans::decision::DecisionHandler::new(Arc::new(payroll::time_locks::LockedMonths)),
        JobOptions::default(),
    )?;
    // End of service (T-0122): the approval is the human confirmation (loans settled with it).
    registry.register_job(
        eos::decision::DECISION_JOB,
        eos::decision::DecisionHandler {
            module: eos::Eos::new(database.clone(), Arc::new(kernel::SystemClock)),
        },
        JobOptions::default(),
    )?;
    // The company wants an attendance sheet for every final settlement: those of the drafts that exist are asked for (T-0326).
    registry.register_job(
        eos::settlement_sheet_job::ASK_JOB,
        eos::settlement_sheet_job::AskHandler {
            module: eos::Eos::new(database.clone(), Arc::new(kernel::SystemClock)),
        },
        JobOptions::default(),
    )?;
    // Custody requests (T-0154): approved → waits for the hand-over (the custody officers are told);
    // rejected / cancelled → closed.
    registry.register_job(
        custody::decision::DECISION_JOB,
        custody::decision::DecisionHandler,
        JobOptions::default(),
    )?;
    // HR letters (T-0123): approved → the PDF is rendered and stored (ISSUED); rejected /
    // cancelled → closed. The QR code points at `<WEB_ORIGIN>/verify/<code>`.
    registry.register_job(
        letters::decision::DECISION_JOB,
        letters::decision::DecisionHandler {
            web_origin: web_origin.to_owned(),
        },
        JobOptions::default(),
    )?;
    // Discipline (T-0124): approved → the penalty stands (money penalties go to payroll);
    // rejected / cancelled → closed. An approved report becomes a violation (T-0299).
    registry.register_job(
        discipline::decision::DECISION_JOB,
        discipline::decision::DecisionHandler::new(
            discipline::Discipline::new(database.clone(), Arc::new(kernel::SystemClock))
                .with_penalty_wage(Arc::new(payroll::full_month::PenaltyWages)),
            Arc::new(access::RoleAccess),
        ),
        JobOptions::default(),
    )?;
    // Resignation requests (T-0257): approved → one exit case is opened and tied to the request;
    // rejected / cancelled → closed.
    registry.register_job(
        eos::resignation_decision::DECISION_JOB,
        eos::resignation_decision::DecisionHandler,
        JobOptions::default(),
    )?;
    // Every request kind's decisions go to its module's job, in the order of the kinds. A kind whose
    // job is not registered above stops the worker here (`subscribe` refuses an unknown job).
    for decision in approvals::kinds::decision_jobs() {
        let job = JobKind::parse(decision.job)?;
        for event in decision.events() {
            registry.subscribe(event, job.clone(), Retry::UpTo(10))?;
        }
    }
    // Today board (T-0119): the daily alert run of each company (schedule `today.alerts.daily`).
    registry.register_job(
        today::generate::GENERATE_JOB,
        today::generate::GenerateHandler::new(Arc::new(kernel::SystemClock))
            .with_decide_guard(Arc::new(eos::settlement_makers::MakersGuard)),
        JobOptions::default(),
    )?;
    // Tasks (T-0148): the rule engine + proof matcher on approvals decisions and record state
    // changes (idempotent), and the hourly per-company job (series, reminders, overdue, escalation).
    registry.register_job(
        tasks::engine::APPLY_JOB,
        tasks::engine::ApplyHandler::new(Arc::new(kernel::SystemClock)),
        JobOptions::default(),
    )?;
    for event in [
        approvals::REQUEST_APPROVED,
        approvals::REQUEST_REJECTED,
        approvals::REQUEST_CANCELLED,
        tasks::engine::RECORD_STATE_CHANGED,
        // T-0199: a closed task opens what comes after it.
        tasks::engine::TASK_CLOSED,
    ] {
        registry.subscribe(event, tasks::engine::APPLY_JOB, Retry::UpTo(10))?;
    }
    registry.subscribe(
        approvals::REQUEST_APPROVED,
        approvals::after_actions::AFTER_ACTIONS,
        Retry::UpTo(10),
    )?;
    registry.register_job(
        tasks::daily::DAILY_JOB,
        tasks::daily::DailyHandler::new(Arc::new(kernel::SystemClock)),
        JobOptions::default(),
    )?;
    // Employee file (T-0200): waiting changes of unit, position, manager or work location, applied on
    // their day (hourly per company, idempotent). A move to a location in another time zone tells the
    // confirmed attendance sheets (T-0249 S2, q709-3).
    registry.register_job(
        people::employment_changes::APPLY_JOB,
        people::employment_changes::ApplyHandler {
            follows: Arc::new(attendance::sheet::SheetDates {
                calendar: Arc::new(leave::calendar::LeaveCalendar),
                payroll_locks: Arc::new(payroll::time_locks::LockedMonths),
            }),
        },
        JobOptions::default(),
    )?;
    // Half-entered people (T-0210): deleted 30 days after the last save (daily per company, idempotent).
    registry.register_job(
        people::drafts::CLEAN_JOB,
        people::drafts::CleanHandler,
        JobOptions::default(),
    )?;
    // Kept punch positions (T-0242 S4): deleted after `purge_after` unless held (daily per company, idempotent), as
    // app_worker, every deleted id to the deletion ledger. The ledger bucket (ADR-0013 A1.8) is not built yet: until it
    // is, the entries go to the log.
    registry.register_job(
        attendance::retention::PURGE_JOB,
        attendance::retention::PurgeHandler {
            clock: Arc::new(kernel::SystemClock),
            cases: Arc::new(discipline::open_cases::DisciplineOpenCases),
            ledger: Arc::new(privacy::ledger::LogLedger),
        },
        JobOptions::default(),
    )?;
    // Punch reminders (T-0265): what fell due in the last minutes, to the employees who check in themselves
    // (every minute per company while a reminder is on, idempotent).
    registry.register_job(
        attendance::punch_reminders::REMIND_JOB,
        attendance::punch_reminders::RemindHandler {
            calendar: Arc::new(leave::calendar::LeaveCalendar),
            clock: Arc::new(kernel::SystemClock),
        },
        JobOptions::default(),
    )?;
    // Leave year ends (T-0252 S3): one line per ACCRUAL balance and passed year end, what was carried and what lapsed
    // (daily per company, idempotent).
    registry.register_job(
        leave::years::YEAR_END_JOB,
        leave::years::YearEndHandler {
            clock: Arc::new(kernel::SystemClock),
        },
        JobOptions::default(),
    )?;
    Ok(registry)
}

/// The logger is not running yet, so the only place to report is stderr.
#[allow(clippy::print_stderr)]
fn fail_before_logging(error: &dyn std::error::Error) -> ExitCode {
    eprintln!("worker failed to start: {error}");
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use approvals::config::BuiltinType;

    use super::*;

    /// The worker's registry without a database (the pool connects on first use, never here) and
    /// without file jobs.
    fn wired() -> Registry {
        let config = db::DbConfig::new("postgres://worker@localhost:5432/none").unwrap();
        registry(
            &db::Database::connect_lazy(&config),
            "https://hr.example",
            None,
            alerts::email::deliver::DeliverHandler {
                keyring: None,
                transport: Arc::new(alerts::email::smtp::LettreTransport),
                policy: alerts::email::MailPolicy::default(),
                web_origin: "https://hr.example".to_owned(),
            },
        )
        .unwrap()
    }

    /// T-0234: every request kind's descriptor is the one its module wires: the type code and module
    /// its `BuiltinType` stores, and the decision job its handler is registered under.
    #[tokio::test]
    async fn every_kind_is_the_one_its_module_wires() {
        let wired_kinds: [(BuiltinType, JobKind); 18] = [
            (leave::approval_type(), leave::decision::DECISION_JOB),
            (
                leave::changes::approval_type(),
                leave::change_decision::DECISION_JOB,
            ),
            (
                attendance::approval_type(),
                attendance::decision::DECISION_JOB,
            ),
            (
                attendance::short_absence::approval_type(),
                attendance::decision::DECISION_JOB,
            ),
            (
                attendance::overtime_request::approval_type(),
                attendance::decision::DECISION_JOB,
            ),
            (
                attendance::devices::binding_type(),
                attendance::decision::DECISION_JOB,
            ),
            (
                attendance::sheet::review_type(),
                attendance::decision::DECISION_JOB,
            ),
            (payroll::approval_type(), payroll::decision::DECISION_JOB),
            (
                payroll::trips::approval_type(),
                payroll::decision::DECISION_JOB,
            ),
            (
                payroll::tickets::approval_type(),
                payroll::decision::DECISION_JOB,
            ),
            (loans::approval_type(), loans::decision::DECISION_JOB),
            (loans::change_approval_type(), loans::decision::DECISION_JOB),
            (eos::approval_type(), eos::decision::DECISION_JOB),
            (custody::approval_type(), custody::decision::DECISION_JOB),
            (letters::approval_type(), letters::decision::DECISION_JOB),
            (
                discipline::approval_type(),
                discipline::decision::DECISION_JOB,
            ),
            (
                discipline::reports::approval_type(),
                discipline::decision::DECISION_JOB,
            ),
            (
                eos::resignations::resignation_type(),
                eos::resignation_decision::DECISION_JOB,
            ),
        ];
        assert_eq!(wired_kinds.len(), approvals::kinds::REQUEST_KINDS.len());
        let registry = wired();
        let claimed = registry.claimable_kinds();
        for (builtin, job) in &wired_kinds {
            let kind = approvals::kinds::kind(builtin.code).unwrap();
            assert_eq!(kind.module, builtin.module, "{}", builtin.code);
            assert_eq!(kind.decision.job, job.as_str(), "{}", builtin.code);
            assert!(
                claimed.iter().any(|one| one == job.as_str()),
                "{}",
                builtin.code
            );
            for event in kind.decision.events() {
                assert!(
                    registry.subscribers(&event).contains(&job),
                    "{}",
                    builtin.code
                );
            }
        }
    }

    /// T-0244 S4: the payroll run actions and payslip files queued by the api are claimed by this worker, also
    /// without the file settings (the operation then fails 503 instead of waiting forever).
    #[tokio::test]
    async fn the_payroll_run_actions_are_wired() {
        let claimed = wired().claimable_kinds();
        let files = [
            payroll::payslip_files::PAYSLIP_FILES_JOB,
            payroll::payslip_files::EXPIRE_JOB,
            payroll::pay_group_settings::SHARE_JOB,
            payroll::entry_file_record::EXPIRE_JOB,
        ];
        for kind in payroll::run_operations::RunAction::ALL
            .map(payroll::run_operations::RunAction::kind)
            .iter()
            .chain(&files)
        {
            assert!(claimed.iter().any(|one| one == kind.as_str()), "{kind}");
        }
    }

    /// T-0153: the schedule a company gets with the confirmation of a return has its job.
    #[tokio::test]
    async fn the_first_punch_after_a_leave_is_wired() {
        let claimed = wired().claimable_kinds();
        let job = leave::returns::FIRST_PUNCH_JOB;
        assert!(claimed.iter().any(|one| one == job.as_str()));
    }

    /// T-0234: the subscriptions read from the descriptors are those the worker wired by hand before, in
    /// the same order. Kept until the old lists are gone everywhere.
    #[tokio::test]
    async fn the_decision_subscriptions_are_the_old_ones() {
        let registry = wired();
        let decided = [
            leave::decision::DECISION_JOB,
            attendance::decision::DECISION_JOB,
            payroll::decision::DECISION_JOB,
            loans::decision::DECISION_JOB,
            eos::decision::DECISION_JOB,
            custody::decision::DECISION_JOB,
            letters::decision::DECISION_JOB,
            discipline::decision::DECISION_JOB,
            eos::resignation_decision::DECISION_JOB,
            leave::change_decision::DECISION_JOB,
            tasks::engine::APPLY_JOB,
        ];
        for event in [
            approvals::REQUEST_APPROVED,
            approvals::REQUEST_REJECTED,
            approvals::REQUEST_CANCELLED,
        ] {
            // T-0236: what a path does after the approval.
            let after = approvals::after_actions::AFTER_ACTIONS;
            let mut expected: Vec<&JobKind> = decided.iter().collect();
            if event == approvals::REQUEST_APPROVED {
                expected.push(&after);
            }
            assert_eq!(registry.subscribers(&event), expected, "{}", event.as_str());
        }
        // Attendance opens a returned sheet review again (T-0244 S6); payroll reopens a returned run.
        assert_eq!(
            registry.subscribers(&approvals::REQUEST_RETURNED),
            [
                &attendance::decision::DECISION_JOB,
                &payroll::decision::DECISION_JOB
            ]
        );
    }
}
