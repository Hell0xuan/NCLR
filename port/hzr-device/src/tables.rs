//! Generate `ship.hzr3`'s tables from the player's own `client.jar`.
//!
//! Commands run across a bounded worker pool (default max 3 workers on iOS to
//! avoid Jetsam OOM) with heavy exporters scheduled first to reduce tail latency.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// Commands that produce one of the 38 tables, heavy tasks first.
pub const COMMANDS: [&str; 28] = [
    "gameplay-compact",
    "block-behaviours",
    "creative-inventory",
    "shapes",
    "shape-tables",
    "block-states",
    "items",
    "commands",
    "mob-data",
    "entity-models",
    "render-definitions",
    "worldgen-blocks",
    "datafix-tables",
    "registries",
    "command-registries-full",
    "landing-definitions",
    "model-states",
    "structure-blocks",
    "entity-types",
    "attributes",
    "biome-parameters",
    "block-tags",
    "damage-tags",
    "damage-types",
    "damage-catalog",
    "player-float-ids",
    "occlusion-index",
    "prepare-stamp",
];

fn worker_count() -> usize {
    if let Ok(raw) = std::env::var("NCLR_EXPORT_JOBS") {
        if let Ok(parsed) = raw.parse::<usize>() {
            return parsed.clamp(1, 8);
        }
    }
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .clamp(1, 3)
}

/// Run every table command with `out` as the resource root.
pub fn generate(client_jar: &Path, out: &Path) -> Result<(), String> {
    generate_with_progress(client_jar, out, &|_, _| {})
}

/// Same, reporting `(done, total)` safely across worker threads.
pub fn generate_with_progress(
    client_jar: &Path,
    out: &Path,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    for command in COMMANDS {
        let dest = target(command, out);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("{}: {e}", parent.display()))?;
        }
    }

    let total = COMMANDS.len();
    let jobs = worker_count().min(total);
    let started = Instant::now();
    progress(0, total);

    if jobs <= 1 {
        for (index, command) in COMMANDS.iter().enumerate() {
            let dest = target(command, out);
            run_timed(command, client_jar, &dest)?;
            progress(index + 1, total);
        }
        eprintln!(
            "[hzr-device] exported {total} commands serially in {:?}",
            started.elapsed()
        );
        return Ok(());
    }

    let next_index = AtomicUsize::new(0);
    let completed = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let first_error: Mutex<Option<String>> = Mutex::new(None);
    let progress_lock: Mutex<()> = Mutex::new(());

    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| loop {
                if failed.load(Ordering::Relaxed) {
                    break;
                }
                let index = next_index.fetch_add(1, Ordering::Relaxed);
                if index >= total {
                    break;
                }
                let command = COMMANDS[index];
                let dest = target(command, out);
                match run_timed(command, client_jar, &dest) {
                    Ok(()) => {
                        let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                        let _guard = progress_lock.lock().ok();
                        progress(done, total);
                    }
                    Err(err) => {
                        failed.store(true, Ordering::Relaxed);
                        if let Ok(mut slot) = first_error.lock() {
                            if slot.is_none() {
                                *slot = Some(format!("{command}: {err}"));
                            }
                        }
                        break;
                    }
                }
            });
        }
    });

    if let Some(err) = first_error.into_inner().ok().flatten() {
        return Err(err);
    }
    eprintln!(
        "[hzr-device] exported {total} commands with {jobs} workers in {:?}",
        started.elapsed()
    );
    Ok(())
}

fn run_timed(command: &str, client_jar: &Path, out: &Path) -> Result<(), String> {
    let t0 = Instant::now();
    let res = run(command, client_jar, out);
    if std::env::var_os("NCLR_PERF_LOG").is_some() {
        eprintln!("[hzr-device][perf] {command}: {:?}", t0.elapsed());
    }
    res
}

fn target(command: &str, out: &Path) -> PathBuf {
    let file = match command {
        "block-tags" => Some("block-tags.json"),
        "damage-tags" => Some("damage-tags.json"),
        "damage-types" => Some("damage-types.json"),
        "damage-catalog" => Some("damage-catalog.json"),
        "player-float-ids" => Some("player-float-ids.json"),
        "entity-types" => Some("entity-types.json"),
        "attributes" => Some("attributes.json"),
        "render-definitions" => Some("render-definitions.json"),
        "entity-models" => Some("entity-models.json"),
        "items" => Some("items.json"),
        "gameplay-compact" => Some("_shared/gameplay.compact.json"),
        "block-behaviours" => Some("block-behaviours.json"),
        "creative-inventory" => Some("creative-inventory.json"),
        "mob-data" => Some("mob-data.json"),
        "occlusion-index" => Some("_shared/occlusion.index"),
        "prepare-stamp" => Some("horizon-prepare.json"),
        _ => None,
    };
    match file {
        Some(rel) => out.join(rel),
        None => out.to_path_buf(),
    }
}

fn run(command: &str, client_jar: &Path, out: &Path) -> Result<(), String> {
    let args = vec![
        command.to_string(),
        client_jar.to_string_lossy().into_owned(),
        out.to_string_lossy().into_owned(),
    ];
    match command {
        "block-behaviours" => hzr_export_behaviour::run(&args),
        "landing-definitions" | "block-states" | "shape-tables" => {
            hzr_export_blocks::run(&args)
        }
        "shapes" => hzr_export_shapes::run(&args),
        "structure-blocks" => hzr_export_structure::run(&args),
        "registries" | "command-registries" | "command-registries-full" => {
            hzr_export_registries::run(&args)
        }
        "commands" => hzr_export_commands::run(&args),
        "items" => hzr_export_items::run(&args),
        "gameplay-compact" => hzr_export_gameplay::run(&args),
        "creative-inventory" => hzr_export_creative::run(&args),
        "render-definitions" => hzr_export_render::run(&args),
        "mob-data" => hzr_export_mob::run(&args),
        "entity-types" | "attributes" => hzr_export_entity::run(&args),
        "model-states" | "entity-models" => hzr_export_models::run(&args),
        "biome-parameters" | "worldgen-blocks" | "datafix-tables" => {
            hzr_export_world::run(&args)
        }
        _ => match hzr_export::run_light(&args) {
            Some(result) => result,
            None => Err(format!("unknown exporter command {command}")),
        },
    }
}
