//! The entry in the menu of the desktop. Without one the desktop doesn't know
//! what a window with our name is: it gets no icon on Wayland, and the portal
//! refuses to give us a shortcut. Its actions are in the menu of the taskbar,
//! and KRunner finds them by their names.
use super::ID;
use anyhow::{Context, Result};
use snipbara_engine::errors::Note;
use std::{
    ffi::OsStr,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

/// Tells our own entry from one that a package has brought.
const OURS: &str = "X-Snipbara-Written=true";

fn data() -> Result<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|dir| dir.join(".local/share")))
        .context("No folder for menu entries")
}

/// What starts Snipbara again. An AppImage runs from a folder that is gone
/// once it quits, and only its own file stays.
fn program() -> Result<PathBuf> {
    #[expect(
        clippy::disallowed_methods,
        reason = "This is where it is made to last"
    )]
    let own = std::env::current_exe()?;
    let [folder, image] = ["APPDIR", "APPIMAGE"].map(std::env::var_os);
    Ok(lasting(own, folder.as_deref(), image.as_deref()))
}

/// Whoever starts Snipbara from another AppImage hands down its variables.
fn lasting(own: PathBuf, folder: Option<&OsStr>, image: Option<&OsStr>) -> PathBuf {
    match (folder, image) {
        (Some(folder), Some(image)) if own.starts_with(folder) => image.into(),
        _ => own,
    }
}

/// Add it, or bring it up to date after Snipbara has moved.
pub fn write() -> Result<()> {
    let data = data()?;
    let name = format!("applications/{ID}.desktop");
    let path = data.join(&name);
    let old = match fs::read_to_string(&path) {
        Ok(old) => Some(old),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    if old.as_ref().is_some_and(|old| !old.contains(OURS)) {
        return Ok(());
    }
    let shared = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let shared = if shared.is_empty() {
        "/usr/local/share:/usr/share"
    } else {
        &shared
    };
    if old.is_none() && std::env::split_paths(shared).any(|dir| dir.join(&name).exists()) {
        return Ok(());
    }
    let new = text(&program()?)?;
    if old.as_ref() == Some(&new) {
        return Ok(());
    }
    refresh_login().or_note("It may not start at login");
    let icon = format!("icons/hicolor/128x128/apps/{ID}.png");
    put(&data.join(icon), crate::draw::LOGO).or_note("No icon for the menu");
    put(&path, new.as_bytes())
}

/// What the desktop starts at login. People can also see it and turn it off in
/// its own settings.
fn autostart() -> Result<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|dir| dir.join(".config")))
        .context("No folder for what starts at login")?;
    Ok(config.join(format!("autostart/{ID}.desktop")))
}

/// Whether the desktop opens Snipbara at login.
pub fn starts() -> bool {
    let text = autostart().and_then(|path| Ok(fs::read_to_string(path)?));
    text.is_ok_and(|text| enabled(&text))
}

/// Desktops turn it off with one of these lines and keep the file.
fn enabled(text: &str) -> bool {
    let off = ["Hidden=true", "X-GNOME-Autostart-enabled=false"];
    !text.lines().any(|line| off.contains(&line.trim()))
}

/// Snipbara has another place now, maybe.
fn refresh_login() -> Result<()> {
    let path = autostart()?;
    if !path.exists() {
        return Ok(());
    }
    let (old, new) = (fs::read_to_string(&path)?, login(&program()?)?);
    if old.contains(OURS) && enabled(&old) && old != new {
        put(&path, new.as_bytes())?;
    }
    Ok(())
}

pub fn start_at_login(on: bool) -> Result<()> {
    let path = autostart()?;
    if on {
        return put(&path, login(&program()?)?.as_bytes());
    }
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        Ok(()) | Err(_) => Ok(()),
    }
}

/// It waits in the tray then.
fn login(program: &Path) -> Result<String> {
    let program = quoted(program.to_str().context("An unusual path to Snipbara")?);
    Ok(format!(
        "[Desktop Entry]
Type=Application
Name=Snipbara
Comment=Record the screen or take a picture of it
Exec={program} --login
Icon={ID}
Terminal=false
{OURS}
"
    ))
}

/// Nobody ever reads half of it.
fn put(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("No folder")?;
    fs::create_dir_all(dir)?;
    let mut file = tempfile::Builder::new()
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o644))
        .tempfile_in(dir)?;
    file.write_all(bytes)?;
    file.persist(path)?;
    Ok(())
}

fn text(program: &Path) -> Result<String> {
    let program = quoted(program.to_str().context("An unusual path to Snipbara")?);
    Ok(format!(
        "[Desktop Entry]
Type=Application
Name=Snipbara
GenericName=Screen Recorder
Comment=Record the screen or take a picture of it
Exec={program} %F
Icon={ID}
Terminal=false
StartupNotify=false
StartupWMClass={ID}
Categories=AudioVideo;Video;Recorder;
Keywords=screenshot;screencast;capture;snip;record;video;
MimeType=image/png;
Actions=picture;again;film;last;text;recent;settings;
{OURS}

[Desktop Action picture]
Name=Take a Picture
Exec={program} --picture

[Desktop Action again]
Name=Capture the Same Area Again
Exec={program} --again

[Desktop Action film]
Name=Record the Screen
Exec={program} --record

[Desktop Action last]
Name=Keep the Last Minute
Exec={program} --last

[Desktop Action text]
Name=Copy Text from the Screen
Exec={program} --text

[Desktop Action recent]
Name=Recent Captures
Exec={program} --recent

[Desktop Action settings]
Name=Settings
Exec={program} --settings
"
    ))
}

/// In quotes, some characters need a backslash, and the file needs another one
/// for each of those. A percent sign would be a placeholder.
fn quoted(program: &str) -> String {
    let mut out = String::from('"');
    for c in program.chars() {
        match c {
            '\\' => out.push_str(r"\\\\"),
            '"' | '`' | '$' => out.extend([r"\\", c.encode_utf8(&mut [0; 4])]),
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
    }
    out + "\""
}

/// KDE and GNOME both keep the file when someone turns it off there.
#[test]
fn someone_can_turn_off_the_start_at_login_elsewhere() {
    let text = login(Path::new("/a b/snipbara")).unwrap();
    assert!(text.contains("Exec=\"/a b/snipbara\" --login\n"));
    assert!(enabled(&text));
    assert!(!enabled(&format!("{text}Hidden=true\n")));
    assert!(!enabled(&format!(
        "{text}X-GNOME-Autostart-enabled=false\n"
    )));
}

#[test]
fn any_path_works_in_the_menu() {
    let exec = |path: &str| {
        let text = text(Path::new(path)).unwrap();
        let line = text.lines().find_map(|l| l.strip_prefix("Exec="));
        line.unwrap().to_owned()
    };
    assert_eq!(exec("/a/snipbara"), r#""/a/snipbara" %F"#);
    assert_eq!(exec("/a b/50%/snipbara"), r#""/a b/50%%/snipbara" %F"#);
    assert_eq!(exec(r#"/$a/"b"\c"#), r#""/\\$a/\\"b\\"\\\\c" %F"#);
}

#[test]
fn the_menu_starts_an_appimage_and_not_the_folder_it_runs_from() {
    let path = |own: &str| {
        let (folder, image) = (OsStr::new("/tmp/.mount_x"), OsStr::new("/a/Snip.AppImage"));
        lasting(own.into(), Some(folder), Some(image))
    };
    let inside = path("/tmp/.mount_x/usr/bin/snipbara");
    assert_eq!(inside, Path::new("/a/Snip.AppImage"));
    // A terminal that is an AppImage itself.
    assert_eq!(path("/usr/bin/snipbara"), Path::new("/usr/bin/snipbara"));
}
