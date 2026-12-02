//! Windows drives that aren't mounted yet, and mounting one read-only, through UDisks2 on the system bus
//! (<https://storaged.org/doc/udisks2-api/latest/>). Listing only reads (Migrate Games does it when it
//! opens); mounting and unmounting happen only on the user's button, or when Nisse closes (its own).

use std::collections::HashMap;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const SERVICE: &str = "org.freedesktop.UDisks2";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";

/// A Windows drive (NTFS) that isn't mounted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    /// UDisks' object for it.
    pub object: String,
    /// What to show: its name, else its label, else the device.
    pub name: String,
    pub size: u64,
}

type Properties = HashMap<String, OwnedValue>;
type Objects = HashMap<OwnedObjectPath, HashMap<String, Properties>>;

fn text(v: Option<&OwnedValue>) -> String {
    v.and_then(|v| String::try_from(v.try_clone().ok()?).ok())
        .unwrap_or_default()
}

fn flag(v: Option<&OwnedValue>) -> bool {
    v.and_then(|v| bool::try_from(v).ok()).unwrap_or(false)
}

/// A byte string, which UDisks ends with a 0.
fn bytes(v: Option<&OwnedValue>) -> PathBuf {
    let mut b = v
        .and_then(|v| Vec::<u8>::try_from(v.try_clone().ok()?).ok())
        .unwrap_or_default();
    if b.last() == Some(&0) {
        b.pop();
    }
    PathBuf::from(OsString::from_vec(b))
}

/// The NTFS drives in what UDisks knows that aren't mounted and aren't to be hidden.
fn windows_disks(all: &Objects) -> Vec<Disk> {
    let mut out: Vec<Disk> = all
        .iter()
        .filter_map(|(path, ifaces)| {
            let block = ifaces.get(BLOCK)?;
            let fs = ifaces.get(FILESYSTEM)?;
            let mounted = fs.get("MountPoints").and_then(|v| {
                let points = Vec::<Vec<u8>>::try_from(v.try_clone().ok()?).ok()?;
                Some(!points.is_empty())
            });
            let ntfs = text(block.get("IdType")) == "ntfs";
            if !ntfs || mounted != Some(false) || flag(block.get("HintIgnore")) {
                return None;
            }
            let name = [text(block.get("HintName")), text(block.get("IdLabel"))]
                .into_iter()
                .find(|n| !n.is_empty())
                .unwrap_or_else(|| {
                    let device = bytes(block.get("PreferredDevice"));
                    device.display().to_string()
                });
            Some(Disk {
                object: path.to_string(),
                name,
                size: block
                    .get("Size")
                    .and_then(|v| u64::try_from(v).ok())
                    .unwrap_or(0),
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name).then(a.object.cmp(&b.object)));
    out
}

pub fn list() -> Result<Vec<Disk>, String> {
    let text = |e: zbus::Error| e.to_string();
    let bus = Connection::system().map_err(text)?;
    let manager = Proxy::new(
        &bus,
        SERVICE,
        "/org/freedesktop/UDisks2",
        "org.freedesktop.DBus.ObjectManager",
    )
    .map_err(text)?;
    let all: Objects = manager.call("GetManagedObjects", &()).map_err(text)?;
    Ok(windows_disks(&all))
}

/// Mount it read-only. The desktop may ask for a password first (for drives inside the PC). Returns where
/// it is mounted.
pub fn mount(object: &str) -> Result<PathBuf, String> {
    let text = |e: zbus::Error| e.to_string();
    let bus = Connection::system().map_err(text)?;
    let fs = Proxy::new(&bus, SERVICE, object, FILESYSTEM).map_err(text)?;
    let options: HashMap<&str, Value> = HashMap::from([("options", Value::from("ro"))]);
    let place: String = fs.call("Mount", &(options,)).map_err(text)?;
    Ok(PathBuf::from(place))
}

/// Unmount what `mount` mounted. UDisks lets the user who mounted it do that without asking.
pub fn unmount(object: &str) -> Result<(), String> {
    let text = |e: zbus::Error| e.to_string();
    let bus = Connection::system().map_err(text)?;
    let fs = Proxy::new(&bus, SERVICE, object, FILESYSTEM).map_err(text)?;
    let options: HashMap<&str, Value> = HashMap::new();
    fs.call::<_, _, ()>("Unmount", &(options,)).map_err(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(list: Vec<(&str, Value)>) -> Properties {
        list.into_iter()
            .map(|(k, v)| (k.to_string(), OwnedValue::try_from(v).unwrap()))
            .collect()
    }

    #[test]
    fn only_windows_drives_that_are_not_mounted() {
        let disk = |kind: &str, label: &str, mounted: bool, ignore: bool| {
            let points: Vec<Vec<u8>> = if mounted {
                vec![b"/run/media/x\0".to_vec()]
            } else {
                Vec::new()
            };
            HashMap::from([
                (
                    BLOCK.to_string(),
                    props(vec![
                        ("IdType", Value::from(kind)),
                        ("IdLabel", Value::from(label)),
                        ("HintIgnore", Value::from(ignore)),
                        ("Size", Value::from(1000u64)),
                        ("PreferredDevice", Value::from(b"/dev/sdz1\0".to_vec())),
                    ]),
                ),
                (
                    FILESYSTEM.to_string(),
                    props(vec![("MountPoints", Value::from(points))]),
                ),
            ])
        };
        let path = |n: &str| {
            OwnedObjectPath::try_from(format!("/org/freedesktop/UDisks2/block_devices/{n}"))
                .unwrap()
        };
        let all: Objects = HashMap::from([
            (path("a"), disk("ntfs", "Games", false, false)),
            (path("b"), disk("ntfs", "", false, false)),
            (path("c"), disk("ntfs", "Mounted", true, false)),
            (path("d"), disk("ntfs", "Recovery", false, true)),
            (path("e"), disk("ext4", "Linux", false, false)),
        ]);
        let found = windows_disks(&all);
        let names: Vec<&str> = found.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["/dev/sdz1", "Games"]);
        assert!(found[1].object.ends_with("/a") && found[1].size == 1000);
    }
}
