use flare_server::checkpoint::{
    compare_revisions,
    correction::{extract_bundle, prepare_bundle, publish_bundle, read_bundle},
    history::{
        extract_history, publish_history, read_history, CorrectionHistory, MAX_HISTORY_REVISIONS,
    },
    inspect_revisions, prepare_correction, publish_correction, read_latest_revision, read_revision,
    write_revision, PeriodicCheckpoints, RevisionStatus, MAX_PERIODIC_REVISIONS,
};
use flare_server::Host;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

mod population_cli;

fn print_correction_receipt(
    label: &str,
    mode: &str,
    receipt: &flare_core::CorrectionReceipt,
    published: Option<usize>,
) {
    println!("{label} mode={mode} historical_tick={} current_tick={} historical_high_water={} current_high_water={} corrected={} published_bytes={} (offline candidate; lineage unverified)",receipt.historical_tick,receipt.current_tick,receipt.historical_high_water,receipt.current_high_water,receipt.changes.len(),published.unwrap_or(0));
    for change in &receipt.changes {
        println!(
            "entity={} historical={:?} before={:?} after={:?}",
            change.before.entity.id.0, change.historical, change.before, change.after
        );
    }
}

fn print_history(mode: &str, history: &CorrectionHistory, bytes: usize) {
    let revisions = history.summaries();
    println!("correction_history mode={mode} root_revision=0 latest_revision={} corrections={} tick={} high_water={} published_bytes={bytes} (local ordinals; provenance unverified)",revisions.len(),revisions.len(),revisions[0].current_tick,revisions[0].high_water);
    for revision in revisions {
        println!(
            "revision={} parent={} current_tick={} historical_tick={} high_water={} corrected={}",
            revision.revision,
            revision.parent,
            revision.current_tick,
            revision.historical_tick,
            revision.high_water,
            revision.corrected
        );
    }
}

fn main() -> Result<(), String> {
    const USAGE: &str =
        "usage: flare-server [--ticks 1..=108000] [--restore FILE | --restore-latest DIR] [--checkpoint NEW_FILE] [--checkpoint-dir DIR --checkpoint-every TICKS [--checkpoint-max 1..=120]] | flare-server --inspect-checkpoints DIR | flare-server --compare-checkpoints BEFORE --against AFTER [--entity ID] | flare-server --correct-checkpoint CURRENT --from HISTORICAL --entity ID [--entity ID ...] [--output NEW_FILE | --bundle NEW.flc] | flare-server --inspect-correction FILE.flc | flare-server --extract-correction FILE.flc --output NEW_FILE | flare-server --start-history FIRST.flc --output NEW.flh | flare-server --append-history CURRENT.flh --bundle NEXT.flc --output NEW.flh | flare-server --inspect-history FILE.flh | flare-server --extract-history FILE.flh --revision N --output NEW_FILE | flare-server --check-config FILE --resource-dir DIR | flare-server --fixture-config FILE --resource-dir DIR [--program-dir TRUSTED_DIR] [--ticks 1..=108000]";
    let mut args = std::env::args_os().skip(1).peekable();
    if args.peek().is_some_and(|arg| arg == "--population-scope") {
        args.next();
        return population_cli::run(args);
    }
    if args
        .peek()
        .is_some_and(|arg| arg == "--pipe-reconnect-fixture")
    {
        args.next();
        let first = args
            .next()
            .and_then(|arg| arg.to_str()?.parse::<u64>().ok());
        let second = args
            .next()
            .and_then(|arg| arg.to_str()?.parse::<u64>().ok());
        let (first, second) = match (first, second, args.next()) {
            (Some(first), Some(second), None) => (first, second),
            _ => return Err("usage: flare-server --pipe-reconnect-fixture FIRST SECOND".into()),
        };
        let report = flare_server::pipe_fixture::run_reconnect(
            &mut std::io::stdin().lock(),
            &mut std::io::stdout().lock(),
            first,
            second,
        )?;
        eprintln!("pipe_fixture_server {report}");
        return Ok(());
    }
    if args.peek().is_some_and(|arg| arg == "--pipe-fixture") {
        args.next();
        let ticks = args
            .next()
            .and_then(|arg| arg.to_str()?.parse::<u64>().ok())
            .ok_or(
                "usage: flare-server --pipe-fixture TICKS (owned finite stdin/stdout fixture)",
            )?;
        if args.next().is_some() {
            return Err("unexpected pipe fixture argument".into());
        }
        let report = flare_server::pipe_fixture::run(
            &mut std::io::stdin().lock(),
            &mut std::io::stdout().lock(),
            ticks,
        )?;
        eprintln!("pipe_fixture_server {report}");
        return Ok(());
    }
    let mut ticks = None;
    let mut restore = None;
    let mut restore_latest = None;
    let mut inspect_checkpoints = None;
    let mut compare_before = None;
    let mut compare_after = None;
    let mut selected = Vec::new();
    let mut correct_current = None;
    let mut correct_historical = None;
    let mut correct_output = None;
    let mut bundle_output = None;
    let mut inspect_bundle = None;
    let mut extract_correction = None;
    let mut history_start = None;
    let mut history_append = None;
    let mut history_inspect = None;
    let mut history_extract = None;
    let mut history_revision = None;
    let mut checkpoint = None;
    let mut directory = None;
    let mut every = None;
    let mut limit = None;
    let mut check_config = None;
    let mut fixture_config = None;
    let mut resource_dir = None;
    let mut program_dir = None;
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(USAGE)?;
        match flag.to_str() {
            Some("--ticks") if ticks.is_none() => {
                ticks = Some(
                    value
                        .to_str()
                        .ok_or(USAGE)?
                        .parse::<u64>()
                        .map_err(|_| "invalid tick count")?,
                );
            }
            Some("--restore") if restore.is_none() => restore = Some(PathBuf::from(value)),
            Some("--restore-latest") if restore_latest.is_none() => {
                restore_latest = Some(PathBuf::from(value))
            }
            Some("--inspect-checkpoints") if inspect_checkpoints.is_none() => {
                inspect_checkpoints = Some(PathBuf::from(value))
            }
            Some("--compare-checkpoints") if compare_before.is_none() => {
                compare_before = Some(PathBuf::from(value))
            }
            Some("--against") if compare_after.is_none() => {
                compare_after = Some(PathBuf::from(value))
            }
            Some("--correct-checkpoint") if correct_current.is_none() => {
                correct_current = Some(PathBuf::from(value))
            }
            Some("--from") if correct_historical.is_none() => {
                correct_historical = Some(PathBuf::from(value))
            }
            Some("--output") if correct_output.is_none() => {
                correct_output = Some(PathBuf::from(value))
            }
            Some("--bundle") if bundle_output.is_none() => {
                bundle_output = Some(PathBuf::from(value))
            }
            Some("--inspect-correction") if inspect_bundle.is_none() => {
                inspect_bundle = Some(PathBuf::from(value))
            }
            Some("--extract-correction") if extract_correction.is_none() => {
                extract_correction = Some(PathBuf::from(value))
            }
            Some("--start-history") if history_start.is_none() => {
                history_start = Some(PathBuf::from(value))
            }
            Some("--append-history") if history_append.is_none() => {
                history_append = Some(PathBuf::from(value))
            }
            Some("--inspect-history") if history_inspect.is_none() => {
                history_inspect = Some(PathBuf::from(value))
            }
            Some("--extract-history") if history_extract.is_none() => {
                history_extract = Some(PathBuf::from(value))
            }
            Some("--revision") if history_revision.is_none() => {
                let revision = value
                    .to_str()
                    .ok_or(USAGE)?
                    .parse::<usize>()
                    .map_err(|_| "invalid revision")?;
                if revision > MAX_HISTORY_REVISIONS {
                    return Err("invalid revision".into());
                }
                history_revision = Some(revision);
            }
            Some("--entity") if selected.len() < flare_core::MAX_CORRECTION_ENTITIES => {
                let id = value
                    .to_str()
                    .ok_or(USAGE)?
                    .parse::<u64>()
                    .map_err(|_| "invalid entity ID")?;
                if id == 0 {
                    return Err("invalid entity ID".into());
                }
                selected.push(flare_core::EntityId(id));
            }
            Some("--checkpoint") if checkpoint.is_none() => checkpoint = Some(PathBuf::from(value)),
            Some("--checkpoint-dir") if directory.is_none() => {
                directory = Some(PathBuf::from(value))
            }
            Some("--checkpoint-every") if every.is_none() => {
                every = Some(
                    value
                        .to_str()
                        .ok_or(USAGE)?
                        .parse::<u64>()
                        .map_err(|_| "invalid checkpoint interval")?,
                );
            }
            Some("--checkpoint-max") if limit.is_none() => {
                limit = Some(
                    value
                        .to_str()
                        .ok_or(USAGE)?
                        .parse::<u64>()
                        .map_err(|_| "invalid checkpoint limit")?,
                );
            }
            Some("--check-config") if check_config.is_none() => {
                check_config = Some(PathBuf::from(value))
            }
            Some("--fixture-config") if fixture_config.is_none() => {
                fixture_config = Some(PathBuf::from(value))
            }
            Some("--resource-dir") if resource_dir.is_none() => {
                resource_dir = Some(PathBuf::from(value))
            }
            Some("--program-dir") if program_dir.is_none() => {
                program_dir = Some(PathBuf::from(value))
            }
            _ => return Err(format!("{USAGE} | flare-server --population-scope NONZERO [population options; see docs/checkpoints.md]")),
        }
    }
    if history_start.is_some()
        || history_append.is_some()
        || history_inspect.is_some()
        || history_extract.is_some()
        || history_revision.is_some()
    {
        if ticks.is_some()
            || restore.is_some()
            || restore_latest.is_some()
            || inspect_checkpoints.is_some()
            || compare_before.is_some()
            || compare_after.is_some()
            || !selected.is_empty()
            || correct_current.is_some()
            || correct_historical.is_some()
            || inspect_bundle.is_some()
            || extract_correction.is_some()
            || checkpoint.is_some()
            || directory.is_some()
            || every.is_some()
            || limit.is_some()
            || check_config.is_some()
            || fixture_config.is_some()
            || resource_dir.is_some()
            || program_dir.is_some()
        {
            return Err(USAGE.into());
        }
        match (
            history_start,
            history_append,
            history_inspect,
            history_extract,
            history_revision,
            bundle_output,
            correct_output,
        ) {
            (Some(first), None, None, None, None, None, Some(output)) => {
                let first = read_bundle(&first)
                    .map_err(|e| format!("correction bundle rejected: {e:?}"))?;
                let history = CorrectionHistory::start(&first);
                let bytes = publish_history(&output, &history).map_err(|e| {
                    format!("history publication failed (inspect output before retry): {e:?}")
                })?;
                print_history("started", &history, bytes);
            }
            (None, Some(path), None, None, None, Some(next), Some(output)) => {
                let mut history =
                    read_history(&path).map_err(|e| format!("history rejected: {e:?}"))?;
                let next =
                    read_bundle(&next).map_err(|e| format!("correction bundle rejected: {e:?}"))?;
                history
                    .append(&next)
                    .map_err(|e| format!("history append rejected: {e:?}"))?;
                let bytes = publish_history(&output, &history).map_err(|e| {
                    format!("history publication failed (inspect output before retry): {e:?}")
                })?;
                print_history("appended", &history, bytes);
            }
            (None, None, Some(path), None, None, None, None) => {
                let history =
                    read_history(&path).map_err(|e| format!("history rejected: {e:?}"))?;
                print_history("verified", &history, 0);
            }
            (None, None, None, Some(path), Some(revision), None, Some(output)) => {
                let history =
                    read_history(&path).map_err(|e| format!("history rejected: {e:?}"))?;
                let bytes = extract_history(&output, &history, revision).map_err(|e| {
                    format!("history extraction failed (inspect output before retry): {e:?}")
                })?;
                print_history("extracted", &history, bytes);
                println!("extracted_revision={revision}");
            }
            _ => return Err(USAGE.into()),
        }
        return Ok(());
    }
    if inspect_bundle.is_some() || extract_correction.is_some() {
        if ticks.is_some()
            || restore.is_some()
            || restore_latest.is_some()
            || inspect_checkpoints.is_some()
            || compare_before.is_some()
            || compare_after.is_some()
            || !selected.is_empty()
            || correct_current.is_some()
            || correct_historical.is_some()
            || bundle_output.is_some()
            || checkpoint.is_some()
            || directory.is_some()
            || every.is_some()
            || limit.is_some()
            || check_config.is_some()
            || fixture_config.is_some()
            || resource_dir.is_some()
            || program_dir.is_some()
        {
            return Err(USAGE.into());
        }
        match (inspect_bundle, extract_correction, correct_output) {
            (Some(path), None, None) => {
                let bundle =
                    read_bundle(&path).map_err(|e| format!("correction bundle rejected: {e:?}"))?;
                print_correction_receipt(
                    "correction_bundle",
                    "verified",
                    bundle.plan().receipt(),
                    None,
                );
            }
            (None, Some(path), Some(output)) => {
                let bundle =
                    read_bundle(&path).map_err(|e| format!("correction bundle rejected: {e:?}"))?;
                let bytes = extract_bundle(&output, &bundle).map_err(|e| {
                    format!("correction extraction failed (inspect output before retry): {e:?}")
                })?;
                print_correction_receipt(
                    "correction_bundle",
                    "extracted",
                    bundle.plan().receipt(),
                    Some(bytes),
                );
            }
            _ => return Err(USAGE.into()),
        }
        return Ok(());
    }
    if correct_current.is_some()
        || correct_historical.is_some()
        || correct_output.is_some()
        || bundle_output.is_some()
    {
        if ticks.is_some()
            || restore.is_some()
            || restore_latest.is_some()
            || inspect_checkpoints.is_some()
            || compare_before.is_some()
            || compare_after.is_some()
            || checkpoint.is_some()
            || directory.is_some()
            || every.is_some()
            || limit.is_some()
            || check_config.is_some()
            || fixture_config.is_some()
            || resource_dir.is_some()
            || program_dir.is_some()
            || (correct_output.is_some() && bundle_output.is_some())
        {
            return Err(USAGE.into());
        }
        let current = correct_current.ok_or(USAGE)?;
        let historical = correct_historical.ok_or(USAGE)?;
        if let Some(path) = bundle_output {
            let bundle = prepare_bundle(&current, &historical, &selected)
                .map_err(|e| format!("checkpoint correction rejected: {e:?}"))?;
            let bytes = publish_bundle(&path, &bundle).map_err(|e| {
                format!("correction bundle publication failed (inspect output before retry): {e:?}")
            })?;
            print_correction_receipt(
                "correction_bundle",
                "published",
                bundle.plan().receipt(),
                Some(bytes),
            );
            return Ok(());
        }
        let plan = prepare_correction(&current, &historical, &selected)
            .map_err(|e| format!("checkpoint correction rejected: {e:?}"))?;
        let published = correct_output
            .as_ref()
            .map(|path| publish_correction(path, &plan))
            .transpose()
            .map_err(|e| {
                format!(
                    "checkpoint correction publication failed (inspect output before retry): {e:?}"
                )
            })?;
        print_correction_receipt(
            "checkpoint_correction",
            if published.is_some() {
                "published"
            } else {
                "preview"
            },
            plan.receipt(),
            published,
        );
        return Ok(());
    }
    if compare_before.is_some() || compare_after.is_some() || !selected.is_empty() {
        if ticks.is_some()
            || restore.is_some()
            || restore_latest.is_some()
            || inspect_checkpoints.is_some()
            || checkpoint.is_some()
            || directory.is_some()
            || every.is_some()
            || limit.is_some()
            || check_config.is_some()
            || fixture_config.is_some()
            || resource_dir.is_some()
            || program_dir.is_some()
            || selected.len() > 1
        {
            return Err(USAGE.into());
        }
        let diff = compare_revisions(&compare_before.ok_or(USAGE)?, &compare_after.ok_or(USAGE)?)
            .map_err(|e| format!("checkpoint comparison rejected: {e:?}"))?;
        println!("checkpoint_diff before_tick={} after_tick={} before_high_water={} after_high_water={} added={} removed={} modified={} unchanged={} (read-only; lineage unverified)",diff.before_tick,diff.after_tick,diff.before_high_water,diff.after_high_water,diff.added,diff.removed,diff.modified,diff.unchanged);
        const DETAIL_LIMIT: usize = 64;
        if let Some(&id) = selected.first() {
            if let Some(change) = diff.changes.iter().find(|change| change.id() == id) {
                println!("entity={} change={change:?}", id.0);
            } else {
                println!("entity={} change=none (unchanged or absent in both)", id.0);
            }
        } else {
            let displayed = diff.changes.len().min(DETAIL_LIMIT);
            println!(
                "details={displayed} omitted={}",
                diff.changes.len() - displayed
            );
            for change in diff.changes.iter().take(displayed) {
                println!("entity={} change={change:?}", change.id().0);
            }
        }
        return Ok(());
    }
    if let Some(root) = inspect_checkpoints {
        if ticks.is_some()
            || restore.is_some()
            || restore_latest.is_some()
            || checkpoint.is_some()
            || directory.is_some()
            || every.is_some()
            || limit.is_some()
            || check_config.is_some()
            || fixture_config.is_some()
            || resource_dir.is_some()
            || program_dir.is_some()
        {
            return Err(USAGE.into());
        }
        let catalog = inspect_revisions(&root).map_err(|e| format!("checkpoint catalog: {e:?}"))?;
        let valid = catalog
            .revisions
            .iter()
            .filter(|entry| matches!(entry.status, RevisionStatus::Valid { .. }))
            .count();
        println!("checkpoint_catalog published={} valid={} invalid={} pending={} newest_pending_tick={:?} ignored={} (offline inspection only)",catalog.revisions.len(),valid,catalog.revisions.len()-valid,catalog.pending_count,catalog.newest_pending_tick,catalog.ignored_count);
        for entry in catalog.revisions {
            println!("revision tick={} status={:?}", entry.tick, entry.status);
        }
        return Ok(());
    }
    if restore.is_some() && restore_latest.is_some() {
        return Err(USAGE.into());
    }
    if let Some(config) = fixture_config {
        if check_config.is_some()
            || restore.is_some()
            || restore_latest.is_some()
            || checkpoint.is_some()
            || directory.is_some()
            || every.is_some()
            || limit.is_some()
        {
            return Err(USAGE.into());
        }
        let ticks = ticks.unwrap_or(30);
        if !(1..=108_000).contains(&ticks) {
            return Err(USAGE.into());
        }
        let plan = flare_resources::load_plan(&config, &resource_dir.ok_or(USAGE)?)
            .map_err(|e| format!("configuration rejected: {e:?}"))?;
        let (mut host, started, source) = if let Some(directory) = program_dir {
            let programs = flare_resources::program::load(&plan, &directory)
                .map_err(|e| format!("fixture programs rejected: {e:?}"))?;
            let (host, started) = flare_server::resources::FixtureHost::start(&plan, programs)
                .map_err(|e| format!("fixture startup rejected: {e:?}"))?;
            (host, started, "data-only")
        } else {
            let (host, started) = flare_server::resources::FixtureHost::start_builtin(&plan)
                .map_err(|e| format!("fixture startup rejected: {e:?}"))?;
            (host, started, "compiled-in")
        };
        println!("local {source} fixture gamemode={} max_players={} started={} (no network or arbitrary scripts)",
            plan.config().gamemode().as_str(), plan.config().max_players(), started.outcomes.len());
        println!(
            "gamemode_version={}",
            plan.config().pins()[plan.config().gamemode()]
        );
        let run = host
            .run(&AtomicBool::new(false), ticks)
            .map_err(|e| format!("fixture run error: {e:?}"))?;
        let stop_faults = run
            .stopped
            .outcomes
            .iter()
            .filter(|o| o.fault.is_some())
            .count();
        println!("ticks={} overruns={} max_tick_us={} work_units={} resource_outputs={} resource_faults={} stop_faults={}",
            run.host.ticks, run.host.overruns, run.host.max_tick_time.as_micros(), run.resources.work_units,
            run.resources.outputs, run.resources.faults, stop_faults);
        if stop_faults != 0 || run.resources.faults != 0 {
            return Err("fixture resource fault".into());
        }
        println!("shutdown=complete");
        return Ok(());
    }
    if program_dir.is_some() {
        return Err(USAGE.into());
    }
    if check_config.is_some() || resource_dir.is_some() {
        if ticks.is_some()
            || restore.is_some()
            || restore_latest.is_some()
            || checkpoint.is_some()
            || directory.is_some()
            || every.is_some()
            || limit.is_some()
        {
            return Err(USAGE.into());
        }
        let plan =
            flare_resources::load_plan(&check_config.ok_or(USAGE)?, &resource_dir.ok_or(USAGE)?)
                .map_err(|e| format!("configuration rejected: {e:?}"))?;
        println!("validated plan: name={} gamemode={} max_players={} tick_hz=30 (plan only; no script execution or host admission)",
            plan.config().name(), plan.config().gamemode().as_str(), plan.config().max_players());
        for manifest in plan.ordered() {
            let permissions = manifest
                .permissions()
                .iter()
                .map(|permission| permission.as_str())
                .collect::<Vec<_>>()
                .join(",");
            let dependencies = manifest
                .dependencies()
                .iter()
                .map(|(id, version)| format!("{}@{}", id.as_str(), version))
                .collect::<Vec<_>>()
                .join(",");
            println!(
                "resource={} kind={:?} version={} dependencies={} permissions={} budget={:?}",
                manifest.id().as_str(),
                manifest.kind(),
                manifest.version(),
                dependencies,
                permissions,
                manifest.budget()
            );
        }
        println!("total_budget={:?}", plan.total_budget());
        return Ok(());
    }
    let ticks = ticks.unwrap_or(30);
    if !(1..=108_000).contains(&ticks) {
        return Err(USAGE.into());
    }
    let mut host = if let Some(root) = restore_latest {
        let latest = read_latest_revision(&root)
            .map_err(|e| format!("latest checkpoint rejected: {e:?}"))?;
        let host = Host::from_checkpoint(&latest.bytes)
            .map_err(|e| format!("checkpoint restore: {e:?}"))?;
        println!(
            "restored_latest_published_tick={} pending={} newest_pending_tick={:?}",
            latest.tick, latest.pending_count, latest.newest_pending_tick
        );
        host
    } else if let Some(path) = restore {
        let bytes = read_revision(&path).map_err(|e| format!("checkpoint read: {e:?}"))?;
        Host::from_checkpoint(&bytes).map_err(|e| format!("checkpoint restore: {e:?}"))?
    } else {
        Host::default()
    };
    let periodic = match (directory, every, limit) {
        (Some(directory), Some(every), limit) => Some(
            PeriodicCheckpoints::start(directory, every, limit.unwrap_or(MAX_PERIODIC_REVISIONS))
                .map_err(|e| format!("periodic checkpoints: {e:?}"))?,
        ),
        (None, None, None) => None,
        _ => return Err(USAGE.into()),
    };
    println!("FLAREMP local synthetic host (no network listener), 30 Hz, {ticks} ticks");
    let stop = AtomicBool::new(false);
    let report = if let Some(periodic) = periodic {
        let (run, persisted) = host
            .run_with_checkpoints(&stop, ticks, periodic)
            .map_err(|e| format!("checkpoint run error: {e:?}"))?;
        println!("periodic checkpoints submitted={} written={} skipped_busy={} skipped_limit={} last_written_tick={:?}",
            persisted.submitted, persisted.written, persisted.skipped_busy, persisted.skipped_limit, persisted.last_written_tick);
        run
    } else {
        host.run(&stop, ticks)
            .map_err(|e| format!("host error: {e:?}"))?
    };
    println!(
        "ticks={} overruns={} max_tick_us={} backpressure={} replication_skipped={} budget_deferred={} keyframe_deferred={} snapshot_bytes={} keyframe_bytes={} shutdown=complete",
        report.ticks,
        report.overruns,
        report.max_tick_time.as_micros(),
        report.backpressure,
        report.replication_skipped,
        report.budget_deferred,
        report.keyframe_deferred,
        report.snapshot_bytes,
        report.keyframe_bytes
    );
    if let Some(path) = checkpoint {
        let bytes = host.world().capture_checkpoint();
        write_revision(&path, &bytes).map_err(|e| format!("checkpoint write: {e:?}"))?;
        println!(
            "checkpoint tick={} bytes={}",
            host.world().tick(),
            bytes.len()
        );
    }
    Ok(())
}
