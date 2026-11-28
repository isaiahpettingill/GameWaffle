use crate::{Error, relay, request_file};
use sdl3::{
    EventPump, VideoSubsystem,
    event::Event,
    keyboard::{Mod, Scancode},
    mouse::MouseButton,
    pixels::Color,
    render::{Canvas, FRect},
    sys::render::SDL_LOGICAL_PRESENTATION_LETTERBOX,
    video::Window,
};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    time::Duration,
};

const WIDTH: u32 = 440;
const HEIGHT: u32 = 330;
const ROW_HEIGHT: f32 = 36.;
const SERVERS_PER_PAGE: usize = 5;
const GAMES_PER_PAGE: usize = 5;

enum ResultMessage {
    SignedIn(relay::Server, Vec<relay::Listing>),
    Games(Vec<relay::Listing>),
    Playing(relay::Active),
}
enum Page {
    Servers,
    Address,
    Code,
    Games,
}
#[derive(Clone, Copy)]
enum Action {
    Server(usize),
    Add,
    Edit,
    Submit,
    Paste,
    Browser,
    Remove,
    Host,
    ChooseFile,
    Join(usize),
    Refresh,
    Previous,
    Next,
    Back,
}
struct Row {
    action: Action,
    label: String,
    area: FRect,
}
struct Lobby {
    page: Page,
    server_index: Option<usize>,
    server: Option<relay::Server>,
    servers: Vec<String>,
    settings: Option<PathBuf>,
    games: Vec<relay::Listing>,
    cartridge: Option<PathBuf>,
    input: String,
    notice: String,
    busy: Option<Receiver<Result<ResultMessage, String>>>,
    focus: usize,
    offset: usize,
}

fn plain(text: &str, len: usize) -> String {
    text.chars()
        .take(len)
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '?'
            }
        })
        .collect()
}

impl Lobby {
    fn new(cartridge: Option<PathBuf>) -> Self {
        let settings = sdl3::filesystem::get_pref_path("GameWaffle", "Player")
            .ok()
            .map(|path| path.join("relay-servers.json"));
        let servers = settings
            .as_ref()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
            .unwrap_or_default()
            .into_iter()
            .take(64)
            .filter_map(|address| relay::origin(&address).ok())
            .collect();
        Self {
            page: Page::Servers,
            servers,
            settings,
            cartridge,
            server_index: None,
            server: None,
            games: Vec::new(),
            input: String::new(),
            notice: String::new(),
            busy: None,
            focus: 0,
            offset: 0,
        }
    }

    fn page(&mut self, page: Page) {
        self.page = page;
        self.focus = 0;
        self.offset = 0;
        self.notice.clear();
    }

    fn save(&mut self) {
        let result = self
            .settings
            .as_ref()
            .ok_or("Could not find the settings folder")
            .and_then(|path| {
                let bytes =
                    serde_json::to_vec(&self.servers).map_err(|_| "Could not encode servers")?;
                std::fs::write(path, bytes).map_err(|_| "Could not save servers")
            });
        if let Err(error) = result {
            self.notice = error.into();
        }
    }

    fn task(
        &mut self,
        notice: &str,
        operation: impl FnOnce() -> Result<ResultMessage, Error> + Send + 'static,
    ) {
        if self.busy.is_some() {
            return;
        }
        self.notice = notice.into();
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new()
            .name("gamewaffle-lobby".into())
            .spawn(move || {
                let _ = tx.send(operation().map_err(|error| error.to_string()));
            }) {
            Ok(_) => self.busy = Some(rx),
            Err(error) => self.notice = error.to_string(),
        }
    }

    fn read_task(&mut self) -> Option<relay::Active> {
        let result = match self.busy.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("Relay request ended unexpectedly".into()),
        };
        self.busy = None;
        self.notice.clear();
        match result {
            Ok(ResultMessage::SignedIn(server, games)) => {
                self.server = Some(server);
                self.games = games;
                self.page(Page::Games);
            }
            Ok(ResultMessage::Games(games)) => {
                self.games = games;
                self.offset = 0;
                self.focus = 0;
            }
            Ok(ResultMessage::Playing(active)) => return Some(active),
            Err(error) => self.notice = error,
        }
        None
    }

    fn select(&mut self, index: usize) -> Result<(), Error> {
        self.server = Some(relay::Server::new(&self.servers[index])?);
        self.server_index = Some(index);
        self.input.clear();
        self.page(Page::Code);
        Ok(())
    }

    fn sign_in(&mut self) {
        let Some(server) = self.server.clone() else {
            return;
        };
        let code = self.input.trim().to_owned();
        if code.len() != 32
            || !code
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        {
            self.notice = "Paste the full sign-in code from your browser.".into();
            return;
        }
        self.task("Signing in...", move || {
            let server = server.sign_in(&code)?;
            let games = server.games()?;
            Ok(ResultMessage::SignedIn(server, games))
        });
    }

    fn run_action(
        &mut self,
        action: Action,
        video: &VideoSubsystem,
        window: &Window,
        files: &Sender<PathBuf>,
    ) -> Result<bool, Error> {
        if matches!(action, Action::Back) {
            if matches!(self.page, Page::Servers) {
                return Ok(false);
            }
            if self.busy.is_none() {
                video.text_input().stop(window);
                self.input.clear();
                self.page(Page::Servers);
            }
            return Ok(true);
        }
        if self.busy.is_some() {
            return Ok(true);
        }
        match action {
            Action::Server(index) => self.select(index)?,
            Action::Add => {
                self.input.clear();
                self.page(Page::Address);
                video.text_input().start(window);
            }
            Action::Edit => video.text_input().start(window),
            Action::Paste => self.paste(video)?,
            Action::Submit => {
                if matches!(self.page, Page::Address) {
                    let address = relay::origin(&self.input)?;
                    let index = if let Some(index) =
                        self.servers.iter().position(|server| server == &address)
                    {
                        index
                    } else {
                        if self.servers.len() == 64 {
                            return Err("Remove a saved server before adding another".into());
                        }
                        self.servers.push(address);
                        self.servers.len() - 1
                    };
                    self.select(index)?;
                    self.save();
                } else {
                    self.sign_in();
                }
                video.text_input().stop(window);
            }
            Action::Browser => {
                if let Some(server) = &self.server {
                    sdl3::url::open_url(&server.login_url())?;
                }
            }
            Action::Remove => {
                if let Some(index) = self.server_index.take() {
                    self.servers.remove(index);
                    self.server = None;
                    self.page(Page::Servers);
                    self.save();
                }
            }
            Action::Host => {
                if let (Some(server), Some(path)) = (self.server.clone(), self.cartridge.clone()) {
                    self.task("Opening cartridge and starting your game...", move || {
                        server.host(&path).map(ResultMessage::Playing)
                    });
                }
            }
            Action::Join(index) => {
                if let Some(server) = self.server.clone() {
                    let path = self.cartridge.clone();
                    let game = self.games[index].clone();
                    let notice = if game.shareable {
                        "Checking or downloading cartridge..."
                    } else {
                        "Checking your local cartridge..."
                    };
                    self.task(notice, move || {
                        server
                            .join(&game, path.as_deref())
                            .map(ResultMessage::Playing)
                    });
                }
            }
            Action::Refresh => {
                if let Some(server) = self.server.clone() {
                    self.task("Refreshing games...", move || {
                        server.games().map(ResultMessage::Games)
                    });
                }
            }
            Action::ChooseFile => request_file(window, files)?,
            Action::Previous => {
                self.offset = self.offset.saturating_sub(self.page_size());
                self.focus = 0;
            }
            Action::Next => {
                self.offset += self.page_size();
                self.focus = 0;
            }
            Action::Back => unreachable!(),
        }
        Ok(true)
    }

    fn paste(&mut self, video: &VideoSubsystem) -> Result<(), Error> {
        self.input = video
            .clipboard()
            .clipboard_text()?
            .trim()
            .chars()
            .take(2048)
            .collect();
        Ok(())
    }

    fn page_size(&self) -> usize {
        if matches!(self.page, Page::Games) {
            GAMES_PER_PAGE
        } else {
            SERVERS_PER_PAGE
        }
    }

    fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut row = |action, label: String, y| {
            rows.push(Row {
                action,
                label,
                area: FRect::new(16., y, 408., ROW_HEIGHT),
            })
        };
        match self.page {
            Page::Servers => {
                for (index, address) in self
                    .servers
                    .iter()
                    .enumerate()
                    .skip(self.offset)
                    .take(SERVERS_PER_PAGE)
                {
                    row(
                        Action::Server(index),
                        address.clone(),
                        62. + (index - self.offset) as f32 * 39.,
                    );
                }
            }
            Page::Address | Page::Code => {
                row(
                    Action::Edit,
                    if self.input.is_empty() {
                        if matches!(self.page, Page::Address) {
                            "https://relay.example.org".into()
                        } else {
                            "Enter code".into()
                        }
                    } else {
                        self.input.clone()
                    },
                    94.,
                );
                row(Action::Paste, "Paste".into(), 138.);
                row(
                    Action::Submit,
                    if matches!(self.page, Page::Address) {
                        "Save server".into()
                    } else {
                        "Sign in".into()
                    },
                    182.,
                );
                if matches!(self.page, Page::Code) {
                    row(Action::Browser, "Open sign-in page".into(), 226.);
                }
            }
            Page::Games => {
                for (index, game) in self
                    .games
                    .iter()
                    .enumerate()
                    .skip(self.offset)
                    .take(GAMES_PER_PAGE)
                {
                    let suffix = if game.players >= game.capacity {
                        "full"
                    } else if game.shareable {
                        "download"
                    } else {
                        "local file"
                    };
                    row(
                        Action::Join(index),
                        format!(
                            "{}  {}/{}  {}",
                            plain(&game.name, 27),
                            game.players,
                            game.capacity,
                            suffix
                        ),
                        62. + (index - self.offset) as f32 * 39.,
                    );
                }
            }
        }
        let mut footer = |action, label: &str, x, width| {
            rows.push(Row {
                action,
                label: label.into(),
                area: FRect::new(x, 263., width, 39.),
            })
        };
        footer(
            Action::Back,
            if matches!(self.page, Page::Servers) {
                "Close"
            } else {
                "Back"
            },
            16.,
            50.,
        );
        match self.page {
            Page::Servers => footer(Action::Add, "Add server", 72., 100.),
            Page::Code => footer(Action::Remove, "Remove", 72., 78.),
            Page::Games => {
                footer(Action::Refresh, "Refresh", 72., 75.);
                if self.cartridge.is_some() {
                    footer(Action::Host, "Host", 153., 55.);
                }
                if !cfg!(target_os = "android") {
                    footer(Action::ChooseFile, "Choose file", 214., 105.);
                }
            }
            _ => {}
        }
        if matches!(self.page, Page::Games | Page::Servers) {
            let count = if matches!(self.page, Page::Games) {
                self.games.len()
            } else {
                self.servers.len()
            };
            if self.offset > 0 {
                footer(Action::Previous, "<", 353., 32.);
            }
            if self.offset + self.page_size() < count {
                footer(Action::Next, ">", 392., 32.);
            }
        }
        rows
    }

    fn draw(&self, canvas: &mut Canvas<Window>, rows: &[Row]) -> Result<(), Error> {
        canvas.set_draw_color(Color::RGB(22, 22, 35));
        canvas.clear();
        canvas.set_draw_color(Color::RGB(225, 196, 255));
        let title = match self.page {
            Page::Servers => "Online play",
            Page::Address => "Add a relay server",
            Page::Code => "Sign in to the relay",
            Page::Games => "Join a game",
        };
        canvas.draw_debug_text(title, (16., 15.))?;
        canvas.set_draw_color(Color::RGB(193, 188, 219));
        let subtitle = match self.page {
            Page::Servers => "Choose a saved server or add one.",
            Page::Address => "Enter the server's HTTPS address.",
            Page::Code => "Open sign-in, then paste your one-time code.",
            Page::Games => "Select a game to join.",
        };
        canvas.draw_debug_text(subtitle, (16., 36.))?;
        if matches!(self.page, Page::Games) {
            if self.games.is_empty() {
                canvas.draw_debug_text("No active games on this server.", (16., 78.))?;
            }
            if self.focus
                < self
                    .games
                    .len()
                    .saturating_sub(self.offset)
                    .min(GAMES_PER_PAGE)
            {
                let game = &self.games[self.offset + self.focus];
                canvas
                    .draw_debug_text(&plain(&format!("Hosted by {}", game.host), 50), (16., 52.))?;
            }
        }
        for (index, row) in rows.iter().enumerate() {
            canvas.set_draw_color(if index == self.focus {
                Color::RGB(78, 59, 112)
            } else {
                Color::RGB(42, 38, 64)
            });
            canvas.fill_rect(row.area)?;
            canvas.set_draw_color(Color::RGB(243, 231, 255));
            let count = ((row.area.w - 12.) / 8.) as usize;
            let label = if matches!(row.action, Action::Edit)
                && !self.input.is_empty()
                && self.input.len() > count
            {
                let tail = self.input.chars().rev().take(count).collect::<Vec<_>>();
                tail.into_iter().rev().collect::<String>()
            } else {
                row.label.clone()
            };
            canvas.draw_debug_text(
                &plain(&label, count),
                (row.area.x + 6., row.area.y + row.area.h / 2. - 4.),
            )?;
        }
        canvas.set_draw_color(Color::RGB(255, 202, 150));
        let notice = if !self.notice.is_empty() {
            self.notice.clone()
        } else if matches!(self.page, Page::Games) {
            self.cartridge
                .as_ref()
                .and_then(|path| path.file_name())
                .map(|name| format!("Cartridge: {}", name.to_string_lossy()))
                .unwrap_or_else(|| "Open a cartridge first to host or join a private game.".into())
        } else {
            String::new()
        };
        let notice = plain(&notice, 100);
        let (line, rest) = notice.split_at(notice.len().min(50));
        canvas.draw_debug_text(line, (16., 306.))?;
        canvas.draw_debug_text(rest, (16., 317.))?;
        canvas.present();
        Ok(())
    }
}

pub enum Outcome {
    Playing(relay::Active, Option<PathBuf>),
    Back(Option<PathBuf>),
    Quit,
}

pub fn open(
    canvas: &mut Canvas<Window>,
    pump: &mut EventPump,
    video: &VideoSubsystem,
    local: Option<PathBuf>,
    notice: &str,
) -> Result<Outcome, Error> {
    let mut lobby = Lobby::new(local);
    lobby.notice = notice.to_owned();
    let (sender, files) = mpsc::channel();
    canvas.set_logical_size(WIDTH, HEIGHT, SDL_LOGICAL_PRESENTATION_LETTERBOX)?;
    loop {
        if let Some(active) = lobby.read_task() {
            video.text_input().stop(canvas.window());
            return Ok(Outcome::Playing(active, lobby.cartridge));
        }
        for path in files.try_iter() {
            lobby.cartridge = Some(path);
            lobby.notice.clear();
        }
        for event in pump.poll_iter() {
            let rows = lobby.rows();
            lobby.focus = lobby.focus.min(rows.len().saturating_sub(1));
            let action = match event {
                Event::Quit { .. } => return Ok(Outcome::Quit),
                Event::TextInput { text, .. }
                    if lobby.busy.is_none() && matches!(lobby.page, Page::Address | Page::Code) =>
                {
                    if lobby.input.len() + text.len() <= 2048 {
                        lobby.input.push_str(&text);
                    }
                    None
                }
                Event::KeyDown {
                    scancode: Some(key),
                    keymod,
                    ..
                } => match key {
                    Scancode::Backspace if lobby.busy.is_none() => {
                        lobby.input.pop();
                        None
                    }
                    Scancode::V
                        if lobby.busy.is_none()
                            && keymod.intersects(
                                Mod::LCTRLMOD | Mod::RCTRLMOD | Mod::LGUIMOD | Mod::RGUIMOD,
                            )
                            && matches!(lobby.page, Page::Address | Page::Code) =>
                    {
                        Some(Action::Paste)
                    }
                    Scancode::Escape | Scancode::F7 => Some(Action::Back),
                    Scancode::Up | Scancode::Down | Scancode::Tab => {
                        lobby.focus = if key == Scancode::Up {
                            (lobby.focus + rows.len() - 1) % rows.len()
                        } else {
                            (lobby.focus + 1) % rows.len()
                        };
                        None
                    }
                    Scancode::Return | Scancode::KpEnter => {
                        if matches!(lobby.page, Page::Address | Page::Code)
                            && !lobby.input.is_empty()
                            && matches!(rows[lobby.focus].action, Action::Edit)
                        {
                            Some(Action::Submit)
                        } else {
                            Some(rows[lobby.focus].action)
                        }
                    }
                    _ => None,
                },
                Event::MouseButtonDown {
                    which,
                    x,
                    y,
                    mouse_btn: MouseButton::Left,
                    ..
                } if which != u32::MAX => pointer(canvas, &rows, x, y).map(|index| {
                    lobby.focus = index;
                    rows[index].action
                }),
                Event::FingerDown { x, y, .. } => {
                    let (w, h) = canvas.window().size();
                    pointer(canvas, &rows, x * w as f32, y * h as f32).map(|index| {
                        lobby.focus = index;
                        rows[index].action
                    })
                }
                Event::DropFile { filename, .. } if lobby.busy.is_none() => {
                    lobby.cartridge = Some(filename.into());
                    lobby.notice.clear();
                    None
                }
                _ => None,
            };
            if let Some(action) = action {
                match lobby.run_action(action, video, canvas.window(), &sender) {
                    Ok(true) => {}
                    Ok(false) => {
                        video.text_input().stop(canvas.window());
                        return Ok(Outcome::Back(lobby.cartridge));
                    }
                    Err(error) => lobby.notice = error.to_string(),
                }
            }
        }
        lobby.draw(canvas, &lobby.rows())?;
        std::thread::sleep(Duration::from_millis(16));
    }
}

fn pointer(canvas: &Canvas<Window>, rows: &[Row], x: f32, y: f32) -> Option<usize> {
    let (mut rx, mut ry) = (0., 0.);
    if !unsafe {
        sdl3::sys::render::SDL_RenderCoordinatesFromWindow(canvas.raw(), x, y, &mut rx, &mut ry)
    } {
        return None;
    }
    rows.iter().position(|row| {
        rx >= row.area.x
            && ry >= row.area.y
            && rx < row.area.x + row.area.w
            && ry < row.area.y + row.area.h
    })
}
