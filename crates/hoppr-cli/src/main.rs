//! `hoppr` — the same engine the window uses, with no window.

use std::time::Duration;

use hoppr_core::agent::Agent;
use hoppr_core::doctor::{self, CheckState};
use hoppr_core::state::{load, Settings};
use hoppr_core::{egress, opencode, paths, warp::WarpCli};

const HELP: &str = "\
hoppr — move OpenCode's egress, clear the lock, send continue

USAGE
  hoppr <command> [flags]

COMMANDS
  run        start the proxy and the watcher (foreground)
  status     one screen: warp, egress, wiring, counters
  hop        rotate the WARP key pair and prove a new address
  doctor     every dependency, one line each
  wire       point OpenCode at hoppr (~/.config/opencode/service.json)
             `wire 41987` sends it to another local proxy instead
  unwire     put service.json back the way it was
  resume     clear the limit rows and send `continue` [session-id]
  tone       play the limit or hop sound (tone limit | tone hop)
  version    print the version

FLAGS
  --json     machine-readable output (status, doctor, hop)
  --port N   listen on N instead of 41987 (run)
  --no-wire  do not touch service.json (run)
  --headless accepted for scripts; `run` is already headless
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");

    let code = rt.block_on(dispatch(&args));

    // Dropping the runtime here would hang on pending blocking work.
    rt.shutdown_timeout(Duration::from_millis(250));
    std::process::exit(code);
}

async fn dispatch(args: &[String]) -> i32 {
    let cmd = match args.first() {
        Some(c) if !c.starts_with('-') => c.as_str(),
        None => {
            print!("{HELP}");
            return 0;
        }
        Some(flag) => {
            eprintln!("unknown flag {flag}\n");
            print!("{HELP}");
            return 2;
        }
    };

    let json = args.iter().any(|a| a == "--json");

    match cmd {
        "help" | "-h" | "--help" => {
            print!("{HELP}");
            0
        }
        "version" | "-V" | "--version" => {
            println!("hoppr {}", env!("CARGO_PKG_VERSION"));
            0
        }
        "status" => cmd_status(json).await,
        "doctor" => cmd_doctor(json).await,
        "hop" => cmd_hop(json).await,
        "wire" => cmd_wire(args).await,
        "unwire" => cmd_unwire().await,
        "resume" => cmd_resume(args).await,
        "tone" => cmd_tone(args),
        "run" => cmd_run(args).await,
        other => {
            eprintln!("unknown command: {other}\n");
            print!("{HELP}");
            2
        }
    }
}

/// `hoppr tone hop` - the same code path the watcher uses, so a silent machine
/// can be diagnosed without waiting for a limit to actually happen.
fn cmd_tone(args: &[String]) -> i32 {
    let which = args.iter().skip(1).find(|a| !a.starts_with('-'));
    let kind = match which.map(|s| s.as_str()) {
        Some("hop") => hoppr_core::chime::Chime::Hop,
        Some("limit") | None => hoppr_core::chime::Chime::Limit,
        Some(other) => {
            eprintln!("unknown tone {other}; expected limit or hop");
            return 2;
        }
    };
    if hoppr_core::chime::play(kind) {
        println!("played {which:?}");
        0
    } else {
        eprintln!("no audio player could play the sound");
        1
    }
}

fn settings() -> Settings {
    load(&paths::state_file()).settings
}

fn flag_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

async fn cmd_status(json: bool) -> i32 {
    let s = settings();
    let warp = WarpCli::discover();

    let warp_line = match &warp {
        Ok(w) => match w.status().await {
            Ok(st) => {
                if st.connected {
                    format!("connected ({})", st.reason)
                } else {
                    format!("{} ({})", st.reason, "not connected")
                }
            }
            Err(e) => format!("error: {e}"),
        },
        Err(_) => "warp-cli not found".to_string(),
    };

    let addr = format!("127.0.0.1:{}", s.warp_proxy_port).parse().unwrap();
    let eg = egress::probe(addr).await.ok();
    let wiring = opencode::status(s.hoppr_proxy_port);
    let oc = paths::find_opencode();

    if json {
        let v = serde_json::json!({
            "version": env!("CARGO_PKG_VERSION"),
            "warp": warp_line,
            "warp_proxy_port": s.warp_proxy_port,
            "hoppr_proxy_port": s.hoppr_proxy_port,
            "egress": eg,
            "wired": wiring.wired,
            "wiring_path": wiring.path,
            "opencode": oc.map(|p| p.display().to_string()),
            "log": paths::opencode_log().display().to_string(),
            "drafts": paths::find_drafts_db().map(|p| p.display().to_string()),
        });
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
        return 0;
    }

    println!("hoppr {}", env!("CARGO_PKG_VERSION"));
    println!("warp          {warp_line}");
    println!(
        "proxy         http://127.0.0.1:{}  →  socks5 127.0.0.1:{}",
        s.hoppr_proxy_port, s.warp_proxy_port
    );
    match &eg {
        Some(e) => println!(
            "egress        {}  [{}]  warp={}",
            e.ip,
            e.colo.clone().unwrap_or_else(|| "?".into()),
            e.warp
        ),
        None => println!("egress        unreachable through warp"),
    }
    println!(
        "opencode      {}",
        oc.map(|p| p.display().to_string())
            .unwrap_or_else(|| "not found".into())
    );
    println!(
        "wiring        {}",
        if wiring.wired {
            format!("wired → {}", wiring.proxy_url.unwrap_or_default())
        } else {
            format!("not wired ({})", wiring.path.display())
        }
    );
    0
}

async fn cmd_doctor(json: bool) -> i32 {
    let s = settings();
    let checks = doctor::run(&s).await;

    if json {
        println!("{}", serde_json::to_string_pretty(&checks).unwrap());
    } else {
        for c in &checks {
            let mark = match c.state {
                CheckState::Pass => "ok  ",
                CheckState::Fail => "FAIL",
                CheckState::Skip => "skip",
            };
            println!("{mark}  {:<18} {}", c.name, c.detail);
            if let Some(r) = &c.remedy {
                println!("      {:<18} → {r}", "");
            }
        }
        println!();
        if doctor::all_passed(&checks) {
            println!("all checks passed");
        } else {
            println!("some checks failed — the remedy is on the line above");
        }
    }

    if doctor::all_passed(&checks) {
        0
    } else {
        1
    }
}

async fn cmd_hop(json: bool) -> i32 {
    let s = settings();
    let (agent, _addr) = match Agent::start(s.clone()).await {
        Ok(v) => v,
        Err(e) => {
            eprintln!("could not start: {e}");
            return 1;
        }
    };

    let result = agent.hop().await;
    agent.stop().await;
    agent.persist().await;

    match result {
        Ok(r) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&r).unwrap());
            } else {
                match (&r.before, &r.after) {
                    (Some(b), Some(a)) => println!("{b}  →  {a}"),
                    (None, Some(a)) => println!("new egress {a}"),
                    (Some(b), None) => println!("before {b}, after unknown"),
                    _ => println!("hop failed"),
                }
                println!("{} ms — {}", r.ms, r.message);
            }
            0
        }
        Err(e) => {
            eprintln!("hop failed: {e}");
            1
        }
    }
}

/// `hoppr wire` points OpenCode at this Hoppr; `hoppr wire 41987` points it
/// somewhere else on localhost.
///
/// The second form is what development needs: Hoppr is the thing being tested,
/// OpenHop stays the everyday proxy, and flipping between them should not mean
/// hand-editing JSON. `unwire` still restores the pre-Hoppr file.
async fn cmd_wire(args: &[String]) -> i32 {
    let url = wire_target(args, settings().hoppr_proxy_port);
    match opencode::wire(&url) {
        Ok(paths_touched) => {
            for p in paths_touched {
                println!("wired {} -> {}", p.display(), url);
            }
            if opencode::restart_service().await {
                println!("opencode service restarted");
            } else {
                println!("start opencode again for it to take effect");
            }
            0
        }
        Err(e) => {
            eprintln!("wire failed: {e}");
            1
        }
    }
}

async fn cmd_unwire() -> i32 {
    match opencode::unwire() {
        Ok(touched) => {
            for p in touched {
                println!("restored {}", p.display());
            }
            0
        }
        Err(e) => {
            eprintln!("unwire failed: {e}");
            1
        }
    }
}

async fn cmd_resume(args: &[String]) -> i32 {
    let session = args.iter().skip(1).find(|a| !a.starts_with('-')).cloned();

    let s = settings();
    let agent_settings = s.clone();
    let (agent, _addr) = match Agent::start(agent_settings).await {
        Ok(v) => v,
        Err(e) => {
            eprintln!("could not start: {e}");
            return 1;
        }
    };

    let result = agent.resume_last(session).await;
    agent.stop().await;

    match result {
        Ok(run) => {
            println!(
                "continue sent — exit {:?} in {} ms",
                run.exit_code, run.elapsed_ms
            );
            if !run.stdout_tail.is_empty() {
                println!("{}", run.stdout_tail);
            }
            if !run.ok && !run.stderr_tail.is_empty() {
                eprintln!("{}", run.stderr_tail);
            }
            0
        }
        Err(e) => {
            eprintln!("resume failed: {e}");
            1
        }
    }
}

async fn cmd_run(args: &[String]) -> i32 {
    let mut s = settings();

    if let Some(port) = flag_value(args, "--port").and_then(|p| p.parse::<u16>().ok()) {
        s.hoppr_proxy_port = port;
    }

    let should_wire = !args.iter().any(|a| a == "--no-wire");

    let (agent, addr) = match Agent::start(s.clone()).await {
        Ok(v) => v,
        Err(e) => {
            eprintln!("could not start: {e}");
            return 1;
        }
    };

    if should_wire {
        let url = format!("http://127.0.0.1:{}", s.hoppr_proxy_port);
        match opencode::wire(&url) {
            Ok(_) => {
                println!("opencode wired → {url}");
                if opencode::restart_service().await {
                    println!("opencode service restarted");
                }
            }
            Err(e) => eprintln!("wiring failed (continuing): {e}"),
        }
    }

    println!("hoppr listening on http://127.0.0.1:{}", s.hoppr_proxy_port);
    println!("socks5 upstream 127.0.0.1:{}", s.warp_proxy_port);
    println!("watching {}", paths::opencode_log().display());
    println!("ctrl-c to stop");

    let _ = addr;

    // Re-persist counters every 30 s so a hard kill loses at most one window.
    let persist_agent = agent.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(30)).await;
            persist_agent.persist().await;
        }
    });

    let mut updates = agent.subscribe();
    tokio::spawn(async move {
        while let Ok(snap) = updates.recv().await {
            if let Some(e) = &snap.egress {
                tracing::debug!(ip = %e.ip, "egress");
            }
        }
    });

    let _ = tokio::signal::ctrl_c().await;
    println!("\nstopping");
    agent.stop().await;
    agent.persist().await;
    0
}

/// Where `hoppr wire [...]` should point OpenCode.
///
/// No argument means this Hoppr. A bare number is another local port, which is
/// how development keeps OpenHop on the everyday path while Hoppr is the thing
/// under test. Anything else is used as a URL.
fn wire_target(args: &[String], own_port: u16) -> String {
    match args.iter().skip(1).find(|a| !a.starts_with('-')) {
        Some(t) if t.chars().all(|c| c.is_ascii_digit()) => format!("http://127.0.0.1:{t}"),
        Some(t) => t.trim_end_matches('/').to_string(),
        None => format!("http://127.0.0.1:{own_port}"),
    }
}

#[cfg(test)]
mod tests {
    use super::wire_target;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn no_argument_means_this_hoppr() {
        assert_eq!(
            wire_target(&args(&["wire"]), 41988),
            "http://127.0.0.1:41988"
        );
    }

    #[test]
    fn a_bare_number_is_a_port() {
        assert_eq!(
            wire_target(&args(&["wire", "41987"]), 41988),
            "http://127.0.0.1:41987"
        );
    }

    #[test]
    fn flags_do_not_become_the_target() {
        assert_eq!(
            wire_target(&args(&["wire", "--json"]), 41988),
            "http://127.0.0.1:41988"
        );
    }

    #[test]
    fn a_url_is_taken_as_given() {
        assert_eq!(
            wire_target(&args(&["wire", "http://127.0.0.1:41987/"]), 41988),
            "http://127.0.0.1:41987"
        );
    }
}
