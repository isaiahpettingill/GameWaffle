mod gradient;
mod lan;
mod mapping;
mod media;
mod relay;
mod relay_lobby;
mod recording;
mod shaders;
#[cfg(feature = "libretro")]
mod retro;
mod sound;
mod split;

use gamewaffle_runtime::{Input, RoomShader, Runtime, ShaderKind, color_profile::ColorProfile, viewport, viewport_zoom};
use media::Media;
use sdl3::{
    dialog::{DialogFileFilter, show_open_file_dialog},
    event::{Event, WindowEvent},
    gamepad::{Axis, Button, Gamepad},
    keyboard::Scancode as Key,
    pixels::{Color, FColor, PixelFormat},
    render::{BlendMode, Canvas, FPoint, FRect, Texture, Vertex, VertexIndices},
    video::Window,
};
use std::{
    collections::{BTreeMap, VecDeque},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};
type Error = Box<dyn std::error::Error>;
const TICK: Duration = Duration::from_nanos(16_666_667);
const MAX_CATCH_UP: u32 = 3;
const UPDATE_BUDGET: Duration = Duration::from_millis(8);
const MAX_CACHED_ATLASES: usize = 3;
const ATLAS_CACHE_BYTES: usize = 64 * 1024 * 1024;

struct RoomTexture<'a> {
    room: String,
    texture: Texture<'a>,
    bytes: usize,
}

fn active_track<'a>(setting: &'a Option<String>, default: &'a Option<String>) -> Option<&'a str> {
    setting
        .as_deref()
        .or(default.as_deref())
        .filter(|track| !track.is_empty())
}

struct Game {
    runtime: Runtime,
    media: Media,
    resume: Option<ResumeSave>,
}
impl Game {
    fn open(path: &Path, connected: u8, gamepads: Option<u8>, window: [u32; 2], seed: Option<u32>, resume: bool, room: Option<&str>) -> Result<Self, Error> {
        let mut bytes = Vec::new();
        sdl3::iostream::IOStream::from_file(path, "rb")?
            .take(256 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        let mut game = Self::from_cartridge(&bytes, connected, gamepads, window, seed, room)?;
        if resume {
            let directory = sdl3::filesystem::get_pref_path("GameWaffle", "Player")?.join("resume");
            let path = directory.join(format!("{}.sav", relay::cartridge_hash(&bytes)));
            let saved = ResumeSave { path, due: Instant::now() + ResumeSave::INTERVAL };
            if let Err(error) = saved.restore(&mut game.runtime) {
                eprintln!("Could not resume game: {error}");
            }
            game.resume = Some(saved);
        }
        Ok(game)
    }
    fn from_cartridge(bytes: &[u8], connected: u8, gamepads: Option<u8>, window: [u32; 2], seed: Option<u32>, room: Option<&str>) -> Result<Self, Error> {
        std::hint::black_box(
            b"GAMEWAFFLE_CARTRIDGE_3\0GAMEWAFFLE_RUNTIME_ABI_3\0GAMEWAFFLE_RUNTIME_ABI_4\0GAMEWAFFLE_RUNTIME_ABI_5\0GAMEWAFFLE_RUNTIME_ABI_6\0GAMEWAFFLE_RUNTIME_ABI_7\0GAMEWAFFLE_RUNTIME_ABI_8\0GAMEWAFFLE_RUNTIME_ABI_9\0GAMEWAFFLE_RUNTIME_ABI_10\0GAMEWAFFLE_RUNTIME_ABI_11\0GAMEWAFFLE_RUNTIME_ABI_12\0GAMEWAFFLE_RUNTIME_ABI_13\0GAMEWAFFLE_RUNTIME_ABI_14\0GAMEWAFFLE_RUNTIME_ABI_15\0GAMEWAFFLE_RUNTIME_ABI_16\0GAMEWAFFLE_RUNTIME_ABI_17\0GAMEWAFFLE_RUNTIME_ABI_18\0GAMEWAFFLE_RUNTIME_ABI_19\0GAMEWAFFLE_RUNTIME_ABI_20\0GAMEWAFFLE_RUNTIME_ABI_21\0GAMEWAFFLE_RUNTIME_ABI_22\0GAMEWAFFLE_RUNTIME_ABI_23\0GAMEWAFFLE_RUNTIME_ABI_24\0GAMEWAFFLE_RUNTIME_ABI_25\0GAMEWAFFLE_RUNTIME_ABI_26\0GAMEWAFFLE_RUNTIME_ABI_27\0GAMEWAFFLE_RUNTIME_ABI_28\0GAMEWAFFLE_RUNTIME_ABI_29\0GAMEWAFFLE_RUNTIME_ABI_30\0GAMEWAFFLE_RUNTIME_ABI_31\0GAMEWAFFLE_RUNTIME_ABI_32\0GAMEWAFFLE_RUNTIME_ABI_33\0GAMEWAFFLE_RUNTIME_ABI_34\0GAMEWAFFLE_RUNTIME_ABI_35\0GAMEWAFFLE_RUNTIME_ABI_36\0GAMEWAFFLE_RUNTIME_ABI_37\0GAMEWAFFLE_RUNTIME_ABI_38\0GAMEWAFFLE_RUNTIME_ABI_39\0GAMEWAFFLE_RUNTIME_ABI_40\0GAMEWAFFLE_RUNTIME_ABI_41\0GAMEWAFFLE_RUNTIME_ABI_42\0GAMEWAFFLE_RUNTIME_ABI_43\0GAMEWAFFLE_RUNTIME_ABI_44\0GAMEWAFFLE_RUNTIME_ABI_45\0GAMEWAFFLE_RUNTIME_ABI_46\0GAMEWAFFLE_RUNTIME_ABI_47\0GAMEWAFFLE_RUNTIME_ABI_48\0GAMEWAFFLE_NATIVE_PLAYTEST_1\0",
        );
        let seed = match seed {
            Some(seed) => seed,
            None => std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.subsec_nanos(),
        };
        let runtime = Runtime::from_cartridge_seeded(bytes, room.map(str::to_owned), connected, gamepads, window[0], window[1], seed)?;
        Self::with_media(runtime, bytes)
    }

    fn from_relay(bytes: &[u8], seed: u32) -> Result<Self, Error> {
        let runtime = Runtime::from_network_cartridge(bytes, 1, seed)?;
        Self::with_media(runtime, bytes)
    }

    fn with_media(runtime: Runtime, bytes: &[u8]) -> Result<Self, Error> {
        let media = Media::read(&bytes[..bytes.len() - gamewaffle_runtime::cartridge::SIGNATURE_SIZE])?;
        for name in media.rooms.keys() {
            if !media.atlases.contains_key(name) {
                return Err(format!("Missing atlas for {name}").into());
            }
        }
        Ok(Self { runtime, media, resume: None })
    }

    fn autosave(&mut self, immediate: bool) {
        if let Some(save) = &mut self.resume && let Err(error) = save.checkpoint(&self.runtime, immediate) {
            eprintln!("Could not save game for resume: {error}");
        }
    }
}

const BUTTONS: [Button; 8] = [
    Button::DPadUp,
    Button::DPadDown,
    Button::DPadLeft,
    Button::DPadRight,
    Button::South,
    Button::East,
    Button::West,
    Button::Start,
];
const KEYS: [[Key; 2]; 8] = [
    [Key::Up, Key::W],
    [Key::Down, Key::S],
    [Key::Left, Key::A],
    [Key::Right, Key::D],
    [Key::Z, Key::Semicolon],
    [Key::X, Key::Apostrophe],
    [Key::C, Key::Space],
    [Key::Return, Key::Return],
];

fn button_mask(keys: [bool; 8]) -> u8 {
    keys.into_iter().enumerate().fold(0, |mask, (index, down)| mask | (u8::from(down) << index))
}

fn buttons(keys: [bool; 8]) -> Input {
    let [up, down, left, right, a, b, x, menu] = keys;
    Input {
        up,
        down,
        left,
        right,
        a,
        b,
        x,
        menu,
    }
}

struct PlayerLayout {
    extent: [u32; 2],
    game_x: f32,
    buttons: [FRect; 10],
    toolbar: [FRect; 4],
    debug_y: f32,
}

const DEBUG_PANEL_HEIGHT: u32 = 64;

impl PlayerLayout {
    fn new([width, height]: [u32; 2], touch: bool, debug_outside: bool) -> Self {
        let control_width = if touch { width.max(240) } else { width };
        let size = ((height as f32 * 0.17).min(control_width as f32 * 0.125))
            .clamp(16., 54.).round() as u32;
        let size_f = size as f32;
        let toolbar_y = height as f32 + 2.;
        let y = toolbar_y + size_f + 4.;
        let right = control_width as f32 - size_f * 3. - 5.;
        let rect = |x, y| FRect::new(x, y, size_f - 1., size_f - 1.);
        let toolbar = |index: u32| {
            let left = index * control_width / 5;
            let right = (index + 1) * control_width / 5;
            FRect::new((left + 2) as f32, toolbar_y, (right - left - 4) as f32, size_f - 1.)
        };
        let base_height = height + if touch { size * 4 + 10 } else { 0 };
        let debug_y = if debug_outside { base_height } else { height.saturating_sub(DEBUG_PANEL_HEIGHT) } as f32;
        let button_width = (control_width / 4).min(56);
        Self {
            extent: [control_width, base_height + if debug_outside { DEBUG_PANEL_HEIGHT } else { 0 }],
            debug_y,
            game_x: (control_width - width) as f32 / 2.,
            buttons: [
                rect(5. + size_f, y),
                rect(5. + size_f, y + size_f * 2.),
                rect(5., y + size_f),
                rect(5. + size_f * 2., y + size_f),
                rect(right, y + size_f * 1.4),
                rect(right + size_f, y + size_f * 1.7),
                rect(right + size_f * 2., y + size_f * 2.),
                toolbar(2), toolbar(1), toolbar(0),
            ],
            toolbar: std::array::from_fn(|index| {
                let left = index as u32 * button_width;
                FRect::new((left + 2) as f32, debug_y + 3., button_width.saturating_sub(4) as f32, 14.)
            }),
        }
    }
}

#[derive(Default)]
struct PlayerDebug {
    previous: Option<Instant>,
    elapsed: Duration,
    frames: u32,
    peak: Duration,
    timing: String,
    errors: VecDeque<String>,
}

impl PlayerDebug {
    fn frame(&mut self, presented: Instant) {
        if let Some(previous) = self.previous.replace(presented) {
            let interval = presented.duration_since(previous);
            self.elapsed += interval;
            self.frames += 1;
            self.peak = self.peak.max(interval);
            if self.elapsed >= Duration::from_millis(500) {
                self.timing = format!("FPS {:.1}   Peak {:.1} ms",
                    f64::from(self.frames) / self.elapsed.as_secs_f64(),
                    self.peak.as_secs_f64() * 1000.);
                self.elapsed = Duration::ZERO;
                self.frames = 0;
                self.peak = Duration::ZERO;
            }
        }
    }

    fn collect_errors(&mut self, events: &[gamewaffle_runtime::RuntimeEvent]) {
        for event in events {
            if let gamewaffle_runtime::RuntimeEvent::ScriptError { actor, event, message } = event {
                let text = format!("Script {actor}/{event}: {message}");
                if self.errors.back() != Some(&text) {
                    self.errors.push_back(text);
                    if self.errors.len() > 3 {
                        self.errors.pop_front();
                    }
                }
            }
        }
    }

    fn draw(&self, canvas: &mut Canvas<Window>, top: f32, width: u32, connected: u8, status: &str) -> Result<(), Error> {
        let columns = (width.saturating_sub(16) as usize / 8).max(1);
        let mut messages = Vec::new();
        let limit = 2;
        for text in std::iter::once(status).chain(self.errors.iter().rev().map(String::as_str)) {
            let mut remaining = text.chars().filter(|c| !c.is_control()).peekable();
            while messages.len() < limit && remaining.peek().is_some() {
                messages.push(remaining.by_ref().take(columns).collect::<String>());
            }
            if messages.len() == limit { break; }
        }
        let top = top + 16.;
        canvas.set_draw_color(Color::RGB(183, 211, 248));
        canvas.draw_debug_text(if self.timing.is_empty() { "FPS ..." } else { &self.timing }, (8., top + 4.))?;
        let mut players = String::from("Players:");
        for slot in 0..4 {
            if connected & (1 << slot) != 0 {
                players.push_str(&format!(" P{}", slot + 1));
            }
        }
        if connected == 0 {
            players.push_str(" None");
        }
        canvas.draw_debug_text(&players, (8., top + 14.))?;
        canvas.set_draw_color(Color::RGB(255, 163, 153));
        for (row, line) in messages.iter().enumerate() {
            canvas.draw_debug_text(line, (8., top + 24. + row as f32 * 10.))?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn touch_controls_fit_below_the_game() {
    for display in [[128, 128], [320, 240], [512, 288]] {
        assert_eq!(PlayerLayout::new(display, false, false).extent, display);
        let layout = PlayerLayout::new(display, true, false);
        let [width, height] = layout.extent;
        assert!(layout.game_x >= 0. && layout.game_x + display[0] as f32 <= width as f32);
        for (index, rect) in layout.buttons.iter().enumerate() {
            assert!(rect.y >= display[1] as f32 && rect.y + rect.h <= height as f32);
            assert!(rect.x >= 0. && rect.x + rect.w <= width as f32);
            for other in &layout.buttons[..index] {
                assert!(rect.x + rect.w <= other.x || other.x + other.w <= rect.x
                    || rect.y + rect.h <= other.y || other.y + other.h <= rect.y);
            }
        }
        assert!(layout.toolbar.iter().all(|rect| rect.y >= 0. && rect.y + rect.h <= display[1] as f32));
    }
}

fn touch_button(canvas: &Canvas<Window>, display: [u32; 2], outside: bool, x: f32, y: f32) -> Option<usize> {
    control_at(canvas, display, true, outside, x, y, false)
}

fn window_output_size(canvas: &Canvas<Window>) -> Result<(u32, u32), Error> {
    let (mut width, mut height) = (0, 0);
    if !unsafe { sdl3::sys::render::SDL_GetRenderOutputSize(canvas.raw(), &mut width, &mut height) } {
        return Err(sdl3::get_error().into());
    }
    Ok((width as u32, height as u32))
}

fn control_at(canvas: &Canvas<Window>, display: [u32; 2], touch: bool, outside: bool, x: f32, y: f32, toolbar: bool) -> Option<usize> {
    let layout = PlayerLayout::new(display, touch, outside);
    let (w, h) = window_output_size(canvas).ok()?;
    let [width, height] = layout.extent;
    let scale = presentation_scale(layout.extent, [w, h]);
    let scale = if scale >= 1. { scale.floor() } else { scale };
    if scale <= 0. { return None; }
    let lx = (x * w as f32 - (w as f32 - width as f32 * scale) / 2.) / scale;
    let ly = (y * h as f32 - (h as f32 - height as f32 * scale) / 2.) / scale;
    let controls: &[FRect] = if toolbar { &layout.toolbar } else { &layout.buttons };
    controls.iter().position(|r| lx >= r.x && lx < r.x + r.w && ly >= r.y && ly < r.y + r.h)
}

fn show_touch_controls(available: bool, override_visibility: Option<bool>, controllers: &[Gamepad]) -> bool {
    !cfg!(target_os = "android") && override_visibility.unwrap_or_else(|| {
        // SDL tracks hot-plugged keyboards on the event thread.
        available && !unsafe { sdl3::sys::keyboard::SDL_HasKeyboard() }
            && !controllers.iter().any(Gamepad::connected)
    })
}

fn presentation_scale([width, height]: [u32; 2], [available_w, available_h]: [u32; 2]) -> f32 {
    (available_w as f32 / width as f32).min(available_h as f32 / height as f32)
}

fn fit_debug_panel(
    canvas: &mut Canvas<Window>, display: [u32; 2], touch: bool,
) -> (bool, Option<(u32, u32)>) {
    let Ok((width, height)) = window_output_size(canvas) else { return (false, None) };
    let base = PlayerLayout::new(display, touch, false).extent;
    let panel = PlayerLayout::new(display, touch, true).extent;
    let scale = presentation_scale(base, [width, height]);
    let scale = if scale >= 1. { scale.floor() } else { scale };
    let needed = (panel[1] as f32 * scale).ceil() as u32;
    if needed <= height {
        return (true, None);
    }
    let window = canvas.window_mut();
    if height == 0 || window.is_maximized() || window.fullscreen_state() != sdl3::video::FullscreenType::Off {
        return (false, None);
    }
    let (w, h) = window.size();
    let expanded = (f64::from(needed) * f64::from(h) / f64::from(height)).ceil() as u32;
    if window.get_display().and_then(|display| display.get_usable_bounds())
        .is_ok_and(|bounds| expanded > bounds.height())
    {
        return (false, None);
    }
    if window.set_size(w, expanded).is_ok() {
        (true, Some((h, expanded)))
    } else {
        (false, None)
    }
}

/// Pixel display gaps depend only on the output geometry, so the scene can stay on the GPU.
fn draw_pixel_gaps<T: sdl3::render::RenderTarget>(
    canvas: &mut Canvas<T>, area: FRect, [columns, rows]: [u32; 2],
    pitch: u32, background: [u8; 3], rects: &mut Vec<FRect>,
) -> Result<(), Error> {
    if pitch < 3 {
        return Ok(());
    }
    let cell_w = area.w / columns as f32;
    let cell_h = area.h / rows as f32;
    let gap_w = cell_w / pitch as f32;
    let gap_h = cell_h / pitch as f32;
    rects.clear();
    rects.extend((1..=columns).map(|column| FRect::new(
        area.x + cell_w * column as f32 - gap_w, area.y, gap_w, area.h,
    )));
    rects.extend((1..=rows).map(|row| FRect::new(
        area.x, area.y + cell_h * row as f32 - gap_h, area.w, gap_h,
    )));
    canvas.set_draw_color(Color::RGB(background[0], background[1], background[2]));
    canvas.fill_rects(rects)?;
    Ok(())
}

#[cfg(test)]
#[test]
fn pixel_grid_matches_composited_cells() {
    let source = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
    let background = [24, 15, 9];
    for pitch in [2, 3, 5] {
        let edge = 2 * pitch;
        let mut canvas = sdl3::surface::Surface::new(edge, edge, PixelFormat::RGBA32).unwrap()
            .into_canvas().unwrap();
        let creator = canvas.texture_creator();
        let mut scene = creator.create_texture_streaming(PixelFormat::RGBA32, 2, 2).unwrap();
        scene.update(None, &source, 8).unwrap();
        scene.set_scale_mode(sdl3::render::ScaleMode::Nearest);
        let area = FRect::new(0., 0., edge as f32, edge as f32);
        canvas.copy(&scene, None, area).unwrap();
        draw_pixel_gaps(&mut canvas, area, [2, 2], pitch, background, &mut Vec::new()).unwrap();
        canvas.present();
        let mut expected = vec![0; edge as usize * edge as usize * 4];
        gamewaffle_runtime::display_cells::DisplayCells::Pixel.draw(
            ColorProfile::Original, background, pitch as usize, &source, [2, 2], 8, &mut expected, edge as usize * 4,
        );
        canvas.surface().with_lock(|pixels| assert_eq!(pixels, expected));
    }
}

fn direct_touch(id: sdl3::sys::touch::SDL_TouchID) -> bool {
    use sdl3::sys::touch::{SDL_GetTouchDeviceType, SDL_TOUCH_DEVICE_DIRECT};
    unsafe { SDL_GetTouchDeviceType(id) == SDL_TOUCH_DEVICE_DIRECT }
}

fn fit_frame([width, height]: [u32; 2], [display_w, display_h]: [u32; 2]) -> [u32; 4] {
    let w = display_w.min(display_h * width / height).max(1);
    let h = display_h.min(display_w * height / width).max(1);
    [(display_w - w) / 2, (display_h - h) / 2, w, h]
}

fn request_file(window: &Window, sender: &mpsc::Sender<PathBuf>) -> Result<(), Error> {
    let tx = sender.clone();
    show_open_file_dialog(
        &[DialogFileFilter {
            name: "GameWaffle cartridge",
            pattern: "waffle",
        }],
        None::<&Path>,
        false,
        window,
        Box::new(move |paths, _| {
            if let Ok(paths) = paths
                && let Some(path) = paths.into_iter().next()
            {
                let _ = tx.send(path);
            }
        }),
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn scene_origin(
    game: &Game,
    snapshot: &gamewaffle_runtime::Snapshot<'_>,
    view: [u32; 4],
    focus: Option<[f32; 2]>,
) -> [i32; 2] {
    let room = &game.media.rooms[snapshot.room];
    let source = &game.media.atlases[snapshot.room];
    let [vx, vy, w, h] = view;
    if snapshot.room_settings.scroll_distance.is_some() {
        return [snapshot.viewport[0], snapshot.viewport[1]];
    }
    let focus = focus.or(snapshot.focus);
    let seam = |edge: &str, name: &str, horizontal: bool| {
        if snapshot.loop_axes[usize::from(!horizontal)] {
            let axis = usize::from(!horizontal);
            let side = if matches!(edge, "left" | "up") { -1 } else { 1 };
            if snapshot.room_settings.loop_camera_entry.is_some_and(|entry| entry[axis] == side) {
                return 0;
            }
            return if horizontal { w } else { h };
        }
        if room.seams.get(edge) != Some(&true) {
            return 0;
        }
        source.rect(name).map_or(0, |rect| {
            if horizontal {
                rect.width()
            } else {
                rect.height()
            }
        })
    };
    let axis = |base: u32, size: u32, extent: u32, focus: Option<f32>, before: u32, after: u32| {
        let half = size / 2;
        let origin = focus.map_or(i64::from(base), |f| {
            ((f + 0.5).floor() as i64).saturating_sub(i64::from(half))
        });
        origin.clamp(
            -i64::from(half.min(before)),
            i64::from(extent.saturating_sub(size) + (size - half).min(after)),
        ) as i32
    };
    let x = axis(
        vx,
        w,
        room.width,
        focus.map(|p| p[0]),
        seam("left", "seam/left", true),
        seam("right", "seam/right", true),
    );
    let y = axis(
        vy,
        h,
        snapshot.room_settings.camera_height.unwrap_or_else(|| room.camera_height()),
        focus.map(|p| p[1]),
        seam("up", "seam/up", false),
        if snapshot.room_settings.camera_height.or(room.camera_height).is_none_or(|height| height >= room.height) {
            seam("down", "seam/down", false)
        } else {
            0
        },
    );
    [x, y]
}

fn ink(profile: ColorProfile, rgb: [u8; 3]) -> Color {
    let [r, g, b] = profile.rgb(rgb);
    Color::RGB(r, g, b)
}

fn draw_background<T: sdl3::render::RenderTarget>(
    canvas: &mut Canvas<T>, game: &Game, snapshot: &gamewaffle_runtime::Snapshot<'_>, atlas: &Texture<'_>,
    [x, y]: [i32; 2], [w, h]: [u32; 2], gradient: Option<gradient::View<'_, '_>>,
) -> Result<(), Error> {
    let room = &game.media.rooms[snapshot.room];
    let source = &game.media.atlases[snapshot.room];
    let settings = snapshot.room_settings;
    let screen = FRect::new(0., 0., w as f32, h as f32);
    if let Some((gradient, crop)) = gradient {
        canvas.copy(gradient, crop, screen)?;
    } else {
        let color = settings.background.as_deref().unwrap_or(&room.background);
        let rgb = gamewaffle_runtime::gradient::rgb(color).unwrap_or([23, 24, 41]);
        let [r, g, b] = game.media.color_profile.background(rgb);
        canvas.set_draw_color(Color::RGB(r, g, b));
        canvas.clear();
    }
    let image = settings.background_image.as_deref().filter(|path| !path.is_empty()).map(|path| media::Layer {
        image: format!("room/background/{path}"), layer: 0,
        x: 0, y: 0, width: Some(room.width), height: Some(room.height), parallax: settings.background_scroll,
    });
    let backdrop = if settings.background_image.is_some() { image.as_ref() } else {
        room.baked.iter().find(|layer| layer.image == "room/background")
    };
    if let Some(layer) = backdrop && let Some(rect) = source.rect(&layer.image) {
        let scroll = layer.parallax.unwrap_or(1.);
        let [left, top, scale] = settings.background_transform.unwrap_or([0., 0., 1.]);
        let dest = FRect::new(
            layer.x as f32 + left - x as f32 * scroll, layer.y as f32 + top - y as f32 * scroll,
            (layer.width.unwrap_or(rect.width()) as f32 * scroll + w as f32 * (1. - scroll)) * scale,
            (layer.height.unwrap_or(rect.height()) as f32 * scroll + h as f32 * (1. - scroll)) * scale,
        );
        for [dx, dy] in gamewaffle_runtime::loop_offsets(snapshot.loop_axes, room.width as f32, room.height as f32) {
            if scroll == 0. && (dx != 0. || dy != 0.) { continue; }
            let copy = FRect::new(dest.x + dx * scroll, dest.y + dy * scroll, dest.w, dest.h);
            canvas.copy(atlas, rect, game.media.art_mode().snap_art(rect, copy))?;
        }
    }
    for sprite in snapshot.background_sprites.values() {
        if let Some(rect) = source.rect(sprite.image) {
            let scale = u32::from(sprite.scale);
            let [left, top] = sprite.offset;
            let dest = FRect::new(
                (left as f32 - x as f32 * sprite.parallax).round(),
                (top as f32 - y as f32 * sprite.parallax).round(),
                (rect.width() * scale) as f32, (rect.height() * scale) as f32,
            );
            for [dx, dy] in gamewaffle_runtime::loop_offsets(snapshot.loop_axes, room.width as f32, room.height as f32) {
                if sprite.parallax == 0. && (dx != 0. || dy != 0.) { continue; }
                let copy = FRect::new(dest.x + dx * sprite.parallax, dest.y + dy * sprite.parallax, dest.w, dest.h);
                canvas.copy(atlas, rect, game.media.art_mode().snap_art(rect, copy))?;
            }
        }
    }
    draw_shape_pass(canvas, snapshot.shapes.iter().filter(|shape| shape.style.background), [x as f32, y as f32], game.media.color_profile)
}

fn draw_world<T: sdl3::render::RenderTarget>(
    canvas: &mut Canvas<T>,
    game: &Game,
    snapshot: &gamewaffle_runtime::Snapshot<'_>,
    atlas: &mut Texture<'_>,
    [x, y]: [i32; 2],
    [w, h]: [u32; 2],
    rectangles: &mut Vec<FRect>,
    gradient: Option<gradient::View<'_, '_>>,
    background_effects: Option<(&shaders::Pipeline, &mut shaders::Targets<'_>)>,
) -> Result<(), Error> {
    let room = &game.media.rooms[snapshot.room];
    let source = &game.media.atlases[snapshot.room];
    if let Some((pipeline, targets)) = background_effects {
        pipeline.draw(canvas, targets, &game.media.shaders, &snapshot.room_settings.background_shaders,
            snapshot.tick, FRect::new(0., 0., w as f32, h as f32), Some(([x, y], [room.width, room.height])), |canvas| {
                draw_background(canvas, game, snapshot, atlas, [x, y], [w, h], gradient)
            })?;
    } else {
        draw_background(canvas, game, snapshot, atlas, [x, y], [w, h], gradient)?;
    }
    use gamewaffle_runtime::ShadowPlacement;
    let mode = game.media.art_mode();
    let ascii = mode == media::DisplayMode::Ascii;
    let margin = if ascii { 8. } else { 0. };
    let visible = |r: FRect| r.x < w as f32 + margin && r.y < h as f32 + margin
        && r.x + r.w > -margin && r.y + r.h > -margin;
    let on_screen = |[left, top, width, height]: [f32; 4]| {
        visible(FRect::new(left - x as f32, top - y as f32, width, height))
    };
    let y_sort = snapshot.room_settings.y_sort.unwrap_or(room.y_sort);
    let actors = if snapshot.loop_axes.contains(&true) {
        std::borrow::Cow::Owned(gamewaffle_runtime::loop_offsets(snapshot.loop_axes, room.width as f32, room.height as f32)
            .flat_map(|[dx, dy]| snapshot.actors.iter().cloned().map(move |mut actor| {
                actor.x += dx;
                actor.y += dy;
                if let Some(shadow) = &mut actor.shadow { shadow.rect[0] += dx; shadow.rect[1] += dy; }
                if let Some(bar) = &mut actor.health_bar { bar.rect[0] += dx; bar.rect[1] += dy; }
                actor
            })).collect())
    } else { std::borrow::Cow::Borrowed(snapshot.actors.as_slice()) };
    let mut entries: Vec<_> = room
        .baked
        .iter()
        .filter(|layer| layer.image != "room/background")
        .map(|layer| (layer.layer, 0, 0., Some(layer), None, None))
        .chain(actors.iter().filter_map(|actor| {
            actor
                .shadow
                .as_ref()
                .filter(|shadow| shadow.style.placement == ShadowPlacement::Ground && on_screen(shadow.rect))
                .map(|_| (actor.layer, 1, 0., None, Some(actor), None))
        }))
        .chain(actors.iter().filter_map(|actor| {
            // Leave a pixel for the same final rounding used by draw below.
            let sprite = [actor.x - actor.width / 2. - 1., actor.y - actor.height / 2. - 1.,
                actor.width + 2., actor.height + 2.];
            let shadow = actor.shadow.as_ref().is_some_and(|shadow|
                shadow.style.placement == ShadowPlacement::Behind && on_screen(shadow.rect));
            if !shadow && !on_screen(sprite) { return None; }
            Some((
                actor.layer,
                2,
                if y_sort && actor.image.starts_with("sprite/")
                {
                    actor.y + actor.height / 2.
                } else {
                    0.
                },
                None,
                Some(actor),
                None,
            ))
        }))
        .chain(snapshot.shapes.iter().filter_map(|shape| {
            let style = shape.style;
            style.z.filter(|_| !style.hud && !style.background)
                .map(|z| (z, 3, 0., None, None, Some(shape)))
        }))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.total_cmp(&b.2)));
    let mut entries = entries.into_iter().peekable();
    while let Some((_, order, _, layer, actor, shape)) = entries.next() {
        if let Some(shape) = shape {
            let batch = std::iter::once(shape).chain(std::iter::from_fn(|| {
                entries.peek()?.5?;
                entries.next()?.5
            }));
            draw_shapes(canvas, batch, [x as f32, y as f32], game.media.color_profile)?;
            continue;
        }
        if let Some(layer) = layer {
            if let Some(r) = source.rect(&layer.image) {
                let scroll = layer.parallax.unwrap_or(1.0);
                let dest = FRect::new(
                    layer.x as f32 - x as f32 * scroll,
                    layer.y as f32 - y as f32 * scroll,
                    layer.width.unwrap_or(r.width()) as f32 * scroll + w as f32 * (1.0 - scroll),
                    layer.height.unwrap_or(r.height()) as f32 * scroll + h as f32 * (1.0 - scroll),
                );
                for [dx, dy] in gamewaffle_runtime::loop_offsets(snapshot.loop_axes, room.width as f32, room.height as f32) {
                    if scroll == 0. && (dx != 0. || dy != 0.) { continue; }
                    let dest = mode.snap_art(r, FRect::new(dest.x + dx * scroll, dest.y + dy * scroll, dest.w, dest.h));
                    if visible(dest) {
                        canvas.copy(atlas, r, dest)?;
                    }
                }
            }
        } else if let Some(actor) = actor {
            let shadow = actor.shadow.as_ref().map(|shadow| {
                let [left, top, width, height] = shadow.rect;
                let dest = FRect::new(left - x as f32, top - y as f32, width, height);
                let alpha = (u16::from(shadow.style.opacity) * 255 / 100) as u8;
                (shadow.style.placement, dest, alpha)
            });
            if order == 1 {
                if let Some((_, dest, alpha)) = shadow.filter(|(_, dest, _)| visible(*dest)) {
                    rectangles.clear();
                    let ry = dest.h / 2.;
                    let cy = dest.y + ry;
                    let cx = dest.x + dest.w / 2.;
                    for y in dest.y.floor() as i32..(dest.y + dest.h).ceil() as i32 {
                        let ratio = (y as f32 + 0.5 - cy) / ry;
                        let half_width = dest.w / 2. * (1. - ratio * ratio).max(0.).sqrt();
                        if half_width > 0. {
                            rectangles.push(FRect::new(
                                cx - half_width,
                                y as f32,
                                2. * half_width,
                                1.,
                            ));
                        }
                    }
                    let blend = canvas.blend_mode();
                    canvas.set_blend_mode(BlendMode::Blend);
                    canvas.set_draw_color(Color::RGBA(0, 0, 0, alpha));
                    let result = canvas.fill_rects(rectangles);
                    canvas.set_blend_mode(blend);
                    result?;
                }
                continue;
            }
            let sprite_origin = |center: f32, size: f32| {
                if actor.angle == 0. { (center - size / 2.).round() }
                else { center.round() - size / 2. }
            };
            let dest = FRect::new(
                sprite_origin(actor.x, actor.width) - x as f32,
                sprite_origin(actor.y, actor.height) - y as f32,
                actor.width,
                actor.height,
            );
            if let Some(r) = source.rect(actor.image) {
                let dest = mode.snap_art(r, dest);
                let copy_sprite = |canvas: &mut Canvas<T>, atlas: &Texture<'_>, dest| {
                    if ascii || actor.angle == 0. && actor.facing >= 0. && !actor.flip_y {
                        return canvas.copy(atlas, r, dest);
                    }
                    canvas.copy_ex(
                        atlas,
                        r,
                        dest,
                        f64::from(actor.angle.to_degrees()),
                        None,
                        actor.facing < 0.,
                        actor.flip_y,
                    )
                };
                if let Some((ShadowPlacement::Behind, shadow, alpha)) =
                    shadow.filter(|(_, shadow, _)| !ascii && visible(*shadow))
                {
                    let previous_alpha = atlas.alpha_mod();
                    let (red, green, blue) = atlas.color_mod();
                    atlas.set_alpha_mod(alpha);
                    atlas.set_color_mod(0, 0, 0);
                    let result = copy_sprite(canvas, atlas, shadow);
                    atlas.set_color_mod(red, green, blue);
                    atlas.set_alpha_mod(previous_alpha);
                    result?;
                }
                if visible(dest) {
                    copy_sprite(canvas, atlas, dest)?;
                }
            } else if visible(dest) {
                canvas.set_draw_color(ink(game.media.color_profile, [255, 200, 117]));
                canvas.fill_rect(FRect::new(
                    actor.x - x as f32 - 2.,
                    actor.y - y as f32 - 2.,
                    4.,
                    4.,
                ))?;
            }
        }
    }
    for batch in snapshot.particles {
        if batch.points.is_empty() {
            continue;
        }
        let rgb = batch.color;
        canvas.set_draw_color(ink(game.media.color_profile, [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]));
        rectangles.clear();
        rectangles.extend(batch.points.iter().map(|p| {
            FRect::new(
                (i32::from(p[0]) - x) as f32,
                (i32::from(p[1]) - y) as f32,
                batch.size as f32,
                batch.size as f32,
            )
        }));
        canvas.fill_rects(rectangles)?;
    }
    let color = |rgb: u32| ink(game.media.color_profile, [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]);
    for bar in snapshot
        .actors
        .iter()
        .filter_map(|actor| actor.health_bar.as_ref())
    {
        let [left, top, width, height] = bar.rect;
        let track = FRect::new(left - x as f32, top - y as f32, width, height);
        if !visible(track) {
            continue;
        }
        canvas.set_draw_color(color(bar.style.track));
        canvas.fill_rect(track)?;
        let filled = ((width - 2.) * bar.fraction).round();
        if filled > 0. {
            canvas.set_draw_color(color(bar.style.fill));
            canvas.fill_rect(FRect::new(track.x + 1., track.y + 1., filled, height - 2.))?;
        }
    }
    Ok(())
}

fn draw_minimap<T: sdl3::render::RenderTarget>(
    canvas: &mut Canvas<T>,
    map: &media::Minimap,
    snapshot: &gamewaffle_runtime::Snapshot<'_>,
    width: u32,
    height: u32,
    profile: ColorProfile,
) -> Result<(), Error> {
    let mode = snapshot.game_settings.minimap.as_deref().unwrap_or(&map.mode);
    if mode == "off" { return Ok(()); }
    let visible = |name: &str| {
        mode == "world" || snapshot.explored.is_some_and(|rooms| rooms.contains(name))
    };
    let bounds = map.rooms.iter().filter(|(name, _)| visible(name)).fold(
        None::<[i32; 4]>,
        |bounds, (_, room)| {
            let [x, y, w, h] = *room;
            Some(match bounds {
                Some([l, t, r, b]) => [
                    i32::min(l, x),
                    i32::min(t, y),
                    i32::max(r, x + w),
                    i32::max(b, y + h),
                ],
                None => [x, y, x + w, y + h],
            })
        },
    );
    let Some([left, top, right, bottom]) = bounds else {
        return Ok(());
    };
    let scale = 3.0_f32
        .min(64.0 / (right - left).max(1) as f32)
        .min(42.0 / (bottom - top).max(1) as f32);
    let w = ((right - left) as f32 * scale).ceil();
    let h = ((bottom - top) as f32 * scale).ceil();
    let ox = width as f32 - w - 7.0;
    let oy = height as f32 - h - 7.0;
    let point = |x: f32, y: f32| {
        (
            (ox + (x - left as f32) * scale).round(),
            (oy + (y - top as f32) * scale).round(),
        )
    };
    let [r, g, b] = profile.background([26, 26, 40]);
    canvas.set_draw_color(Color::RGB(r, g, b));
    canvas.fill_rect(FRect::new(ox - 3.0, oy - 3.0, w + 6.0, h + 6.0))?;
    canvas.set_draw_color(ink(profile, [136, 138, 167]));
    for [a, b] in &map.edges {
        if !visible(a) || !visible(b) {
            continue;
        }
        let (Some(p), Some(q)) = (map.rooms.get(a), map.rooms.get(b)) else {
            continue;
        };
        let center = |r: &[i32; 4]| {
            point(
                r[0] as f32 + r[2] as f32 / 2.0,
                r[1] as f32 + r[3] as f32 / 2.0,
            )
        };
        canvas.draw_line(center(p), center(q))?;
    }
    for (id, [x, y, w, h]) in &map.rooms {
        if !visible(id) {
            continue;
        }
        let (x, y) = point(*x as f32, *y as f32);
        let rect = FRect::new(
            x,
            y,
            (*w as f32 * scale).round().max(1.0),
            (*h as f32 * scale).round().max(1.0),
        );
        canvas.set_draw_color(if id == snapshot.room {
            ink(profile, [249, 226, 175])
        } else {
            ink(profile, [41, 44, 64])
        });
        canvas.fill_rect(rect)?;
        canvas.set_draw_color(if id == snapshot.room {
            ink(profile, [255, 241, 188])
        } else {
            ink(profile, [166, 173, 200])
        });
        canvas.draw_rect(rect)?;
    }
    Ok(())
}

fn draw_shape_pass<'a, T: sdl3::render::RenderTarget>(
    canvas: &mut Canvas<T>, shapes: impl Iterator<Item = &'a gamewaffle_runtime::drawing::Shape>, offset: [f32; 2],
    profile: ColorProfile,
) -> Result<(), Error> {
    let mut ordered: Vec<_> = shapes.collect();
    if ordered.iter().any(|shape| shape.style.z.is_some()) {
        ordered.sort_by_key(|shape| shape.style.z.unwrap_or(0));
    }
    draw_shapes(canvas, ordered.into_iter(), offset, profile)
}

fn draw_shapes<'a, T: sdl3::render::RenderTarget>(
    canvas: &mut Canvas<T>, shapes: impl Iterator<Item = &'a gamewaffle_runtime::drawing::Shape>, offset: [f32; 2],
    profile: ColorProfile,
) -> Result<(), Error> {
    thread_local! { static VERTICES: std::cell::RefCell<Vec<Vertex>> = const { std::cell::RefCell::new(Vec::new()) }; }
    VERTICES.with_borrow_mut(|vertices| {
        vertices.clear();
        for &shape in shapes {
            shape.triangles(offset, |triangle, rgba| {
                let mut pixel = rgba.to_be_bytes();
                if profile != ColorProfile::Original {
                    profile.convert(&mut pixel);
                }
                let [r,g,b,a] = pixel.map(|value| f32::from(value)/255.0);
                vertices.extend(triangle.map(|[x,y]| Vertex { position: FPoint::new(x,y),
                    color: FColor::RGBA(r,g,b,a), tex_coord: FPoint::new(0.0,0.0) }));
            });
        }
        if !vertices.is_empty() {
            let blend=canvas.blend_mode();
            canvas.set_blend_mode(BlendMode::Blend);
            let rendered=canvas.render_geometry(vertices,None,VertexIndices::Sequential);
            canvas.set_blend_mode(blend);
            rendered?;
        }
        Ok(())
    })
}

struct FontPainter<'a> {
    layout: Option<&'a media::FontLayout>,
    rect: sdl3::rect::Rect,
    fallback: Option<sdl3::rect::Rect>,
    mask: Option<sdl3::rect::Rect>,
    fallback_mask: Option<sdl3::rect::Rect>,
    glyphs: &'a std::collections::BTreeMap<char, i32>,
    fallback_glyphs: &'a std::collections::BTreeMap<char, i32>,
}

impl<'a> FontPainter<'a> {
    fn select(media: &'a Media, source: &media::Atlas, name: &str) -> Option<Self> {
        let named = media.fonts.get(name).and_then(|font| {
            source
                .rect(&format!("ui/font/{name}"))
                .map(|rect| (font, rect))
        });
        let (rect, layout, glyphs) = if let Some((font, rect)) = named {
            (rect, font.layout.as_ref(), &font.glyphs)
        } else {
            (
                source.rect("ui/font")?,
                media.font_layout.as_ref(),
                &media.font_glyphs,
            )
        };
        let layout = layout.filter(|layout| {
            (1..=64).contains(&layout.width)
                && (1..=64).contains(&layout.height)
                && (1..=4096).contains(&layout.columns)
        });
        let (fallback, fallback_glyphs) = if layout.is_some() {
            (source.rect("ui/font-fallback"), &media.font_fallback_glyphs)
        } else {
            (Some(rect), glyphs)
        };
        let mask = if named.is_some() {
            source.rect(&format!("ui/font-mask/{name}"))
        } else {
            source.rect("ui/font-mask")
        };
        let fallback_mask = if layout.is_some() { source.rect("ui/font-mask-fallback") } else { mask };
        Some(Self {
            layout,
            rect,
            fallback,
            mask,
            fallback_mask,
            glyphs,
            fallback_glyphs,
        })
    }

    fn dimensions(&self) -> [u32; 2] {
        self.layout
            .map_or([6, 8], |layout| [layout.width, layout.height])
    }
}

fn paint_colored_text<T: sdl3::render::RenderTarget>(
    canvas: &mut Canvas<T>,
    atlas: &mut Texture<'_>,
    font: &FontPainter<'_>,
    line: &str,
    x: f32,
    y: f32,
    color: Option<[u8; 3]>,
) -> Result<(), Error> {
    if let Some([red, green, blue]) = color {
        atlas.set_color_mod(red, green, blue);
    }
    let result = paint_text(canvas, atlas, font, line, x, y, color.is_some());
    if color.is_some() {
        atlas.set_color_mod(255, 255, 255);
    }
    result
}

fn paint_text<T: sdl3::render::RenderTarget>(
    canvas: &mut Canvas<T>,
    atlas: &Texture<'_>,
    font: &FontPainter<'_>,
    line: &str,
    mut x: f32,
    y: f32,
    tinted: bool,
) -> Result<(), Error> {
    let [glyph_w, glyph_h] = font.dimensions();
    let layout = font.layout;
    for ch in line.chars() {
        let custom = layout.and_then(|layout| {
            let glyphs = font.glyphs;
            glyphs
                .get(&ch)
                .or_else(|| {
                    let mut upper = ch.to_uppercase();
                    let character = upper.next()?;
                    upper
                        .next()
                        .is_none()
                        .then(|| glyphs.get(&character))
                        .flatten()
                })
                .or_else(|| {
                    let mut lower = ch.to_lowercase();
                    let character = lower.next()?;
                    lower
                        .next()
                        .is_none()
                        .then(|| glyphs.get(&character))
                        .flatten()
                })
                .map(|&i| (i, glyph_w, glyph_h, layout.columns, if tinted { font.mask.unwrap_or(font.rect) } else { font.rect }))
        });
        let cell = custom.or_else(|| {
            (if tinted { font.fallback_mask.or(font.fallback) } else { font.fallback }).map(|sheet| {
                let i = if (' '..='~').contains(&ch) {
                    ch as i32 - 32
                } else {
                    font.fallback_glyphs.get(&ch).copied().unwrap_or(31)
                };
                (i, 6, 8, 16, sheet)
            })
        });
        if let Some((i, width, height, columns, sheet)) = cell
            && (0..4096).contains(&i)
        {
            let left = i as u32 % columns as u32 * width;
            let top = i as u32 / columns as u32 * height;
            if left + width <= sheet.width() && top + height <= sheet.height() {
                let glyph = sdl3::rect::Rect::new(
                    sheet.x() + left as i32,
                    sheet.y() + top as i32,
                    width,
                    height,
                );
                canvas.copy(
                    atlas,
                    glyph,
                    FRect::new(x, y, glyph_w as f32, glyph_h as f32),
                )?;
            }
        }
        x += glyph_w as f32;
    }
    Ok(())
}

fn draw_weather<T: sdl3::render::RenderTarget>(
    canvas: &mut Canvas<T>,
    shader: RoomShader,
    view: [i32; 4],
    tick: u64,
    direction: Option<f32>,
) -> Result<(), Error> {
    let rgb = match shader.kind {
        ShaderKind::Snow => [240u8, 246, 255],
        ShaderKind::Rain => [177, 213, 245],
        ShaderKind::Wind => [227, 240, 255],
        _ => return Ok(()),
    };
    let [red, green, blue] = rgb.map(|value| f32::from(value) / 255.0);
    thread_local! { static WEATHER_VERTICES: std::cell::RefCell<Vec<Vertex>> = const { std::cell::RefCell::new(Vec::new()) }; }
    WEATHER_VERTICES.with_borrow_mut(|vertices| {
        vertices.clear();
        gamewaffle_runtime::weather::weather_strokes(shader.kind, view, tick as u32, direction, shader.strength,
            |[x0, y0, x1, y1], alpha| {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let scale = 0.5 / dx.hypot(dy);
                let (nx, ny) = (-dy * scale, dx * scale);
                let a = [x0 + nx, y0 + ny];
                let b = [x0 - nx, y0 - ny];
                let c = [x1 - nx, y1 - ny];
                let d = [x1 + nx, y1 + ny];
                vertices.extend([a, b, c, a, c, d].map(|[x, y]| Vertex {
                    position: FPoint::new(x, y), color: FColor::RGBA(red, green, blue, alpha),
                    tex_coord: FPoint::new(0.0, 0.0),
                }));
            });
        if vertices.is_empty() { return Ok(()); }
        let blend = canvas.blend_mode();
        canvas.set_blend_mode(BlendMode::Blend);
        let rendered = canvas.render_geometry(vertices, None, VertexIndices::Sequential);
        canvas.set_blend_mode(blend);
        rendered?;
        Ok(())
    })
}

fn draw<T: sdl3::render::RenderTarget>(
    canvas: &mut Canvas<T>,
    game: &Game,
    snapshot: &gamewaffle_runtime::Snapshot<'_>,
    atlas: &mut Texture<'_>,
    [w, h]: [u32; 2],
    origin: [i32; 2],
    rectangles: &mut Vec<FRect>,
    ripple_target: Option<&mut Texture<'_>>,
    hd_target: Option<&mut Texture<'_>>,
    gradient: Option<gradient::View<'_, '_>>,
    room_effects: Option<(&shaders::Pipeline, &mut shaders::Targets<'_>)>,
    mut background_effects: Option<(&shaders::Pipeline, &mut shaders::Targets<'_>)>,
) -> Result<(), Error> {
    let room = &game.media.rooms[snapshot.room];
    let source = &game.media.atlases[snapshot.room];
    let override_shader = snapshot.room_settings.shader;
    let stack = snapshot.room_settings.shader_pipeline.as_deref();
    let shader = stack.is_none().then(|| override_shader.or(room.shader)).flatten();
    let hd = if stack.is_some() { 0 } else { room.hd_strength(override_shader) };
    let scene_origin = origin.map(|axis| axis as f32);
    let overlay = || snapshot.shapes.iter().filter(|shape| {
        !shape.style.hud && !shape.style.background && shape.style.z.is_none()
    });
    let rasterized = if let (Some(passes), Some((pipeline, targets))) = (stack, room_effects) {
        canvas.set_draw_color(Color::BLACK);
        canvas.clear();
        pipeline.draw(
            canvas, targets, &game.media.shaders, passes, snapshot.tick,
            FRect::new(0., 0., w as f32, h as f32), Some((origin, [room.width, room.height])),
            |target| {
                draw_world(target, game, snapshot, atlas, origin, [w, h], rectangles, gradient, background_effects.take())?;
                draw_shapes(target, overlay(), scene_origin, game.media.color_profile)
            },
        )?;
        true
    } else {
        false
    };
    if !rasterized {
        if let (Some([amplitude, wavelength, speed]), Some(scene)) =
            (room.ripple_settings(override_shader), ripple_target)
        {
            let mut result = Ok(());
            canvas.with_texture_canvas(scene, |target| {
                result = draw_world(target, game, snapshot, atlas, origin, [w, h], rectangles, gradient, background_effects.take());
            })?;
            result?;
            let mut next_row = 0;
            while next_row < h {
                let row = next_row;
                let room_row = origin[1] + row as i32;
                let band = (2 - room_row.rem_euclid(2) as u32).min(h - row);
                next_row += band;
                let phase = f64::from(room_row.div_euclid(2) * 2) / wavelength.max(1) as f64
                    + (snapshot.tick % 60) as f64 * speed as f64 / 60.;
                let shift = (amplitude as f64 * (phase * std::f64::consts::TAU).sin()).round() as i32;
                let copy = |canvas: &mut Canvas<T>, sx, sw, dx, dw| {
                    canvas.copy(
                        scene,
                        sdl3::rect::Rect::new(sx, row as i32, sw, band),
                        FRect::new(dx as f32, row as f32, dw as f32, band as f32),
                    )
                };
                copy(canvas, 0, w, shift, w)?;
                if shift > 0 {
                    copy(canvas, 0, 1, 0, shift as u32)?;
                }
                if shift < 0 {
                    copy(
                        canvas,
                        w as i32 - 1,
                        1,
                        w as i32 + shift,
                        shift.unsigned_abs(),
                    )?;
                }
            }
        } else {
            draw_world(canvas, game, snapshot, atlas, origin, [w, h], rectangles, gradient, background_effects.take())?;
        }
        let layers = shader.map_or(
            &[
                ("post/screen", "screen"),
                ("post/rows", "rows"),
                ("post/columns", "columns"),
            ][..],
            |shader| shader.kind.masks(),
        );
        if stack.is_none() && !layers.is_empty() && shader.is_none_or(|shader| shader.strength > 0) {
            if let Some(shader) = shader {
                atlas.set_alpha_mod((u16::from(shader.strength) * 255 / 100) as u8);
            }
            let overlays = (|| -> Result<(), Error> {
                for (key, layer) in layers {
                    if let Some(mut rect) = source.rect(key) {
                        if *layer == "rows" {
                            rect.set_height(h);
                        }
                        if *layer == "columns" {
                            rect.set_width(w);
                        }
                        let dest = if shader.is_some_and(|pass| matches!(pass.kind, ShaderKind::Fog | ShaderKind::Volumetric | ShaderKind::LensFlare)) {
                            FRect::new(-scene_origin[0], -scene_origin[1], room.width as f32, room.height as f32)
                        } else {
                            FRect::new(0., 0., w as f32, h as f32)
                        };
                        canvas.copy(atlas, rect, dest)?;
                    }
                }
                Ok(())
            })();
            if shader.is_some() {
                atlas.set_alpha_mod(255);
            }
            overlays?;
        }
        if let Some(shader) = shader {
            let direction = if shader.kind == ShaderKind::Wind {
                snapshot.room_settings.wind_direction
            } else {
                snapshot.room_settings.weather_direction
            };
            draw_weather(canvas, shader, [origin[0], origin[1], w as i32, h as i32], snapshot.tick, direction)?;
        }
        draw_shapes(canvas, overlay(), scene_origin, game.media.color_profile)?;
    }
    if let Some(texture) = hd_target {
        let raw = canvas.read_pixels(sdl3::rect::Rect::new(0, 0, w, h))?;
        let surface = if raw.pixel_format() == PixelFormat::RGBA32 {
            raw
        } else {
            raw.convert_format(PixelFormat::RGBA32)?
        };
        surface.with_lock(|pixels| {
            texture.with_lock(None, |out, stride| {
                gamewaffle_runtime::hd::scale(
                    pixels,
                    w as usize,
                    h as usize,
                    surface.pitch() as usize,
                    hd,
                    out,
                    stride,
                )
            })
        })?;
        canvas.copy(
            texture,
            None,
            FRect::new(0., 0., (w * 2) as f32, (h * 2) as f32),
        )?;
        canvas.set_scale(2., 2.)?;
    }
    draw_shape_pass(canvas, snapshot.shapes.iter().filter(|shape| shape.style.hud), [0.0; 2], game.media.color_profile)?;
    if snapshot.menu.is_none()
        && snapshot.dialog.is_none()
        && let Some(map) = &game.media.minimap
    {
        draw_minimap(canvas, map, snapshot, w, h, game.media.color_profile)?;
    }
    for sprite in snapshot.hud_sprites.values() {
        if let Some(rect) = source.rect(sprite.image) {
            let scale = u32::from(sprite.scale);
            let size = [rect.width() * scale, rect.height() * scale];
            let [x, y] = sprite.anchor.position([w, h], size, sprite.offset);
            let dest = FRect::new(x, y, size[0] as f32, size[1] as f32);
            canvas.copy(atlas, rect, game.media.art_mode().snap_art(rect, dest))?;
        }
    }
    let profile = game.media.color_profile;
    let tint = |color: Option<[u8; 3]>| {
        if source.rect("ui/font-mask").is_some() {
            return color.or(game.media.default_text_color).map(|rgb| profile.rgb(rgb));
        }
        match profile {
            ColorProfile::Original => color,
            ColorProfile::Grayscale => color.map(|rgb| profile.rgb(rgb)),
            _ => None,
        }
    };
    if let Some(font) = FontPainter::select(&game.media, source, snapshot.hud_font) {
        let [glyph_w, glyph_h] = font.dimensions();
        for entry in snapshot.hud_text.values() {
            let chosen = if entry.font.is_empty() {
                None
            } else {
                FontPainter::select(&game.media, source, &entry.font)
            };
            let painter = chosen.as_ref().unwrap_or(&font);
            let [gw, gh] = painter.dimensions();
            let lines = entry.value.split('\n');
            let height = gh * lines.clone().count() as u32;
            for (row, line) in lines.enumerate() {
                let [x, y] = entry.anchor.position(
                    [w, h],
                    [line.chars().count() as u32 * gw, height],
                    entry.offset,
                );
                let y = y + row as f32 * gh as f32;
                if y > -(gh as f32) && y < h as f32 {
                    paint_colored_text(canvas, atlas, painter, line, x, y, tint(entry.color))?;
                }
            }
        }

        let panel = |rgb| {
            let [r, g, b] = profile.background(rgb);
            Color::RGB(r, g, b)
        };
        canvas.set_draw_color(panel([38, 35, 52]));
        for (id, [x, y]) in snapshot.icons {
            if let Some(r) = source.rect(&format!("ui/item/{id}")) {
                canvas.copy(
                    atlas,
                    r,
                    game.media.art_mode().snap_art(r, FRect::new(*x as f32, *y as f32, r.width() as f32, r.height() as f32)),
                )?;
            }
        }
        let mut text = |canvas: &mut Canvas<T>, line: &str, x: f32, y: f32| {
            paint_colored_text(canvas, atlas, &font, line, x, y, tint(snapshot.room_settings.text_color))
        };
        let mut y = 2.;
        for (label, value) in snapshot.counters {
            let line = format!("{label} {value}");
            canvas.fill_rect(FRect::new(
                2.,
                y,
                line.chars().count() as f32 * glyph_w as f32 + 4.,
                glyph_h as f32 + 1.,
            ))?;
            text(canvas, &line, 4., y)?;
            y += glyph_h as f32 + 2.;
        }
        for (label, [value, max]) in snapshot.bars {
            text(canvas, label, 4., y)?;
            y += glyph_h as f32;
            canvas.set_draw_color(panel([38, 35, 52]));
            canvas.fill_rect(FRect::new(2., y, 64., 5.))?;
            canvas.set_draw_color(ink(profile, [146, 218, 196]));
            canvas.fill_rect(FRect::new(
                3.,
                y + 1.,
                62. * (*value as f32) / (*max as f32),
                3.,
            ))?;
            y += 7.;
        }
        canvas.set_draw_color(panel([38, 35, 52]));
        if snapshot.dialog.is_some() || snapshot.menu.is_some() {
            let columns = ((w as usize).saturating_sub(8) / glyph_w as usize).max(1);
            let visible_rows = ((h as usize).saturating_sub(10) / glyph_h as usize).max(1);
            let lines: Vec<String> = if let Some(menu) = snapshot.menu {
                let clip = |value: &str| value.chars().take(columns).collect::<String>();
                let rows = visible_rows.saturating_sub(2).clamp(1, 8);
                let start = menu.selected.saturating_sub(rows - 1);
                std::iter::once(clip(&menu.title))
                    .chain(menu.options.iter().enumerate().skip(start).take(rows).map(
                        |(i, label)| {
                            clip(&format!(
                                "{}{label}",
                                if i == menu.selected { "> " } else { "  " }
                            ))
                        },
                    ))
                    .chain(std::iter::once(clip(&menu.controls)))
                    .collect()
            } else {
                gamewaffle_runtime::dialogue_lines(snapshot.dialog.unwrap(), columns)
                    .lines()
                    .take(visible_rows.saturating_sub(1).max(1))
                    .map(String::from)
                    .chain(std::iter::once(snapshot.dialog_controls.unwrap_or("A: Continue").into()))
                    .collect()
            };
            let height = lines.len() as f32 * glyph_h as f32;
            let screen = snapshot.menu.is_some_and(|menu| menu.full_screen);
            let inset = if screen {
                y = ((h as f32 - height) / 2.).max(0.).floor();
                canvas.set_draw_color(panel([16, 26, 35]));
                canvas.fill_rect(FRect::new(0., 0., w as f32, h as f32))?;
                let longest = lines.iter().map(|line| line.chars().count()).max().unwrap_or(0);
                ((w as f32 - longest as f32 * glyph_w as f32) / 2.).max(4.).floor()
            } else {
                y = (h as f32 - height - 10.).max(0.);
                canvas.fill_rect(FRect::new(1., y, w as f32 - 2., h as f32 - y - 1.))?;
                4.
            };
            for line in lines {
                text(canvas, &line, inset, y + 1.)?;
                y += glyph_h as f32;
            }
        }
    }
    if hd > 0 {
        canvas.set_scale(1., 1.)?;
    }
    Ok(())
}

fn save_slot(runtime: &mut Runtime, slot: u8, write: bool) -> Result<(), Error> {
    let id = runtime
        .save_id()
        .bytes()
        .fold(14695981039346656037u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(1099511628211)
        });
    let path = sdl3::filesystem::get_pref_path("GameWaffle", "Player")?
        .join(format!("{id:016x}-{slot}.sav"));
    if write {
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&temp, runtime.save_game()?)?;
        std::fs::rename(temp, path)?;
    } else {
        runtime.load_game(&std::fs::read(path)?)?;
    }
    Ok(())
}

struct ResumeSave {
    path: PathBuf,
    due: Instant,
}

impl ResumeSave {
    const INTERVAL: Duration = Duration::from_secs(5);

    fn restore(&self, runtime: &mut Runtime) -> Result<(), Error> {
        match std::fs::File::open(&self.path) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
                runtime.load_game(&bytes)?;
            }
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            Err(_) => {}
        }
        Ok(())
    }

    fn checkpoint(&mut self, runtime: &Runtime, immediate: bool) -> Result<(), Error> {
        let now = Instant::now();
        if !immediate && now < self.due {
            return Ok(());
        }
        self.due = now + Self::INTERVAL;
        let directory = self.path.parent().ok_or("Missing resume directory")?;
        std::fs::create_dir_all(directory)?;
        let temporary = self.path.with_extension("tmp");
        let bytes = runtime.save_game()?;
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        std::fs::rename(temporary, &self.path)?;
        std::fs::File::open(directory)?.sync_all()?;
        Ok(())
    }
}

pub fn run(path: Option<PathBuf>, verify: bool) -> Result<(), Error> {
    run_network(path, verify, None, false)
}
pub fn run_network(
    path: Option<PathBuf>,
    verify: bool,
    connection: Option<(String, Option<usize>)>,
    touch_requested: bool,
) -> Result<(), Error> {
    run_player(path, verify, connection, touch_requested, false, None, None)
}

pub fn run_online(path: Option<PathBuf>) -> Result<(), Error> {
    run_player(path, false, None, false, true, None, None)
}

pub fn run_playtest(path: PathBuf, room: Option<String>, verify: bool) -> Result<(), Error> {
    run_player(Some(path), verify, None, false, false, None, Some(room))
}

fn run_player(
    mut path: Option<PathBuf>,
    verify: bool,
    connection: Option<(String, Option<usize>)>,
    touch_requested: bool,
    online_at_start: bool,
    staged_destination: Option<PathBuf>,
    playtest: Option<Option<String>>,
) -> Result<(), Error> {
    let mut network = connection
        .map(|(address, n)| {
            lan::Session::connect(
                path.as_deref().ok_or("Select a cartridge for LAN play")?,
                &address,
                n,
            )
        })
        .transpose()?;
    let sdl = sdl3::init()?;
    let video = sdl.video()?;
    let mut window = video.window("GameWaffle Player", 800, 560);
    if verify {
        window.hidden();
    }
    let mut window = window.resizable().high_pixel_density().position_centered().build()?;
    let mut icon = png::Decoder::new(std::io::Cursor::new(include_bytes!(
        "../../studio/icons/icon.png"
    )))
    .read_info()?;
    let mut pixels = vec![0; icon.output_buffer_size().ok_or("Invalid window icon")?];
    let image = icon.next_frame(&mut pixels)?;
    let surface = sdl3::surface::Surface::from_data(
        &mut pixels,
        image.width,
        image.height,
        image.width * 4,
        PixelFormat::RGBA32,
    )?;
    window.set_icon(surface);
    let mut canvas = shaders::canvas(window);
    let creator = canvas.texture_creator();
    let pads = sdl.gamepad()?;
    let mut status = mapping::load(&pads)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    let sticks = sdl.joystick()?;
    let mut raw = Vec::new();
    let mut setup: Option<mapping::Setup> = None;
    let mut slot = 1;
    let mut recording: Option<recording::Recording> = None;
    let mut debug: Option<PlayerDebug> = None;
    let mut debug_outside = false;
    let mut debug_resize = None;
    let mut mouse = [false; 2];
    let mut controllers: Vec<Gamepad> = pads
        .gamepads()?
        .into_iter()
        .filter_map(|id| pads.open(id).ok())
        .collect();
    let mut pump = sdl.event_pump()?;
    let (sender, files) = mpsc::channel();
    let mut mixer = sound::Mixer::new(sdl.audio().ok());
    let (width, height) = canvas.output_size()?;
    let initial_view = if network.is_some() { [640, 480] } else { [width, height] };
    let (connected, gamepads) = network.as_ref().map_or(
        (1, Some(controllers.len().min(4) as u8)),
        |(session, _)| (session.connected(), None),
    );
    let resume = cfg!(target_os = "android") && playtest.is_none() && !verify && network.is_none() && !online_at_start;
    let mut game = if online_at_start { None } else if let Some(path) = path.as_deref() {
        let seed = network.as_ref().map(|(_, seed)| *seed);
        match Game::open(path, connected, gamepads, initial_view, seed, resume, playtest.as_ref().and_then(|room| room.as_deref())) {
            Ok(game) => Some(game),
            Err(error) if verify || playtest.is_some() || network.is_some() || cfg!(target_os = "android") => return Err(error),
            Err(error) => { status = error.to_string(); None }
        }
    } else { None };
    if let Some(destination) = staged_destination {
        std::fs::rename(path.as_deref().ok_or("Missing staged cartridge")?, &destination)?;
        path = Some(destination);
    }
    #[cfg(target_os = "android")]
    let _checkpoints = AndroidCheckpoints::enable(resume);
    let mut controller_slots = [None; 4];
    let mut first_controller_slot = None;
    let mut atlases = VecDeque::<RoomTexture<'_>>::new();
    let mut frame_texture = None;
    let mut cell_texture = None;
    let mut ascii_texture = None;
    let mut ascii_pass = gamewaffle_runtime::ShaderPass {
        shader: "@display/ascii".into(),
        uniforms: vec![0; 12],
    };
    let mut ripple_texture = None;
    let mut split_targets = Default::default();
    let mut shader_pipeline = shaders::Pipeline::new(&canvas);
    let mut room_shader_targets: Option<shaders::Targets<'_>> = None;
    let mut background_shader_targets: Option<shaders::Targets<'_>> = None;
    let mut gradient_layer = gradient::Layer::default();
    let mut display_shader_targets: Option<shaders::Targets<'_>> = None;
    let mut shader_game=None;
    let mut hd_texture = None;
    let mut frame_dimensions = [0, 0];
    let mut touch_available = !cfg!(target_os = "android")
        && sdl3::touch::num_touch_devices().into_iter().any(|id| direct_touch(id.into()));
    let mut touch_override = touch_requested.then_some(true);
    let mut fingers = BTreeMap::new();
    let mut taps = [false; 8];
    let mut controller_taps = BTreeMap::<_, [bool; 8]>::new();
    let mut view = [0, 0, 320, 224];
    let mut display = [320, 224];
    let mut previous = Instant::now();
    let mut lag = Duration::ZERO;
    let mut skipped_paint = false;

    let mut frames = 0;
    let mut particle_rects = Vec::new();
    let mut pixel_gaps = Vec::new();
    let mut lobby_requested = online_at_start;
    let mut relay_session: Option<relay::Session> = None;
    let mut lobby_notice = String::new();
    let mut backgrounded = false;
    'running: loop {
        #[cfg(target_os = "android")]
        AndroidCheckpoints::service(game.as_mut());
        if lobby_requested {
            lobby_requested = false;
            if let Some(session) = relay_session.take() {
                session.close();
                game = None;
                atlases.clear();
                mixer.reset();
            }
            set_online_playing(false);
            match relay_lobby::open(&mut canvas, &mut pump, &video, path.clone(), &lobby_notice)? {
                relay_lobby::Outcome::Quit => break,
                relay_lobby::Outcome::Back(local) => {
                    if online_at_start { break; }
                    if local != path || game.is_none() {
                        if let Some(local) = local {
                            let _ = sender.send(local);
                        }
                    }
                }
                relay_lobby::Outcome::Playing(active, local) => {
                    match Game::from_relay(&active.bytes, active.seed) {
                        Ok(new) => {
                            path = local;
                            let title = format!("GameWaffle — {} · Player {}", new.media.name.replace('\0', ""), active.session.slot + 1);
                            canvas.window_mut().set_title(&title)?;
                            game = Some(new);
                            relay_session = Some(active.session);
                            atlases.clear();
                            if let Some(debug) = &mut debug { *debug = PlayerDebug::default(); }
                            status.clear();
                            mixer.reset();
                            set_online_playing(true);
                        }
                        Err(error) => {
                            lobby_notice = error.to_string();
                            lobby_requested = true;
                            continue;
                        }
                    }
                }
            }
            lobby_notice.clear();
            previous = Instant::now();
            lag = Duration::ZERO;
            taps.fill(false);
            fingers.clear();
            controller_taps.clear();
            mouse.fill(false);
        }
        let networked = network.is_some() || relay_session.is_some();
        let frame_started = Instant::now();
        for event in pump.poll_iter() {
            let touch = show_touch_controls(touch_available, touch_override, &controllers);
            if !cfg!(target_os = "android") && setup.is_none()
                && matches!(event, Event::KeyDown { scancode: Some(Key::F3), repeat: false, .. })
            {
                if debug.take().is_none() {
                    let mut panel = PlayerDebug::default();
                    if let Some(game) = &game {
                        panel.collect_errors(game.runtime.events());
                    }
                    debug = Some(panel);
                    (debug_outside, debug_resize) = fit_debug_panel(&mut canvas, display, touch);
                } else {
                    debug_outside = false;
                    if let Some((original, expanded)) = debug_resize.take() {
                        let window = canvas.window_mut();
                        let (width, height) = window.size();
                        if height == expanded && !window.is_maximized()
                            && window.fullscreen_state() == sdl3::video::FullscreenType::Off
                        {
                            let _ = window.set_size(width, original);
                        }
                    }
                }
                continue;
            }
            let toolbar = if !cfg!(target_os = "android") && setup.is_none() {
                match event {
                    Event::MouseButtonDown { which, mouse_btn: sdl3::mouse::MouseButton::Left, x, y, .. }
                        if debug.is_some() && which != u32::MAX => {
                        let (width, height) = canvas.window().size();
                        control_at(&canvas, display, touch, debug_outside, x / width as f32, y / height as f32, true)
                    }
                    Event::FingerDown { x, y, .. } if debug.is_some() => {
                        control_at(&canvas, display, touch, debug_outside, x, y, true)
                    }
                    Event::KeyDown { scancode: Some(Key::F8), repeat: false, .. } => Some(0),
                    _ => None,
                }
            } else { None };
            if toolbar == Some(0) {
                if let Some(active) = recording.take() {
                    status = match active.finish() {
                        Ok(path) => {
                            eprintln!("Recording saved to {}", path.display());
                            "Recording saved".to_owned()
                        }
                        Err(error) => error.to_string(),
                    };
                } else if game.is_some() {
                    let start = window_output_size(&canvas).and_then(|(width, height)| {
                        let extent = PlayerLayout::new(display, touch, debug_outside).extent;
                        let scale = presentation_scale(extent, [width, height]);
                        let scale = if scale >= 1. { scale.floor() } else { scale };
                        let pixels = display.map(|axis| (axis as f32 * scale).round().max(1.) as u32);
                        recording::Recording::start(pixels)
                    });
                    match start {
                        Ok(active) => { recording = Some(active); status.clear(); }
                        Err(error) => status = error.to_string(),
                    }
                }
                continue;
            }
            if setup.is_none() && !networked {
                let command = match (toolbar, &event) {
                    (Some(2), _) => Some(true),
                    (Some(3), _) => Some(false),
                    (_, Event::KeyDown {
                        scancode: Some(Key::F5),
                        repeat: false,
                        ..
                    }) => Some(true),
                    (_, Event::KeyDown {
                        scancode: Some(Key::F9),
                        repeat: false,
                        ..
                    }) => Some(false),
                    (_, Event::KeyDown {
                        scancode: Some(Key::F6),
                        repeat: false,
                        ..
                    }) | (Some(1), _) => {
                        slot = slot % 3 + 1;
                        status = format!("Save slot {slot}");
                        continue;
                    }
                    _ => None,
                };
                if let Some(write) = command {
                    if let Some(game) = &mut game {
                        status = match save_slot(&mut game.runtime, slot, write) {
                            Ok(()) => {
                                if !write {
                                    mixer.reset();
                                    game.autosave(true);
                                }
                                format!("{} slot {slot}", if write { "Saved" } else { "Loaded" })
                            }
                            Err(e) => e.to_string(),
                        };
                    }
                    continue;
                }
            }
            if toolbar.is_some() { continue; }
            let toggle_setup = matches!(
                event,
                Event::KeyDown {
                    scancode: Some(Key::F4),
                    repeat: false,
                    ..
                }
            ) || (touch && !cfg!(target_os = "android")
                && matches!(event,Event::FingerDown {x,y,..} if touch_button(&canvas,display,debug_outside,x,y)==Some(9)));
            if toggle_setup {
                if setup.take().is_none() {
                    setup = Some(mapping::Setup::default());
                    raw = sticks
                        .joysticks()?
                        .into_iter()
                        .filter_map(|id| sticks.open(id).ok())
                        .collect();
                } else {
                    raw.clear();
                }
                taps.fill(false);
                fingers.clear();
                mouse.fill(false);
                continue;
            }
            if let Some(screen) = &mut setup {
                match screen.capture(&event, &pads) {
                    Ok(false) => {}
                    result => {
                        status = result
                            .err()
                            .map_or_else(|| "Controller saved".into(), |e| e.to_string());
                        setup = None;
                        raw.clear();
                        continue;
                    }
                }
                match event {
                    Event::KeyDown {
                        scancode: Some(Key::Escape),
                        ..
                    } => {
                        setup = None;
                        raw.clear();
                        continue;
                    }
                    Event::JoyDeviceAdded { which, .. } => {
                        if let Ok(stick) = sticks.open(which) {
                            raw.push(stick);
                        }
                    }
                    Event::Quit { .. }
                    | Event::GamepadAdded { .. }
                    | Event::GamepadRemoved { .. } => {}
                    _ => continue,
                }
            }
            match event {
                Event::Quit { .. }
                | Event::KeyDown {
                    scancode: Some(Key::Escape),
                    ..
                } => break 'running,
                Event::AppWillEnterBackground { .. } if cfg!(target_os = "android") => {
                    backgrounded = true;
                    if let Some(game) = &mut game {
                        game.autosave(true);
                    }
                }
                Event::AppDidEnterForeground { .. } if cfg!(target_os = "android") => {
                    backgrounded = false;
                    previous = Instant::now();
                    lag = Duration::ZERO;
                }
                Event::RenderDeviceReset { .. } | Event::RenderTargetsReset { .. } => {
                    atlases.clear();
                    frame_dimensions = [0, 0];
                    split_targets = Default::default();
                    gradient_layer = gradient::Layer::default();
                    room_shader_targets = None;
                    background_shader_targets = None;
                    display_shader_targets = None;
                    shader_game = None;
                }
                Event::KeyDown {
                    scancode: Some(Key::F1),
                    repeat: false,
                    ..
                } if !networked => {
                    if let Err(error) = request_file(canvas.window(), &sender) {
                        status = error.to_string();
                    }
                }
                Event::KeyDown {
                    scancode: Some(Key::F7),
                    repeat: false,
                    ..
                } if network.is_none() => lobby_requested = true,
                Event::KeyDown {
                    scancode: Some(Key::F11),
                    repeat: false,
                    ..
                } if !cfg!(target_os = "android") => {
                    let fullscreen = canvas.window().fullscreen_state() != sdl3::video::FullscreenType::Off;
                    if let Err(error) = canvas.window_mut().set_fullscreen(!fullscreen) {
                        status = error.to_string();
                    }
                }
                Event::KeyDown {
                    scancode: Some(Key::F2),
                    repeat: false,
                    ..
                } => {
                    if let Some(game) = &mut game {
                        if !networked {
                            game.runtime.reset()?;
                            game.autosave(true);
                        }
                        mixer.reset();
                    }
                }
                Event::KeyDown {
                    scancode: Some(Key::F3),
                    repeat: false,
                    ..
                } if !cfg!(target_os = "android") => {
                    touch_override = Some(!touch);
                    fingers.clear();
                }
                Event::KeyDown {
                    scancode: Some(key),
                    repeat: false,
                    ..
                } => {
                    if let Some(index) = KEYS.iter().position(|pair| pair.contains(&key)) {
                        taps[index] = true;
                    }
                }
                Event::MouseButtonDown {
                    which, mouse_btn, ..
                }
                | Event::MouseButtonUp {
                    which, mouse_btn, ..
                } if which != u32::MAX => {
                    let index = match mouse_btn {
                        sdl3::mouse::MouseButton::Left => 0,
                        sdl3::mouse::MouseButton::Right => 1,
                        _ => continue,
                    };
                    mouse[index] = matches!(event, Event::MouseButtonDown { .. });
                    taps[4 + index] |= mouse[index];
                }
                Event::DropFile { filename, .. } => {
                    let _ = sender.send(filename.into());
                }
                Event::GamepadAdded { which, .. } => {
                    if !controllers.iter().any(|pad| pad.id().ok() == Some(which))
                        && let Ok(pad) = pads.open(which)
                    {
                        controllers.push(pad);
                    }
                }
                Event::GamepadRemoved { which, .. } => {
                    controllers.retain(Gamepad::connected);
                    controller_taps.remove(&which);
                }
                Event::GamepadButtonDown { which, button, .. } => {
                    if let Some(index) = BUTTONS.iter().position(|&mapped| mapped == button) {
                        controller_taps.entry(which).or_default()[index] = true;
                    }
                }
                Event::Window {
                    win_event: WindowEvent::FocusLost,
                    ..
                } => {
                    fingers.clear();
                    mouse.fill(false);
                    taps = [false; 8];
                    controller_taps.clear();
                }
                Event::FingerDown {
                    touch_id, finger_id, x, y, ..
                } if !cfg!(target_os = "android") => {
                    touch_available |= direct_touch(sdl3::sys::touch::SDL_TouchID(touch_id));
                    if !show_touch_controls(touch_available, touch_override, &controllers) {
                        continue;
                    }
                    if let Some(index) = touch_button(&canvas, display, debug_outside, x, y) {
                        if index < 8 {
                            fingers.insert(finger_id, index);
                            taps[index] = true;
                        } else if let Err(error) = request_file(canvas.window(), &sender) {
                            status = error.to_string();
                        }
                    }
                }
                Event::FingerMotion {
                    finger_id, x, y, ..
                } if touch && !cfg!(target_os = "android") => {
                    if let Some(index) = touch_button(&canvas, display, debug_outside, x, y).filter(|n| *n < 8) {
                        if fingers.get(&finger_id) != Some(&index) {
                            taps[index] = true;
                        }
                        fingers.insert(finger_id, index);
                    } else {
                        fingers.remove(&finger_id);
                    }
                }
                Event::FingerUp { finger_id, .. } => {
                    fingers.remove(&finger_id);
                }
                _ => {}
            }
        }
        let touch = show_touch_controls(touch_available, touch_override, &controllers);
        if !touch {
            fingers.clear();
        }
        if backgrounded {
            std::thread::sleep(TICK);
            continue;
        }
        if lobby_requested { continue; }
        for selected in files.try_iter() {
            if networked {
                continue;
            }
            let (width, height) = canvas.output_size()?;
            let gamepads = controllers.iter().filter(|pad| pad.connected()).count().min(4) as u8;
            match Game::open(&selected, 1, Some(gamepads), [width, height], None, resume, None) {
                Ok(new) => {
                    if let Some(game) = &mut game {
                        game.autosave(true);
                    }
                    let title = format!("GameWaffle — {}", new.media.name.replace('\0', ""));
                    canvas.window_mut().set_title(&title)?;
                    game = Some(new);
                    path = Some(selected);
                    atlases.clear();
                    if let Some(debug) = &mut debug { *debug = PlayerDebug::default(); }
                    status.clear();
                    mixer.reset();
                }
                Err(error) => {
                    status = error.to_string();
                    eprintln!("{status}");
                }
            }
        }
        let output = window_output_size(&canvas)?;
        let now = Instant::now();
        lag = (lag + now.duration_since(previous)).min(TICK * MAX_CATCH_UP);
        previous = now;
        if let Some(game) = &mut game {
            let camera_height = debug_resize.filter(|&(_, expanded)| canvas.window().size().1 == expanded)
                .map_or(output.1, |(original, expanded)| {
                    (u64::from(output.1) * u64::from(original) / u64::from(expanded)) as u32
                });
            let [width, height] = if networked { [640, 480] } else { [output.0, camera_height] };
            game.runtime.set_camera_window(width, height, false);
            if setup.is_some() {
                lag = Duration::ZERO;
            }
            let deadline = Instant::now() + UPDATE_BUDGET;
            let mut stepped = false;
            while lag >= TICK || relay_session.as_ref().is_some_and(|session| session.backlog() > 5) {
                if stepped && Instant::now() >= deadline {
                    lag = lag.min(TICK);
                    break;
                }
                let keys = pump.keyboard_state();
                let mut states = [[false; 8]; 4];
                for (index, pair) in KEYS.iter().enumerate() {
                    states[0][index] = pair.iter().any(|key| keys.is_scancode_pressed(*key))
                        || taps[index]
                        || fingers.values().any(|value| *value == index);
                }
                states[0][4] |= mouse[0];
                states[0][5] |= mouse[1];
                let first_pad = if networked { 0 } else { game.runtime.first_controller_slot() };
                let last_pad = if networked { 1 } else { 4 };
                if first_controller_slot != Some(first_pad) {
                    first_controller_slot = Some(first_pad);
                    controller_slots.fill(None);
                }
                for slot in &mut controller_slots {
                    if slot.is_some_and(|id| !controllers.iter().any(|pad| pad.connected() && pad.id().ok() == Some(id))) {
                        *slot = None;
                    }
                }
                let mut connected = 1;
                for pad in controllers.iter().filter(|pad| pad.connected()) {
                    let Ok(id) = pad.id() else { continue };
                    let Some(player) = controller_slots.iter().position(|slot| *slot == Some(id))
                        .or_else(|| (first_pad..last_pad).find(|&slot| controller_slots[slot].is_none())) else { continue };
                    controller_slots[player] = Some(id);
                    connected |= 1 << player;
                    let slot = &mut states[player];
                    for (index, button) in BUTTONS.iter().enumerate() {
                        slot[index] |= pad.button(*button)
                            || controller_taps.get(&id).is_some_and(|buttons| buttons[index]);
                    }
                    let x = pad.axis(Axis::LeftX);
                    let y = pad.axis(Axis::LeftY);
                    slot[0] |= y < -16000;
                    slot[1] |= y > 16000;
                    slot[2] |= x < -16000;
                    slot[3] |= x > 16000;
                }
                let mut replay = false;
                if let Some(session) = &mut relay_session {
                    let held = button_mask(states[0]);
                    let pressed = button_mask(taps) | controller_slots[0]
                        .and_then(|id| controller_taps.get(&id)).map_or(0, |buttons| button_mask(*buttons));
                    session.controls(held, pressed);
                    taps.fill(false);
                    controller_taps.clear();
                    let frame = match session.poll() {
                        Ok(Some(frame)) => frame,
                        Ok(None) => {
                            lag = lag.min(TICK);
                            break;
                        }
                        Err(error) => {
                            lobby_notice = error.to_string();
                            lobby_requested = true;
                            continue 'running;
                        }
                    };
                    replay = session.backlog() > 8;
                    game.runtime.set_connected_players(frame.connected);
                    game.runtime.set_view_size(320, 240);
                    game.runtime.step_inputs(frame.buttons.map(Input::from_bits))?;
                } else if let Some((net, _)) = &mut network {
                    if net.request(states[0])? {
                        taps.fill(false);
                        controller_taps.clear();
                    }
                    let Some(frame) = net.poll()? else {
                        lag = lag.min(TICK);
                        break;
                    };
                    states = frame;
                    game.runtime.set_view_size(320, 240);
                } else {
                    game.runtime.set_connected_players(connected);
                    game.runtime.set_view_size(view[2], view[3]);
                    taps.fill(false);
                    controller_taps.clear();
                }
                lag = lag.saturating_sub(TICK);
                stepped = true;
                if relay_session.is_none() {
                    game.runtime.step_inputs(states.map(buttons))?;
                }
                if game.runtime.take_save_request() && !networked
                    && let Err(error) = save_slot(&mut game.runtime, slot, true)
                {
                    status = error.to_string();
                }
                if let Some(debug) = &mut debug {
                    debug.collect_errors(game.runtime.events());
                }
                if replay { continue; }
                let room_id = game.runtime.room();
                let room = game
                    .media
                    .rooms
                    .get(room_id)
                    .ok_or("Room graphics are missing")?;
                let settings = game.runtime.room_settings();
                let music = active_track(&settings.music, &room.music);
                let ambience = active_track(&settings.ambience, &room.ambience);
                mixer.room([music, ambience], settings.audio_restarts, &game.media.audio);
                for sound in game.runtime.sounds() {
                    if let Err(error) = mixer.apply(sound, &game.media.audio) {
                        eprintln!("{error}");
                    }
                }
            }
            if stepped {
                game.autosave(false);
            }
            if stepped && lag >= TICK && !skipped_paint && !verify {
                skipped_paint = true;
                mixer.update();
                continue 'running;
            }
        } else {
            lag = Duration::ZERO;
        }
        skipped_paint = false;
        let snapshot = game.as_ref().map(|game| game.runtime.view());
        if let (Some(game), Some(snapshot)) = (&game, &snapshot) {
            let room = game
                .media
                .rooms
                .get(snapshot.room)
                .ok_or("Room graphics are missing")?;
            if atlases.front().is_none_or(|atlas| atlas.room != snapshot.room) {
                let atlas = if let Some(index) = atlases.iter().position(|atlas| atlas.room == snapshot.room) {
                    atlases.remove(index).unwrap()
                } else {
                    let texture = game.media.atlases.get(snapshot.room)
                        .ok_or("Room atlas is missing")?.texture(&creator)?;
                    let size = texture.query();
                    RoomTexture {
                        room: snapshot.room.to_owned(),
                        texture,
                        bytes: size.width as usize * size.height as usize * 4,
                    }
                };
                atlases.push_front(atlas);
                while atlases.len() > 1 && (atlases.len() > MAX_CACHED_ATLASES
                    || atlases.iter().map(|atlas| atlas.bytes).sum::<usize>() > ATLAS_CACHE_BYTES)
                {
                    atlases.pop_back();
                }
            }
            let focus = snapshot
                .actors
                .iter()
                .find(|a| a.player == Some(0))
                .map_or([room.width as f32 / 2., room.height as f32 / 2.], |a| {
                    [a.x, a.y]
                });
            view = if game.media.runtime_abi >= 15 || snapshot.loop_axes.contains(&true) {
                snapshot.viewport.map(|pixel| pixel as u32)
            } else { viewport_zoom(
                snapshot.game_settings.display.unwrap_or(game.media.camera),
                [output.0, output.1],
                [room.width, snapshot.room_settings.camera_height.unwrap_or_else(|| room.camera_height())],
                snapshot.focus.unwrap_or(focus),
                snapshot.room_settings.zoom,
            ) };
        } else {
            view = viewport(
                Default::default(),
                [output.0, output.1],
                [320, 224],
                [160., 112.],
            );
        }
        display = game
            .as_ref()
            .map(|g| g.runtime.game_settings().display.unwrap_or(g.media.camera).display_size())
            .unwrap_or([view[2], view[3]]);
        let layout = game.as_ref().zip(snapshot.as_ref()).map_or_else(split::Layout::default, |(g, s)| {
            let camera = s.game_settings.display.unwrap_or(g.media.camera);
            let split_display = camera.display_size();
            split::Layout::for_frame(s, g.runtime.connected_player_mask(), split_display, [view[2], view[3]])
        });
        let split = layout.is_split();
        if let Some(size) = layout.display() {
            display = size;
        }
        let frame_size = if split { display } else { [view[2], view[3]] };
        let cells = game.as_ref().and_then(|game| game.media.display_cells().map(|mode| (mode, game.media.color_profile)));
        let hd = cells.is_none() && !split && game.as_ref().is_some_and(|g| {
            g.runtime.room_settings().shader_pipeline.is_none()
                && g.media.rooms[g.runtime.room()].hd_strength(g.runtime.room_settings().shader) > 0
        });
        let scale = if hd { 2 } else { 1 };
        let dimensions = frame_size.map(|axis| axis * scale);
        if frame_dimensions != dimensions || hd_texture.is_some() != hd {
            let mut target =
                creator.create_texture_target(PixelFormat::RGBA32, dimensions[0], dimensions[1])?;
            target.set_scale_mode(sdl3::render::ScaleMode::Nearest);
            frame_texture = Some(target);
            frame_dimensions = dimensions;
            hd_texture = if hd {
                Some(creator.create_texture_streaming(
                    PixelFormat::RGBA32,
                    dimensions[0],
                    dimensions[1],
                )?)
            } else {
                None
            };
            ripple_texture = None;
        }
        let ripple = !split && game.as_ref().zip(snapshot.as_ref()).is_some_and(|(g, s)| {
            s.room_settings.shader_pipeline.is_none()
                && g.media.rooms[s.room].ripple_settings(s.room_settings.shader).is_some()
        });
        if ripple && ripple_texture.is_none() {
            ripple_texture =
                Some(creator.create_texture_target(PixelFormat::RGBA32, view[2], view[3])?);
        } else if !ripple {
            ripple_texture = None;
        }
        let shader_owner = game.as_ref().map(|g| g.media.name.as_ptr());
        if shader_owner != shader_game {
            shader_pipeline.reset(&canvas);
            shader_game = shader_owner;
        }
        shader_pipeline.error = None;
        let enabled_room = game.as_ref().zip(snapshot.as_ref()).is_some_and(|(g, s)| {
            s.room_settings.shader_pipeline.as_deref().is_some_and(|passes| {
                !passes.is_empty() && shader_pipeline.prepare(&canvas, &g.media.shaders, passes)
            })
        });
        let enabled_background = game.as_ref().zip(snapshot.as_ref()).is_some_and(|(g, s)| {
            let passes = &s.room_settings.background_shaders;
            !passes.is_empty() && shader_pipeline.prepare(&canvas, &g.media.shaders, passes)
        });
        let room_size = [view[2], view[3]];
        if !split && enabled_room && room_shader_targets.as_ref().is_none_or(|targets| targets.dimensions != room_size) {
            room_shader_targets = Some(shaders::Targets::new(&creator, room_size)?);
        }
        if !split && enabled_background && background_shader_targets.as_ref().is_none_or(|targets| targets.dimensions != room_size) {
            background_shader_targets = Some(shaders::Targets::new(&creator, room_size)?);
        }
        let frame = frame_texture.as_mut().unwrap();
        let mut rendered = Ok(());
        canvas.with_texture_canvas(frame, |canvas| {
            rendered = (|| -> Result<(), Error> {
                if let (Some(game), Some(snapshot)) = (&game, &snapshot) {
                    let atlas = &mut atlases.front_mut().unwrap().texture;
                    if split {
                        return split::draw(
                            canvas, &creator, game, snapshot, atlas, &layout,
                            &mut split_targets, &mut particle_rects, enabled_room.then_some(&shader_pipeline),
                            enabled_background.then_some(&shader_pipeline),
                            1,
                        );
                    }
                    let settings = snapshot.room_settings;
                    let room = &game.media.rooms[snapshot.room];
                    let origin = scene_origin(game, snapshot, view, layout.focus);
                    let gradient = gradient_layer.get(
                        &creator,
                        settings.background_gradient.as_ref(),
                        room_size,
                        origin,
                        [room.width, room.height],
                        settings.background.as_deref().unwrap_or(&room.background),
                        game.media.color_profile,
                    )?;
                    draw(
                        canvas,
                        game,
                        snapshot,
                        atlas,
                        room_size,
                        origin,
                        &mut particle_rects,
                        ripple_texture.as_mut(),
                        hd_texture.as_mut(),
                        gradient,
                        if enabled_room {
                            room_shader_targets.as_mut().map(|targets| (&shader_pipeline, targets))
                        } else {
                            None
                        },
                        if enabled_background {
                            background_shader_targets.as_mut().map(|targets| (&shader_pipeline, targets))
                        } else {
                            None
                        },
                    )?;
                } else {
                    canvas.set_draw_color(Color::RGB(24, 24, 34));
                    canvas.clear();
                    canvas.set_draw_color(Color::RGB(244, 199, 126));
                    canvas.draw_debug_text("GameWaffle Player", (12., 13.))?;
                    let help = if touch {
                        "Tap Open to select a cartridge."
                    } else {
                        "F1 Open or drop a .waffle file"
                    };
                    canvas.draw_debug_text(help, (12., 34.))?;
                    canvas.draw_debug_text("F4 Map controller", (12., 52.))?;
                    canvas.draw_debug_text("F7 Online play", (12., 70.))?;
                }
                Ok(())
            })();
        })?;
        rendered?;
        let layout = (!cfg!(target_os = "android") && (touch || debug.is_some()))
            .then(|| PlayerLayout::new(display, touch, debug_outside));
        let extent = layout.as_ref().map_or(display, |layout| layout.extent);
        let game_x = layout.as_ref().map_or(0., |layout| layout.game_x);
        let scale = presentation_scale(extent, [output.0, output.1]);
        let pixel_grid = cells.is_some_and(|(mode, _)| matches!(mode, gamewaffle_runtime::display_cells::DisplayCells::Pixel));
        let physical_scale = if scale >= 1. { scale.floor() } else { scale };
        let physical_display = display.map(|axis| ((axis as f32 * physical_scale).round() as u32).clamp(1, 4096));
        let pixel_fit = |extent: [u32; 2]| {
            let [w, h] = frame_size;
            let pitch = (extent[0] / w).min(extent[1] / h);
            if pitch == 0 { return fit_frame(frame_size, extent); }
            [(extent[0] - w * pitch) / 2, (extent[1] - h * pitch) / 2, w * pitch, h * pitch]
        };
        let pixel_pitch = (physical_display[0] / frame_size[0]).min(physical_display[1] / frame_size[1]);
        let background = snapshot.as_ref().and_then(|s| s.room_settings.background.as_deref()
            .or_else(|| game.as_ref().map(|g| g.media.rooms[s.room].background.as_str())))
            .and_then(gamewaffle_runtime::gradient::rgb).unwrap_or([23, 24, 41]);
        let grid_color = cells.map_or(background, |(_, profile)| profile.background(background));
        let ascii_shader = if cells.is_some() && !pixel_grid {
            game.as_ref().filter(|game| game.media.shaders.contains_key(&ascii_pass.shader))
                .filter(|game| {
                    let previous_error = shader_pipeline.error.take();
                    let ready = shader_pipeline.prepare(&canvas, &game.media.shaders, std::slice::from_ref(&ascii_pass));
                    shader_pipeline.error = previous_error;
                    ready
                }).and_then(|game| game.media.shaders.get(&ascii_pass.shader))
        } else {
            None
        };
        let frame = if let (Some(shader), Some((_, profile))) = (ascii_shader, cells) {
            let [w, h] = frame_size;
            let [_, _, tw, th] = fit_frame(frame_size, physical_display);
            if ascii_texture.as_ref().is_none_or(|texture: &Texture<'_>| {
                let query = texture.query();
                query.width != tw || query.height != th
            }) {
                let mut texture = creator.create_texture_target(PixelFormat::RGBA32, tw, th)?;
                texture.set_scale_mode(sdl3::render::ScaleMode::Nearest);
                ascii_texture = Some(texture);
            }
            ascii_pass.uniforms[..2].copy_from_slice(&[w as f32, h as f32].map(f32::to_bits));
            for (offset, rgb) in [(4, [255; 3]), (8, [0; 3])] {
                ascii_pass.uniforms[offset..offset + 3].copy_from_slice(
                    &profile.background(rgb).map(|channel| (f32::from(channel) / 255.).to_bits()),
                );
            }
            let texture = ascii_texture.as_mut().unwrap();
            let area = FRect::new(0., 0., tw as f32, th as f32);
            let mut result = Ok(());
            canvas.with_texture_canvas(texture, |target| {
                result = shader_pipeline.draw_texture(target, frame, area, shader, &ascii_pass, [w, h]);
            })?;
            result?;
            &*texture
        } else if let Some((mode, profile)) = cells.filter(|_| !pixel_grid) {
            let [w, h] = frame_size;
            let size = gamewaffle_runtime::display_cells::CELL_SIZE as u32;
            let [tw, th] = [w * size, h * size];
            if cell_texture.as_ref().is_none_or(|texture: &Texture<'_>| {
                let query = texture.query();
                query.width != tw || query.height != th
            }) {
                let mut target = creator.create_texture_streaming(PixelFormat::RGBA32, tw, th)?;
                target.set_scale_mode(sdl3::render::ScaleMode::Nearest);
                cell_texture = Some(target);
            }
            let mut read = None;
            canvas.with_texture_canvas(frame, |canvas| {
                read = Some(canvas.read_pixels(sdl3::rect::Rect::new(0, 0, w, h)));
            })?;
            let raw = read.unwrap()?;
            let rgba = if raw.pixel_format() == PixelFormat::RGBA32 { raw }
                else { raw.convert_format(PixelFormat::RGBA32)? };
            let target = cell_texture.as_mut().unwrap();
            rgba.with_lock(|source| target.with_lock(None, |output, pitch| {
                mode.draw(profile, background, size as usize, source, [w as usize, h as usize], rgba.pitch() as usize, output, pitch);
            }))?;
            &*target
        } else {
            cell_texture = None;
            ascii_texture = None;
            &*frame
        };
        canvas.set_logical_size(
            extent[0],
            extent[1],
            if scale >= 1. {
                sdl3::sys::render::SDL_LOGICAL_PRESENTATION_INTEGER_SCALE
            } else {
                sdl3::sys::render::SDL_LOGICAL_PRESENTATION_LETTERBOX
            },
        )?;
        canvas.set_draw_color(Color::RGB(14, 14, 22));
        canvas.clear();
        let [x, y, w, h] = if pixel_grid {
            let [x, y, w, h] = pixel_fit(physical_display);
            [x as f32 * display[0] as f32 / physical_display[0] as f32,
             y as f32 * display[1] as f32 / physical_display[1] as f32,
             w as f32 * display[0] as f32 / physical_display[0] as f32,
             h as f32 * display[1] as f32 / physical_display[1] as f32]
        } else { fit_frame(frame_size, display).map(|axis| axis as f32) };
        let game_passes = game.as_ref().zip(snapshot.as_ref()).and_then(|(g, s)| {
            let passes = &s.game_settings.postprocessing;
            (!passes.is_empty() && shader_pipeline.prepare(&canvas, &g.media.shaders, passes))
                .then_some((g, s, passes))
        });
        if let Some((game, snapshot, passes)) = game_passes {
            let dimensions = if pixel_grid { physical_display } else { display.map(|size| ((size as f32 * scale).round() as u32).clamp(1, 4096)) };
            if display_shader_targets.as_ref().is_none_or(|targets| targets.dimensions != dimensions) {
                display_shader_targets = Some(shaders::Targets::new(&creator, dimensions)?);
            }
            shader_pipeline.draw(
                &mut canvas, display_shader_targets.as_mut().unwrap(), &game.media.shaders, passes,
                snapshot.tick, FRect::new(game_x, 0., display[0] as f32, display[1] as f32), None,
                |target| {
                    target.set_draw_color(Color::RGB(14, 14, 22));
                    target.clear();
                    let [x, y, w, h] = (if pixel_grid { pixel_fit(dimensions) } else { fit_frame(frame_size, dimensions) }).map(|v| v as f32);
                    let area = FRect::new(x, y, w, h);
                    target.copy(frame, None, area)?;
                    if pixel_grid {
                        draw_pixel_gaps(target, area, frame_size, pixel_pitch, grid_color, &mut pixel_gaps)?;
                    }
                    Ok(())
                },
            )?;
        } else {
            let area = FRect::new(x + game_x, y, w, h);
            canvas.copy(frame, None, area)?;
            if pixel_grid {
                draw_pixel_gaps(&mut canvas, area, frame_size, pixel_pitch, grid_color, &mut pixel_gaps)?;
            }
        }
        // Capture the game viewport before painting any player UI, including overlay fallback.
        if let Some(active) = &mut recording
            && let Err(error) = active.capture(&canvas, extent, game_x, display)
        {
            status = error.to_string();
            recording = None;
        }
        if debug.is_some() && let Some(layout) = &layout {
            let compact = extent[0] < 208;
            let slot_label = if compact { format!("S{slot}") } else { format!("Slot {slot}") };
            let record_label = if recording.is_some() { "Stop" } else if compact { "Rec" } else { "Record" };
            let blend = canvas.blend_mode();
            canvas.set_blend_mode(BlendMode::Blend);
            canvas.set_draw_color(Color::RGBA(14, 14, 22, 225));
            canvas.fill_rect(FRect::new(0., layout.debug_y, extent[0] as f32, DEBUG_PANEL_HEIGHT as f32))?;
            canvas.set_blend_mode(blend);
            for (index, (rect, label)) in layout.toolbar.iter().zip([record_label, &slot_label, "Save", "Load"]).enumerate() {
                let enabled = setup.is_none() && if index == 0 {
                    game.is_some() || recording.is_some()
                } else {
                    game.is_some() && !networked
                };
                let color = if index == 0 && recording.is_some() {
                    Color::RGB(109, 51, 61)
                } else if enabled { Color::RGB(38, 40, 53) } else { Color::RGB(34, 31, 45) };
                canvas.set_draw_color(color);
                canvas.fill_rect(*rect)?;
                canvas.set_draw_color(if enabled { Color::RGB(255, 226, 177) } else { Color::RGB(146, 138, 154) });
                canvas.draw_debug_text(label, (rect.x + (rect.w - label.len() as f32 * 8.) / 2., rect.y + 3.))?;
            }
        }
        if touch && let Some(layout) = &layout {
            canvas.set_blend_mode(BlendMode::Blend);
            for (index, rect) in layout.buttons.into_iter().enumerate() {
                canvas.set_draw_color(Color::RGBA(61, 51, 79, 215));
                canvas.fill_rect(rect)?;
                canvas.set_draw_color(Color::RGB(255, 226, 177));
                let name = [
                    "^", "v", "<", ">", "A", "B", "X", "START", "Open", "Pad",
                ][index];
                canvas.draw_debug_text(
                    name,
                    (
                        rect.x + (rect.w - name.len() as f32 * 8.) / 2.,
                        rect.y + rect.h / 2. - 4.,
                    ),
                )?;
            }
            canvas.set_blend_mode(BlendMode::None);
        }
        let catching_up = relay_session.as_ref().is_some_and(|session| session.backlog() > 8);
        let visible_status = if catching_up { "Catching up with the host..." } else { &status };
        if let Some(debug) = &debug {
            let connected = game.as_ref().map_or(0, |game| game.runtime.connected_player_mask());
            let diagnostic = if visible_status.is_empty() {
                shader_pipeline.error.as_deref().unwrap_or("")
            } else { visible_status };
            debug.draw(&mut canvas, layout.as_ref().unwrap().debug_y, extent[0], connected, diagnostic)?;
        } else if !visible_status.is_empty() {
            canvas.set_draw_color(Color::RGB(255, 163, 153));
            let text: String = visible_status
                .chars()
                .take(view[2].saturating_sub(16) as usize / 8)
                .collect();
            canvas.draw_debug_text(&text.replace('\0', ""), (8., 8.))?;
        }
        if let Some(screen) = &setup {
            canvas.set_draw_color(Color::RGB(34, 31, 45));
            canvas.fill_rect(FRect::new(0., 32., view[2] as f32, 76.))?;
            canvas.set_draw_color(Color::RGB(255, 226, 177));
            canvas.draw_debug_text("Map controller", (8., 42.))?;
            canvas.draw_debug_text(&screen.prompt(), (8., 64.))?;
            canvas.draw_debug_text(
                if touch {
                    "Tap Pad to cancel"
                } else {
                    "Esc to cancel"
                },
                (8., 86.),
            )?;
        }
        #[cfg(target_os = "android")]
        AndroidCheckpoints::service(game.as_mut());
        canvas.present();
        if let Some(debug) = &mut debug {
            debug.frame(Instant::now());
        }
        mixer.update();
        frames += 1;
        if verify && frames >= 5 {
            break;
        }
        std::thread::sleep(TICK.saturating_sub(frame_started.elapsed()));
    }
    if let Some(active) = recording {
        match active.finish() {
            Ok(path) => eprintln!("Recording saved to {}", path.display()),
            Err(error) => eprintln!("{error}"),
        }
    }
    if let Some(session) = relay_session {
        session.close();
    }
    if let Some(game) = &mut game {
        game.autosave(true);
    }
    set_online_playing(false);
    Ok(())
}

#[cfg(target_os = "android")]
static ONLINE_PLAYING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "android")]
struct AndroidCheckpoints {
    enabled: bool,
    requested: u64,
    completed: u64,
}

#[cfg(target_os = "android")]
static ANDROID_CHECKPOINTS: (std::sync::Mutex<AndroidCheckpoints>, std::sync::Condvar) = (
    std::sync::Mutex::new(AndroidCheckpoints { enabled: false, requested: 0, completed: 0 }),
    std::sync::Condvar::new(),
);

#[cfg(target_os = "android")]
struct CheckpointSession;

#[cfg(target_os = "android")]
impl Drop for CheckpointSession {
    fn drop(&mut self) {
        let mut state = ANDROID_CHECKPOINTS.0.lock().unwrap();
        state.enabled = false;
        ANDROID_CHECKPOINTS.1.notify_all();
    }
}

#[cfg(target_os = "android")]
impl AndroidCheckpoints {
    fn enable(enabled: bool) -> CheckpointSession {
        let mut state = ANDROID_CHECKPOINTS.0.lock().unwrap();
        state.enabled = enabled;
        state.completed = state.requested;
        CheckpointSession
    }

    fn service(game: Option<&mut Game>) {
        let requested = {
            let state = ANDROID_CHECKPOINTS.0.lock().unwrap();
            if !state.enabled || state.completed == state.requested {
                return;
            }
            state.requested
        };
        if let Some(game) = game {
            game.autosave(true);
        }
        let mut state = ANDROID_CHECKPOINTS.0.lock().unwrap();
        state.completed = requested;
        ANDROID_CHECKPOINTS.1.notify_all();
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
extern "system" fn Java_org_gamewaffle_player_PlayerActivity_checkpointOfflineGame(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) {
    let mut state = ANDROID_CHECKPOINTS.0.lock().unwrap();
    if !state.enabled {
        return;
    }
    state.requested += 1;
    let requested = state.requested;
    // SDL can block its main thread as soon as Android removes the surface.
    // Ask that thread to finish a save before passing the pause on to SDL.
    drop(ANDROID_CHECKPOINTS.1.wait_timeout_while(state, Duration::from_millis(250), |state| {
        state.enabled && state.completed < requested
    }).unwrap());
}

fn set_online_playing(_playing: bool) {
    #[cfg(target_os = "android")]
    ONLINE_PLAYING.store(_playing, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
extern "system" fn Java_org_gamewaffle_player_PlayerActivity_isOnlinePlaying(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) -> u8 {
    u8::from(ONLINE_PLAYING.load(std::sync::atomic::Ordering::Relaxed))
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
extern "system" fn Java_org_gamewaffle_player_PlayerActivity_runtimeAbi(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) -> i32 {
    gamewaffle_runtime::cartridge::RUNTIME_ABI as i32
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SDL_main(argc: i32, argv: *mut *mut std::ffi::c_char) -> i32 {
    if !(2..=3).contains(&argc) || argv.is_null() {
        return 1;
    }
    let path = unsafe { *argv.add(1) };
    if path.is_null() {
        return 1;
    }
    let path = unsafe { std::ffi::CStr::from_ptr(path) }.to_string_lossy();
    let result = if path == "--online" {
        let local = if argc == 3 {
            let argument = unsafe { *argv.add(2) };
            if argument.is_null() { return 1; }
            Some(PathBuf::from(unsafe { std::ffi::CStr::from_ptr(argument) }.to_string_lossy().as_ref()))
        } else { None };
        run_online(local)
    } else {
        let destination = if argc == 3 {
            let argument = unsafe { *argv.add(2) };
            if argument.is_null() { return 1; }
            Some(PathBuf::from(unsafe { std::ffi::CStr::from_ptr(argument) }.to_string_lossy().as_ref()))
        } else { None };
        run_player(Some(PathBuf::from(path.as_ref())), false, None, false, false, destination, None)
    };
    match result {
        Ok(()) => 0,
        Err(error) => {
            if let Ok(message) = std::ffi::CString::new(error.to_string()) {
                unsafe { sdl3::sys::log::SDL_LogError(0, c"%s".as_ptr(), message.as_ptr()) };
            }
            1
        }
    }
}
