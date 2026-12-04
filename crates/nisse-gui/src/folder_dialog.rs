//! The desktop's own folder dialog, through the portal (org.freedesktop.portal.FileChooser).
//! It shows the dialog of KDE, GNOME etc. and works inside a Flatpak too.

use std::collections::HashMap;
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const PLACE: &str = "/org/freedesktop/portal/desktop";

/// Let the user choose a folder; waits until the dialog is closed. Ok(None) = canceled.
pub fn choose(title: &str, start: Option<&Path>) -> Result<Option<PathBuf>, String> {
    let text = |e: zbus::Error| e.to_string();
    choose_on(&Connection::session().map_err(text)?, title, start).map_err(text)
}

fn choose_on(
    connection: &Connection,
    title: &str,
    start: Option<&Path>,
) -> zbus::Result<Option<PathBuf>> {
    let token = format!("nisse{}", std::process::id());
    // Listen for the answer before asking, so that it can't be missed. The portal makes this path
    // from our name on the bus and the token.
    let me = connection
        .unique_name()
        .map(|n| n.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let expected = format!("{PLACE}/request/{me}/{token}");
    let listen = |path: String| -> zbus::Result<_> {
        let request = Proxy::new(connection, SERVICE, path, "org.freedesktop.portal.Request")?;
        request.receive_signal("Response")
    };
    let mut answers = listen(expected.clone())?;

    let mut options: HashMap<&str, Value> = HashMap::from([
        ("handle_token", Value::from(token.as_str())),
        ("directory", Value::from(true)),
        ("modal", Value::from(true)),
    ]);
    if let Some(folder) = start.filter(|p| p.is_dir()) {
        let mut bytes = folder.as_os_str().as_bytes().to_vec();
        bytes.push(0); // the portal wants it as a C string
        options.insert("current_folder", Value::from(bytes));
    }
    let chooser = Proxy::new(
        connection,
        SERVICE,
        PLACE,
        "org.freedesktop.portal.FileChooser",
    )?;
    let handle: OwnedObjectPath = chooser.call("OpenFile", &("", title, options))?;
    if handle.as_str() != expected {
        answers = listen(handle.as_str().to_string())?; // very old portals choose their own path
    }
    let Some(answer) = answers.next() else {
        return Ok(None);
    };
    let (response, results): (u32, HashMap<String, OwnedValue>) = answer.body().deserialize()?;
    if response != 0 {
        return Ok(None);
    }
    let uris: Vec<String> = match results.get("uris") {
        Some(v) => v.try_clone()?.try_into()?,
        None => Vec::new(),
    };
    Ok(uris.first().and_then(|u| from_uri(u)))
}

/// One of the desktop's appearance settings (org.freedesktop.appearance), as the Settings portal gives it.
/// None: not known (no portal, or it doesn't have that key). Only reads a setting; shows nothing.
pub fn appearance(key: &str) -> Option<u32> {
    let bus = Connection::session().ok()?;
    let settings = Proxy::new(&bus, SERVICE, PLACE, "org.freedesktop.portal.Settings").ok()?;
    let value: OwnedValue = settings
        .call("ReadOne", &("org.freedesktop.appearance", key))
        .ok()?;
    u32::try_from(&value).ok()
}

/// Whether the desktop asks for light colors (color-scheme: 1 = dark, 2 = light, 0 = no preference).
/// None: not known.
pub fn prefers_light() -> Option<bool> {
    match appearance("color-scheme")? {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

/// "file:///a%20b" -> "/a b"
fn from_uri(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file://")?;
    let path = path.strip_prefix("localhost").unwrap_or(path);
    let mut bytes = Vec::new();
    let mut rest = path.bytes();
    while let Some(b) = rest.next() {
        if b != b'%' {
            bytes.push(b);
            continue;
        }
        let hex = [rest.next()?, rest.next()?];
        let hex = std::str::from_utf8(&hex).ok()?;
        bytes.push(u8::from_str_radix(hex, 16).ok()?);
    }
    let path = PathBuf::from(OsString::from_vec(bytes));
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use std::sync::mpsc;

    #[test]
    fn uris() {
        let p = |s: &str| Some(PathBuf::from(s));
        assert_eq!(from_uri("file:///a/b"), p("/a/b"));
        assert_eq!(from_uri("file:///a%20b/%C3%BC"), p("/a b/ü"));
        assert_eq!(from_uri("file://localhost/a"), p("/a"));
        for bad in [
            "http://x/a",
            "file://relative",
            "file:///a%2",
            "file:///%zz",
            "",
        ] {
            assert_eq!(from_uri(bad), None, "{bad}");
        }
    }

    /// Stands in for the desktop's portal: answers every request, and tells what it was asked.
    struct FakePortal {
        answer: (u32, Vec<String>),
        asked: mpsc::Sender<(String, bool, Option<Vec<u8>>)>,
    }

    #[zbus::interface(name = "org.freedesktop.portal.FileChooser")]
    impl FakePortal {
        async fn open_file(
            &self,
            _parent: String,
            title: String,
            options: HashMap<String, OwnedValue>,
            #[zbus(header)] header: zbus::message::Header<'_>,
            #[zbus(connection)] connection: &zbus::Connection,
        ) -> OwnedObjectPath {
            let get = |k: &str| options.get(k).map(|v| v.try_clone().unwrap());
            let directory = get("directory").is_some_and(|v| bool::try_from(v).unwrap());
            let folder = get("current_folder").map(|v| Vec::<u8>::try_from(v).unwrap());
            self.asked.send((title, directory, folder)).unwrap();
            let sender = header.sender().unwrap().to_string();
            let me = sender.trim_start_matches(':').replace('.', "_");
            let token = String::try_from(get("handle_token").unwrap()).unwrap();
            let path = format!("{PLACE}/request/{me}/{token}");
            let (code, uris) = self.answer.clone();
            let results = HashMap::from([("uris", Value::from(uris))]);
            // even before OpenFile has returned: this answer must not be missed
            connection
                .emit_signal(
                    None::<&str>,
                    path.as_str(),
                    "org.freedesktop.portal.Request",
                    "Response",
                    &(code, results),
                )
                .await
                .unwrap();
            OwnedObjectPath::try_from(path).unwrap()
        }
    }

    /// A message bus of its own that can't start services, so no real dialog can appear. (The usual
    /// session configuration would start the desktop's real portal on demand.)
    struct Bus(
        std::process::Child,
        String,
        #[allow(dead_code)] tempfile::TempDir,
    );

    const CONFIG: &str = r#"<busconfig>
  <type>custom</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>"#;

    impl Bus {
        fn start() -> Option<Bus> {
            let dir = tempfile::tempdir().ok()?;
            let config = dir.path().join("bus.conf");
            std::fs::write(&config, CONFIG).ok()?;
            let mut child = Command::new("dbus-daemon")
                .arg(format!("--config-file={}", config.display()))
                .args(["--nofork", "--print-address"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            let mut address = String::new();
            BufReader::new(child.stdout.take()?)
                .read_line(&mut address)
                .ok()?;
            Some(Bus(child, address.trim().to_string(), dir))
        }
        fn connect(&self) -> zbus::blocking::connection::Builder<'_> {
            zbus::blocking::connection::Builder::address(self.1.as_str()).unwrap()
        }
    }

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn asks_the_portal_and_understands_its_answer() {
        let Some(bus) = Bus::start() else {
            println!("skipped: dbus-daemon is not installed");
            return;
        };
        let ask = |code: u32, uris: &[&str], start: Option<&Path>| {
            let (asked, questions) = mpsc::channel();
            let portal = FakePortal {
                answer: (code, uris.iter().map(|u| u.to_string()).collect()),
                asked,
            };
            let _portal = bus
                .connect()
                .serve_at(PLACE, portal)
                .unwrap()
                .name(SERVICE)
                .unwrap()
                .build()
                .unwrap();
            let me = bus.connect().build().unwrap();
            let result = choose_on(&me, "Pick", start).unwrap();
            (result, questions.recv().unwrap())
        };
        let (chosen, asked) = ask(0, &["file:///my%20backup"], Some(Path::new("/")));
        assert_eq!(chosen, Some(PathBuf::from("/my backup")));
        assert_eq!(asked, ("Pick".to_string(), true, Some(b"/\0".to_vec())));
        // canceled, nothing chosen, start folder that isn't there
        assert_eq!(ask(1, &["file:///x"], None).0, None);
        assert_eq!(ask(0, &[], None).0, None);
        let gone = Some(Path::new("/nonexistent/folder"));
        assert_eq!(ask(0, &["file:///x"], gone).1.2, None);
    }

    #[test]
    fn no_portal_is_an_error_not_a_hang() {
        let Some(bus) = Bus::start() else {
            println!("skipped: dbus-daemon is not installed");
            return;
        };
        let me = bus.connect().build().unwrap();
        assert!(choose_on(&me, "Pick", None).is_err());
    }
}
