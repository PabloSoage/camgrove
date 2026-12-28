//! `camgrove`: the cameras from the terminal, and the hub.

use std::error::Error;
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use camgrove_core::baichuan::mock::{Mock, Model};
use camgrove_core::*;
use clap::{Parser, Subcommand, ValueEnum};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// Reolink cameras from the terminal, and the hub that looks after them.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Where the settings are. They have the passwords of the cameras.
    #[arg(long, env = "CAMGROVE_CONFIG", global = true)]
    config: Option<PathBuf>,
    /// Use a hub instead: the link it gives.
    #[arg(long, env = "CAMGROVE_HUB", hide_env_values = true, global = true)]
    hub: Option<String>,
    #[command(subcommand)]
    what: What,
}

#[derive(Subcommand)]
enum What {
    /// Look after the cameras, always on, and let the apps in.
    Hub {
        /// Where to listen.
        #[arg(long, default_value = "0.0.0.0:9443")]
        listen: String,
        /// How the apps get to this computer from where they are: a name or address, and the port.
        #[arg(long)]
        address: String,
        /// Let one more phone in, with this name, and show its link.
        #[arg(long)]
        pair: Option<String>,
        /// Also take the e-mails of the cameras here, as in `0.0.0.0:2525`: those with a battery only tell of
        /// what they see that way. Not for the internet, only for the network of the cameras.
        #[arg(long)]
        mail: Option<String>,
    },
    /// Look for cameras in this network.
    Find,
    /// Add a camera or a recorder. The password is asked, or taken from CAMGROVE_PASSWORD.
    Add {
        /// Its address, or its number (UID) to reach it through the servers of its maker.
        host: String,
        /// Its port.
        #[arg(long, default_value_t = 9000)]
        port: u16,
        /// Who enters.
        #[arg(long, default_value = "admin")]
        user: String,
    },
    /// Forget a camera or a recorder.
    Remove {
        /// Its identifier, as `list` says.
        device: String,
    },
    /// The cameras, and what is on in each.
    List,
    /// Put cameras in a group, or take the group away if none is given.
    Group {
        /// Its name.
        name: String,
        /// The cameras.
        cameras: Vec<CameraId>,
    },
    /// Leave cameras out of something when it is for all, or for a group.
    LeaveOut {
        /// Of what.
        action: What2,
        /// The cameras. None: nobody is left out.
        cameras: Vec<CameraId>,
    },
    /// Turn something on in all the cameras, or in some.
    On(Turn),
    /// Turn something off in all the cameras, or in some.
    Off(Turn),
    /// The switches that a recorder has over those of its cameras, or change one. What each has stays as it was.
    General {
        /// Its identifier, as `list` says.
        #[arg(requires = "action")]
        device: Option<String>,
        /// Which one.
        action: Option<What2>,
        /// Turn it off, instead of on.
        #[arg(long, requires = "action")]
        off: bool,
    },
    /// Save a photo of now.
    Photo {
        /// The camera.
        camera: CameraId,
        /// Where.
        file: PathBuf,
        /// Of its second lens.
        #[arg(long)]
        second: bool,
    },
    /// The parts of the picture that a camera covers, so that nobody sees them, or cover others.
    Hidden {
        /// The camera.
        camera: CameraId,
        /// Those that it has to cover, and no others: from the left, from the top, width and height, in hundredths
        /// of the picture, as in `0,0,25,50`.
        #[arg(value_parser = area)]
        areas: Vec<Area>,
        /// Cover nothing, without forgetting them.
        #[arg(long)]
        off: bool,
        /// Forget them.
        #[arg(long, conflicts_with = "areas")]
        none: bool,
    },
    /// Record now in the card or disk of the camera, whatever its schedule says.
    Record {
        /// The camera.
        camera: CameraId,
        /// For how many seconds. Zero stops it.
        seconds: u32,
    },
    /// The rounds that a camera has ready, or start or stop one.
    Patrol {
        /// The camera.
        camera: CameraId,
        /// The number of the round.
        id: Option<u8>,
        /// Stop it.
        #[arg(long, requires = "id")]
        stop: bool,
    },
    /// Who can enter a device, and change it. New passwords are asked, or taken from CAMGROVE_PASSWORD.
    Users {
        /// Its identifier, as `list` says.
        device: String,
        /// What to do. Nothing says who there is.
        #[arg(requires = "name")]
        what: Option<UserAction>,
        /// To whom.
        name: Option<String>,
        /// Whoever is added can change the settings too.
        #[arg(long)]
        admin: bool,
    },
    /// Reach a device through the servers of its maker when it is not at its address.
    Anywhere {
        /// Its identifier, as `list` says.
        device: String,
        /// Not any more.
        #[arg(long)]
        off: bool,
    },
    /// Tell a camera to send its e-mails to the hub (one with `--mail`), instead of where it did.
    MailHere {
        /// The camera.
        camera: CameraId,
    },
    /// Watch a stream for a while and say what it really is.
    Quality {
        /// The camera.
        camera: CameraId,
        /// For how many seconds.
        #[arg(long, default_value_t = 5)]
        seconds: u64,
        /// Also save it, without converting it: as MP4, or only the video if the name does not end in `.mp4`.
        #[arg(long)]
        save: Option<PathBuf>,
    },
    /// Say what the cameras see, as it happens.
    Watch,
    /// Every setting of a camera, or change one.
    Settings {
        /// The camera.
        camera: CameraId,
        /// Which one.
        #[arg(requires = "value")]
        name: Option<String>,
        /// What to put in it.
        value: Option<String>,
    },
    /// Every setting of a whole device: its mail, its clock, its network... Or change some.
    Device {
        /// The device, as it is before the `/` of its cameras.
        device: String,
        /// What to change, as `name=value`. What goes together is sent together. A password is written after `=` too.
        change: Vec<String>,
    },
    /// What a camera looks for and how, or change it.
    Detection {
        /// The camera.
        camera: CameraId,
        /// `motion`, `people`, `vehicle`, `dog_cat`...
        kind: Option<String>,
        /// The more, the less it takes.
        #[arg(long, requires = "kind")]
        sensitivity: Option<i32>,
        /// For how many seconds it has to be there.
        #[arg(long, requires = "kind")]
        seconds: Option<u8>,
        /// Draw where it looks.
        #[arg(long, requires = "kind")]
        zone: bool,
        /// Have these cameras look as this one does. Each keeps where it looks.
        #[arg(long, num_args = 1.., conflicts_with = "kind")]
        copy_to: Vec<CameraId>,
    },
    /// When a camera records, warns and sounds, hour by hour from Sunday.
    Plans {
        /// The camera.
        camera: CameraId,
    },
    /// The disks of a device.
    Disks {
        /// Its identifier, as `list` says.
        device: String,
        /// Erase this one, with everything that is recorded in it.
        #[arg(long, requires = "sure")]
        format: Option<u32>,
        /// Yes, erase it.
        #[arg(long, requires = "format")]
        sure: bool,
    },
    /// Have a device send a test e-mail, to know whether it can.
    TryEmail {
        /// Its identifier, as `list` says.
        device: String,
    },
    /// Give a device another name.
    Rename {
        /// Its identifier, as `list` says.
        device: String,
        /// The new one.
        name: String,
    },
    /// Take a camera of a recorder away from here. The recorder still has it.
    Hide {
        /// The camera.
        camera: CameraId,
        /// Bring it back.
        #[arg(long)]
        back: bool,
    },
    /// Battery, signal and disk of a camera.
    Health {
        /// The camera.
        camera: CameraId,
    },
    /// The days of a month with recordings, or what there is of a day.
    Recordings {
        /// The camera.
        camera: CameraId,
        /// `2026-12` or `2026-12-26`.
        date: String,
    },
    /// Save a recording of the camera as MP4. The times are of its clock, as in `2026-12-26T18:05:09`.
    Clip {
        /// The camera.
        camera: CameraId,
        /// From.
        start: Moment,
        /// To.
        end: Moment,
        /// Where.
        file: PathBuf,
        /// The small stream.
        #[arg(long)]
        small: bool,
    },
    /// Do the steps of a mode.
    Mode {
        /// Its name.
        name: String,
    },
    /// Start a device again.
    Reboot {
        /// Its identifier, as `list` says.
        device: String,
    },
    /// Put the clock of a device as the one of this computer (or of the hub).
    Clock {
        /// Its identifier, as `list` says.
        device: String,
    },
    /// Pretend to be some cameras, to try the apps. The password is `secret`.
    Demo {
        /// The first port. The next cameras are in the next ones.
        #[arg(long, default_value_t = 9000)]
        port: u16,
        /// Where to listen.
        #[arg(long, default_value = "127.0.0.1")]
        listen: String,
        /// An H.264 or H.265 file with only the video, to show it.
        #[arg(long)]
        video: Option<PathBuf>,
        /// Its size, as in `1920x1080`.
        #[arg(long, default_value = "1280x720")]
        size: String,
        /// Its pictures per second.
        #[arg(long, default_value_t = 15)]
        fps: u8,
        /// An AAC file (ADTS), to hear it.
        #[arg(long)]
        sound: Option<PathBuf>,
        /// A JPEG photo.
        #[arg(long)]
        photo: Option<PathBuf>,
        /// See somebody every so many seconds.
        #[arg(long)]
        alert_every: Option<u64>,
    },
}

#[derive(clap::Args)]
struct Turn {
    /// What.
    action: What2,
    /// Only a group.
    #[arg(long, conflicts_with = "cameras")]
    group: Option<String>,
    /// Only the cameras of a recorder, by its identifier.
    #[arg(long, conflicts_with_all = ["cameras", "group"])]
    device: Option<String>,
    /// Only these cameras. Without them, all.
    cameras: Vec<CameraId>,
}

#[derive(Clone, Copy, ValueEnum)]
enum UserAction {
    /// Let somebody in.
    Add,
    /// Give somebody another password.
    Password,
    /// Let somebody in no more.
    Remove,
}

#[derive(Clone, Copy, ValueEnum)]
enum What2 {
    /// The siren, now.
    Siren,
    /// The spotlight, now.
    Spotlight,
    /// The siren when something is seen.
    SirenOnAlarm,
    /// The e-mails.
    Email,
    /// The notifications of the maker's app.
    Push,
    /// Recording.
    Recording,
    /// Neither looking nor listening.
    Privacy,
    /// The buzzer of the recorder when something is seen.
    Buzzer,
    /// Leaving videos and photos in an FTP server.
    Ftp,
}

impl From<What2> for Action {
    fn from(w: What2) -> Self {
        match w {
            What2::Siren => Self::Siren,
            What2::Spotlight => Self::Spotlight,
            What2::SirenOnAlarm => Self::SirenOnAlarm,
            What2::Email => Self::Email,
            What2::Push => Self::Push,
            What2::Recording => Self::Recording,
            What2::Privacy => Self::Privacy,
            What2::Buzzer => Self::Buzzer,
            What2::Ftp => Self::Ftp,
        }
    }
}

fn show_settings(answer: Response) {
    let Response::Settings(all) = answer else { return };
    for s in all {
        let can = match s.kind {
            Kind::OnOff => "0 or 1".to_owned(),
            Kind::Range(from, to) | Kind::Number(from, to) => format!("{from} to {to}"),
            Kind::Choice(all) => all.join(", "),
            Kind::Text => "text".to_owned(),
            Kind::Secret => "a password: what it has is not told".to_owned(),
        };
        println!("{}.{} = {}  ({can})", s.section, s.id, s.value);
    }
}

/// Threads only cost memory: what this does fits in one, and in another for the encryption.
#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    let filter =
        tracing_subscriber::EnvFilter::try_from_env("CAMGROVE_LOG").unwrap_or_else(|_| "warn,camgrove=info".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).init();
    if let Err(e) = run(Cli::parse()).await {
        eprintln!("camgrove: {e}");
        std::process::exit(1);
    }
}

fn settings() -> PathBuf {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let folder = if cfg!(windows) {
        var("APPDATA")
    } else {
        var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))
    };
    folder.unwrap_or_default().join("camgrove/hub.json")
}

async fn ask(home: &Home, request: Request) -> Result<Response> {
    match home.ask(request).await {
        Response::Problem(p) => Err(p.into()),
        other => Ok(other),
    }
}

async fn run(cli: Cli) -> Result {
    if let What::Demo { .. } = cli.what {
        return demo(cli.what).await;
    }
    if let What::Find = cli.what {
        discover().await.iter().for_each(|a| println!("{a}"));
        return Ok(());
    }
    let store = || Store::new(cli.config.clone().unwrap_or_else(settings), None);
    let home = match &cli.hub {
        Some(link) => Home::Hub(Remote::start(link.parse().map_err(|_| "that is not the link of a hub")?)?),
        None => Home::Here(Fleet::start(store())?),
    };
    match cli.what {
        What::Hub { listen, address, pair, mail } => {
            let Home::Here(fleet) = home else { return Err("a hub cannot be the app of another".into()) };
            let mail = match mail {
                Some(at) => Some(Mail::bind(fleet.clone(), &at).await?),
                None => None,
            };
            let hub = Hub::bind(fleet, &listen).await?;
            let name = pair.or_else(|| hub.phones().is_empty().then(|| "first".to_owned()));
            if let Some(name) = name {
                let link = hub.pair(&name, &address)?.to_string();
                println!(
                    "{}\nOpen this in the app of \"{name}\". Whoever has it can see the cameras.\n{link}",
                    qr(&link)?
                );
            }
            eprintln!("Listening on {listen}. Ctrl+C to stop.");
            let mail = async {
                match mail {
                    Some(m) => m.serve().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                () = hub.serve() => {}
                () = mail => {}
                _ = tokio::signal::ctrl_c() => {}
            }
        }
        What::Add { host, port, user } => {
            let password = password(&user, &host)?;
            ask(&home, Request::AddDevice(Login { host, port, user, password })).await?;
            list(&home).await?;
        }
        What::Remove { device } => drop(ask(&home, Request::RemoveDevice(device)).await?),
        What::List => list(&home).await?,
        What::Group { name, cameras } => drop(ask(&home, Request::SetGroup(name, cameras)).await?),
        What::LeaveOut { action, cameras } => drop(ask(&home, Request::SetLeftOut(action.into(), cameras)).await?),
        What::On(t) => turn(&home, t, true).await?,
        What::Off(t) => turn(&home, t, false).await?,
        What::General { device: Some(device), action: Some(action), off } => {
            drop(ask(&home, Request::SetGeneral(device, action.into(), !off)).await?);
        }
        What::General { .. } => {
            if let Response::General(all) = ask(&home, Request::General).await? {
                for (device, switches) in all {
                    for (action, on) in switches {
                        println!("{device}  {action:?}: {}", if on { "on" } else { "off" });
                    }
                }
            }
        }
        What::Record { camera, seconds } => drop(ask(&home, Request::RecordNow(camera, seconds)).await?),
        What::Patrol { camera, id: Some(id), stop } => drop(ask(&home, Request::Patrol(camera, id, !stop)).await?),
        What::Patrol { camera, .. } => {
            if let Response::Patrols(all) = ask(&home, Request::Patrols(camera)).await? {
                all.iter().for_each(|p| println!("{}  {}{}", p.id, p.name, if p.going { "  (now)" } else { "" }));
            }
        }
        What::Users { device, what: Some(what), name: Some(name), admin } => {
            let change = match what {
                UserAction::Add => {
                    let password = password(&name, &device)?;
                    UserChange::Add(User { name, admin }, password)
                }
                UserAction::Password => {
                    let password = password(&name, &device)?;
                    UserChange::Password(name, password)
                }
                UserAction::Remove => UserChange::Remove(name),
            };
            drop(ask(&home, Request::ChangeUser(device, change)).await?);
        }
        What::Users { device, .. } => {
            if let Response::Users(all) = ask(&home, Request::Users(device)).await? {
                all.iter().for_each(|u| println!("{}{}", u.name, if u.admin { "  (can change it all)" } else { "" }));
            }
        }
        What::Anywhere { device, off } => drop(ask(&home, Request::Anywhere(device, !off)).await?),
        What::MailHere { camera } => drop(ask(&home, Request::MailHere(camera)).await?),
        What::Photo { camera, file, second } => {
            let quality = if second { Quality::Second } else { Quality::Main };
            if let Response::Photo(p) = ask(&home, Request::Photo(camera, quality)).await? {
                std::fs::write(file, p)?;
            }
        }
        What::Quality { camera, seconds, save } => quality(&home, camera, Duration::from_secs(seconds), save).await?,
        What::Watch => {
            let mut news = home.news();
            while let Ok(n) = news.recv().await {
                match n {
                    News::Alert(a) => println!("{}: {}", a.name, a.seen.join(", ")),
                    News::Hub(Some(p)) => println!("The hub: {p}"),
                    _ => {}
                }
            }
        }
        What::Settings { camera, name: Some(name), value: Some(value) } => {
            drop(ask(&home, Request::Set(camera, name, value)).await?);
        }
        What::Settings { camera, .. } => {
            show_settings(ask(&home, Request::Settings(camera)).await?);
        }
        What::Device { device, change } if change.is_empty() => {
            show_settings(ask(&home, Request::DeviceSettings(device)).await?);
        }
        What::Device { device, change } => {
            let one = |c: &String| c.split_once('=').map(|(name, value)| (name.to_owned(), value.to_owned()));
            let change: Option<Vec<_>> = change.iter().map(one).collect();
            ask(&home, Request::SetDevice(device, change.ok_or("it is written name=value")?)).await?;
        }
        What::Detection { camera, copy_to, .. } if !copy_to.is_empty() => {
            done(ask(&home, Request::CopyDetection(camera, Target::These(copy_to))).await?)?;
        }
        What::Detection { camera, kind, sensitivity, seconds, zone, .. } => {
            let Response::Detectors(all) = ask(&home, Request::Detectors(camera.clone())).await? else { return Ok(()) };
            let mut ours = all.into_iter().filter(|d| kind.as_ref().is_none_or(|k| *k == d.kind)).peekable();
            ours.peek().ok_or("it does not look for that")?;
            for mut d in ours {
                if sensitivity.is_some() || seconds.is_some() {
                    d.sensitivity = sensitivity.unwrap_or(d.sensitivity);
                    d.seconds = seconds.or(d.seconds);
                    ask(&home, Request::SetDetector(camera.clone(), d.clone())).await?;
                }
                let seconds = d.seconds.map(|s| format!(", {s} seconds")).unwrap_or_default();
                println!("{}: sensitivity {} of {}{seconds}", d.kind, d.sensitivity, d.most);
                if let Some(z) = d.zone.filter(|_| zone) {
                    draw(&z.cells, z.columns as usize);
                }
            }
        }
        What::Hidden { camera, areas, off, none } => {
            let Response::Hidden(mut hidden) = ask(&home, Request::Hidden(camera.clone())).await? else {
                return Ok(());
            };
            if off || none || !areas.is_empty() {
                hidden.on = !off && !none;
                if none || !areas.is_empty() {
                    hidden.areas = areas;
                }
                ask(&home, Request::SetHidden(camera, hidden.clone())).await?;
            }
            println!("{}, {} of {}", if hidden.on { "covered" } else { "in sight" }, hidden.areas.len(), hidden.most);
            for a in hidden.areas {
                let [x, y, w, h] = [a.x, a.y, a.width, a.height].map(|n| f32::from(n) / 10.0);
                println!("  {x},{y},{w},{h}");
            }
        }
        What::Plans { camera } => {
            if let Response::Plans(all) = ask(&home, Request::Plans(camera)).await? {
                for p in all {
                    println!("{}, {}:", p.task, p.kind);
                    draw(&p.hours, 24);
                }
            }
        }
        What::Disks { device, format: Some(number), .. } => {
            drop(ask(&home, Request::Format(device, number)).await?);
        }
        What::Disks { device, .. } => {
            if let Response::Disks(all) = ask(&home, Request::Disks(device)).await? {
                for d in all {
                    let state = if d.ready { "" } else { "  (it cannot be used)" };
                    println!("{}  {} GB free of {}{state}", d.number, d.free / 1000, d.size / 1000);
                }
            }
        }
        What::TryEmail { device } => drop(ask(&home, Request::TryEmail(device)).await?),
        What::Rename { device, name } => drop(ask(&home, Request::Rename(device, name)).await?),
        What::Hide { camera, back } => drop(ask(&home, Request::Hide(camera, !back)).await?),
        What::Health { camera } => {
            if let Response::Health(h) = ask(&home, Request::Health(camera)).await? {
                println!("{h:?}");
            }
        }
        What::Recordings { camera, date } => recordings(&home, camera, &date).await?,
        What::Clip { camera, start, end, file, small } => {
            let quality = if small { Quality::Sub } else { Quality::Main };
            let mut playing = home.play(&camera, (start, end), quality).await?;
            let mut clip = Mp4::new(std::io::BufWriter::new(std::fs::File::create(file)?));
            while let Some(piece) = playing.recv().await {
                clip.push(&piece)?;
            }
            clip.finish()?;
        }
        What::Mode { name } => done(ask(&home, Request::Mode(name)).await?)?,
        What::Reboot { device } => drop(ask(&home, Request::Maintain(device, Maintenance::Reboot)).await?),
        What::Clock { device } => drop(ask(&home, Request::Maintain(device, Maintenance::SetClock)).await?),
        What::Find | What::Demo { .. } => unreachable!("done before"),
    }
    Ok(())
}

fn password(user: &str, of: &str) -> Result<String> {
    if let Ok(p) = std::env::var("CAMGROVE_PASSWORD") {
        return Ok(p);
    }
    eprint!("Password of {user} in {of} (it will be seen): ");
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

fn qr(text: &str) -> Result<String> {
    use qrcode::render::unicode::Dense1x2;
    let code = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::L)?;
    // Terminals are dark: the light parts are the ones drawn.
    Ok(code.render().dark_color(Dense1x2::Dark).light_color(Dense1x2::Light).build())
}

async fn list(home: &Home) -> Result {
    // What is on also waits for the cameras that are connecting.
    let Response::Switches(on) = ask(home, Request::Switches(Target::All)).await? else { return Ok(()) };
    let Response::Home(info) = ask(home, Request::Home).await? else { return Ok(()) };
    for d in &info.devices {
        let state = d.problem.map_or_else(|| format!("{} {}", d.model, d.firmware), |p| p.to_string());
        println!("{}  {} ({}): {state}", d.id, d.name, d.host);
        for c in info.cameras.iter().filter(|c| c.id.device == d.id) {
            let on: Vec<_> = on.get(&c.id).into_iter().flatten().filter(|(_, on)| **on).collect();
            let on: Vec<_> = on.iter().map(|(a, _)| format!("{a:?}")).collect();
            println!("  {}  {}  [{}]", c.id, c.name, on.join(", "));
        }
    }
    for (name, cameras) in &info.groups {
        let cameras: Vec<_> = cameras.iter().map(CameraId::to_string).collect();
        println!("group {name}: {}", cameras.join(" "));
    }
    Ok(())
}

/// A table of `0` and `1`.
fn draw(cells: &str, columns: usize) {
    for row in cells.as_bytes().chunks(columns.max(1)) {
        println!("  {}", row.iter().map(|c| if *c == b'1' { '#' } else { '.' }).collect::<String>());
    }
}

async fn turn(home: &Home, turn: Turn, on: bool) -> Result {
    let to = match (turn.group, turn.device, turn.cameras) {
        (Some(g), ..) => Target::Group(g),
        (_, Some(d), _) => Target::Device(d),
        (.., c) if !c.is_empty() => Target::These(c),
        _ => Target::All,
    };
    done(ask(home, Request::Do { action: turn.action.into(), on, to }).await?)
}

async fn recordings(home: &Home, camera: CameraId, date: &str) -> Result {
    let parts: Vec<u16> = date.split('-').map(str::parse).collect::<std::result::Result<_, _>>()?;
    let small = |n: u16| u8::try_from(n);
    match parts[..] {
        [y, m] => {
            if let Response::Days(days) = ask(home, Request::Days(camera, y, small(m)?)).await? {
                println!("{}", days.iter().map(u8::to_string).collect::<Vec<_>>().join(" "));
            }
        }
        [y, m, d] => {
            let request = Request::Recordings(camera, (y, small(m)?, small(d)?), Quality::Main);
            if let Response::Recordings(day) = ask(home, request).await? {
                for (title, all) in [("files", day.files), ("events", day.events)] {
                    println!("{title}:");
                    all.iter().for_each(|(a, b, seen)| println!("  {a} {b} {}", seen.join(", ")));
                }
            }
        }
        _ => return Err("the date is like 2026-12 or 2026-12-26".into()),
    }
    Ok(())
}

fn done(response: Response) -> Result {
    let Response::Done(done) = response else { return Ok(()) };
    for (id, problem) in &done {
        println!("{id}: {}", problem.map_or_else(|| "done".to_owned(), |p| p.to_string()));
    }
    match done.values().flatten().count() {
        0 => Ok(()),
        n => Err(format!("{n} of {} could not", done.len()).into()),
    }
}

async fn quality(home: &Home, camera: CameraId, time: Duration, save: Option<PathBuf>) -> Result {
    if let Response::Encodings(e) = ask(home, Request::Encodings(camera.clone())).await? {
        for (name, set) in [("main", e.main), ("sub", e.sub)] {
            if let Some(s) = set {
                println!("{name} is set to {}x{} {:?}, {} fps, {} kbit/s", s.width, s.height, s.codec, s.fps, s.kbps);
            }
        }
    }
    for (name, quality) in [("main", Quality::Main), ("sub", Quality::Sub)] {
        let mut file = match &save {
            Some(p) if quality == Quality::Main => {
                let mp4 = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4"));
                Some((mp4, Mp4::new(std::fs::File::create(p)?), std::fs::OpenOptions::new().append(true).open(p)?))
            }
            _ => None,
        };
        let mut live = home.live(&camera, quality).await?;
        let mut meter = Meter::default();
        let end = tokio::time::Instant::now() + time;
        while let Ok(Some(piece)) = tokio::time::timeout_at(end, live.recv()).await {
            meter.see(&piece);
            match (&mut file, &piece) {
                (Some((true, mp4, _)), _) => mp4.push(&piece)?,
                (Some((false, _, plain)), Media::Video { data, .. }) => plain.write_all(data)?,
                _ => {}
            }
        }
        if let Some((true, mp4, _)) = file {
            mp4.finish()?;
        }
        let m = meter.measured();
        let codec = m.codec.map_or_else(|| "nothing".to_owned(), |c| format!("{c:?}"));
        let audio = if m.audio { "with sound" } else { "without sound" };
        println!("{name} really is {}x{} {codec}, {:.1} fps, {} kbit/s, {audio}", m.width, m.height, m.fps, m.kbps);
    }
    Ok(())
}

async fn demo(what: What) -> Result {
    let What::Demo { port, listen, video, size, fps, sound, photo, alert_every } = what else { return Ok(()) };
    let mut model = Model::default();
    if let Some(path) = video {
        let (codec, pictures) = Model::pictures(&std::fs::read(path)?).ok_or("that is not H.264 nor H.265")?;
        (model.codec, model.video) = (codec, pictures.into());
        let (w, h) = size.split_once('x').ok_or("the size is like 1920x1080")?;
        (model.size, model.fps) = ((w.parse()?, h.parse()?), fps);
    }
    if let Some(path) = sound {
        model.sound = Model::adts(&std::fs::read(path)?).into();
    }
    if let Some(path) = photo {
        model.photo = std::fs::read(path)?.into();
    }
    let mut mocks = Vec::new();
    // A camera alone and two recorders, with room for more. In the second one a camera is not connected.
    for (i, (name, channels)) in [("Gate", 1), ("Yard", 3), ("Barn", 3)].into_iter().enumerate() {
        let vacant = u8::from(i > 0);
        let model = Model { name: name.into(), channels: channels + vacant, vacant, ..model.clone() };
        let mock = Mock::start(&format!("{listen}:{}", port + i as u16), model).await?;
        if name == "Barn" {
            mock.plug(1, false);
        }
        println!("{name}: {listen}:{}, with {channels} cameras. admin / secret", mock.port);
        mocks.push(mock);
    }
    let mut tick = tokio::time::interval(Duration::from_secs(alert_every.unwrap_or(3600).max(1)));
    tick.tick().await;
    loop {
        tokio::select! {
            _ = tick.tick() => mocks.iter().for_each(|m| m.see(0, "MD", "people")),
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
    }
}

/// Four hundredths of the picture.
fn area(text: &str) -> std::result::Result<Area, String> {
    let all: Vec<f32> =
        text.split(',').filter_map(|n| n.trim().parse().ok()).filter(|n| (0.0..=100.0).contains(n)).collect();
    let [x, y, width, height] = all[..] else { return Err("it is four hundredths, as in 0,0,25,50".into()) };
    let [x, y, width, height] = [x, y, width, height].map(|n| (n * 10.0).round() as u16);
    Ok(Area { x, y, width, height })
}
