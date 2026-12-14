mod update;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let playtest = std::env::args_os().skip(1).any(|arg| arg == "--playtest");
    if !playtest && let Some(player) = std::env::current_exe()
        .ok()
        .and_then(|exe| update::installed_player(&exe))
    {
        let status = std::process::Command::new(player)
            .args(std::env::args_os().skip(1))
            .status()?;
        std::process::exit(status.code().unwrap_or(1));
    }
    let mut path = None;
    let mut verify = false;
    let mut room = None;
    let mut touch = false;
    let mut network = None;
    let mut online = false;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--host" || arg == "--join" {
            let address = args
                .next()
                .ok_or("Supply an IP address and port")?
                .into_string()
                .map_err(|_| "Invalid address")?;
            let guests = if arg == "--host" {
                Some(
                    args.next()
                        .ok_or("Supply the remote player count")?
                        .to_string_lossy()
                        .parse::<usize>()?,
                )
            } else {
                None
            };
            network = Some((address, guests));
            continue;
        }
        if arg == "--playtest" {
            continue;
        } else if arg == "--room" {
            room = Some(args.next().ok_or("Supply a room name")?.into_string().map_err(|_| "Invalid room name")?);
        } else if arg == "--online" {
            online = true;
        } else if arg == "--verify" {
            verify = true;
        } else if arg == "--touch" {
            touch = true;
        } else if path.is_none() {
            path = Some(PathBuf::from(arg));
        } else {
            return Err("Usage: gamewaffle-player [--online] [--verify] [--touch] [--playtest [--room ROOM]] [cartridge.waffle]".into());
        }
    }
    if playtest {
        if online || network.is_some() || touch {
            return Err("Playtest cannot be combined with online, LAN, or touch shortcuts".into());
        }
        return main::run_playtest(path.ok_or("Supply a cartridge for playtest")?, room, verify);
    } else if room.is_some() {
        return Err("--room requires --playtest".into());
    }
    if path.is_none() {
        if let Ok(exe) = std::env::current_exe() {
            let game = exe.with_file_name("game.waffle");
            if game.is_file() {
                path = Some(game);
            }
        }
    }
    if online {
        if verify || network.is_some() {
            return Err("--online cannot be combined with --verify, --host or --join".into());
        }
        main::run_online(path)
    } else {
        main::run_network(path, verify, network, touch)
    }
}
