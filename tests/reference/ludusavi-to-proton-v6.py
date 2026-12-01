#!/usr/bin/env python3
"""ludusavi-to-proton - put a Windows Ludusavi backup into Linux Steam/Proton prefixes.

Ludusavi can't restore a Windows backup on Linux by itself (its docs say so). This script reads
the backup (Ludusavi's default "simple" format) and copies each game's files to where the game
looks for them under Proton:

  C:/Users/<you>/...                      -> <library>/steamapps/compatdata/<appid>/pfx/drive_c/users/steamuser/...
  <Windows Steam folder>/userdata/...     -> ~/.local/share/Steam/userdata/...
  other C:/...                            -> <library>/steamapps/compatdata/<appid>/pfx/drive_c/...
  <any drive>/.../steamapps/common/<dir>/ -> the game's Linux install folder (same <dir>)
  registry.reg                            -> printed as a command for you to import (not done automatically)
  Steam/userdata/.../remotecache.vdf      -> NOT restored: Steam's own record of what it last synced (left to Steam)

Safe by default:
  * Without --apply it only PRINTS what it would do (dry run).
  * With --apply, an existing file that differs is kept as <name>.before-ludusavi, never deleted.
  * A game whose prefix doesn't exist yet is skipped: start that game once in Steam, quit, run again,
    or use --create-prefix (needs proton-prefix-create, Steam closed).
  * Folder names are matched regardless of upper/lower case (e.g. a "my games" folder that Steam Cloud
    already created is reused instead of making a second "My Games" next to it).

Usage:
  ludusavi-to-proton /run/media/.../ludusavi-backup              # dry run, all games
  ludusavi-to-proton /run/media/.../ludusavi-backup --apply
  ludusavi-to-proton BACKUP --only "Furi" "The Wolf Among Us"   # some games (Ludusavi names, any case)
  ludusavi-to-proton BACKUP --only "Dishonored" --saves-only    # skip settings files (Ludusavi tags them "config")
--saves-only: copy only files Ludusavi's manifest tags as saves; settings ("config") files are skipped,
  because Windows settings can break a game under Proton. Files the manifest doesn't cover are still
  copied and marked "type unknown" so you can see them. Exception: if the manifest tags NO file of a game
  as a save (e.g. Phoenix Wright Trilogy keeps progress in a "config" file), its files are copied anyway
  and marked with a warning.
--create-prefix: for games without a prefix, create it first with proton-prefix-create (Steam must be
  closed). The Proton is taken from the game's Steam setting (Properties > Compatibility, if forced);
  otherwise from --proton DIR. Without either, the game is skipped with a hint.
Options: --manifest FILE (Ludusavi manifest.yaml; default: Ludusavi's own copy, else download)
         --proton DIR (Proton folder for --create-prefix when the game has no forced Steam setting)
Needs: python-yaml; protontricks only for registry saves (CachyOS: sudo pacman -S --needed python-yaml protontricks)
"""
import glob, os, re, shutil, subprocess, sys, urllib.request
import yaml

try:
    from yaml import CSafeLoader as Loader
except ImportError:
    from yaml import SafeLoader as Loader

HOME = os.path.expanduser("~")
STEAM_ROOTS = [f"{HOME}/.local/share/Steam", f"{HOME}/.steam/steam"]
MANIFEST_URL = "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml"
MANIFEST = {}
# Files Steam itself maintains inside userdata/<id>/<appid>/ - restoring Windows copies could confuse Steam Cloud.
STEAM_OWN_FILES = {"remotecache.vdf"}
MANIFEST_CANDIDATES = [
    f"{HOME}/.config/ludusavi/manifest.yaml",
    f"{HOME}/.var/app/com.github.mtkennerly.ludusavi/config/ludusavi/manifest.yaml",
]


# ---------- Steam side ----------
def steam_root():
    for r in STEAM_ROOTS:
        if os.path.isfile(f"{r}/steamapps/libraryfolders.vdf"):
            return os.path.realpath(r)
    sys.exit("Steam not found (no steamapps/libraryfolders.vdf under ~/.local/share/Steam).")


def libraries(root):
    txt = open(f"{root}/steamapps/libraryfolders.vdf", encoding="utf-8", errors="replace").read()
    libs = [p.replace("\\\\", "\\") for p in re.findall(r'"path"\s+"([^"]+)"', txt)]
    libs = [l for l in libs if os.path.isdir(f"{l}/steamapps")]
    return libs or [root]


def installed_games(libs):
    """appid -> {'lib':..., 'installdir':..., 'name':...}"""
    games = {}
    for lib in libs:
        sa = f"{lib}/steamapps"
        for f in os.listdir(sa):
            m = re.fullmatch(r"appmanifest_(\d+)\.acf", f)
            if not m:
                continue
            txt = open(f"{sa}/{f}", encoding="utf-8", errors="replace").read()
            d = dict(re.findall(r'"(installdir|name)"\s+"([^"]*)"', txt))
            games[int(m.group(1))] = {"lib": lib, "installdir": d.get("installdir", ""), "name": d.get("name", "")}
    return games


def find_prefix(appid, libs):
    for lib in libs:
        p = f"{lib}/steamapps/compatdata/{appid}/pfx"
        if os.path.isdir(f"{p}/drive_c"):
            return p
    return None


def vdf_load(path):
    """Minimal Valve KeyValues (text VDF) reader. Keys are lower-cased."""
    try:
        txt = open(path, encoding="utf-8", errors="replace").read()
    except OSError:
        return {}
    toks = re.findall(r'"((?:[^"\\]|\\.)*)"|([{}])', txt)
    pos = 0

    def block():
        nonlocal pos
        d = {}
        while pos < len(toks):
            s, br = toks[pos]
            pos += 1
            if br == "}":
                return d
            if br == "{":
                continue
            if pos < len(toks) and toks[pos][1] == "{":
                pos += 1
                d[s.lower()] = block()
            elif pos < len(toks):
                d[s.lower()] = toks[pos][0]
                pos += 1
        return d
    return block()


def tool_dir_ok(d):
    return bool(d) and os.path.isfile(os.path.join(d, "proton")) and os.access(os.path.join(d, "proton"), os.X_OK)


def resolve_tool(name, root, libs):
    """Steam compat tool internal name (e.g. proton_experimental, GE-Proton11-11) -> folder with 'proton'."""
    # Custom tools: compatibilitytools.d/<dir>/compatibilitytool.vdf
    for base in (f"{root}/compatibilitytools.d", "/usr/share/steam/compatibilitytools.d"):
        for vdf in sorted(glob.glob(f"{base}/*/compatibilitytool.vdf")):
            tools = vdf_load(vdf).get("compatibilitytools", {}).get("compat_tools", {})
            for tname, info in tools.items():
                if tname == name.lower() and isinstance(info, dict):
                    d = os.path.normpath(os.path.join(os.path.dirname(vdf), info.get("install_path", ".")))
                    if tool_dir_ok(d):
                        return d
    # Valve tools live in steamapps/common like games
    if name.lower() == "proton_experimental":
        pats = [r"Proton - Experimental"]
    elif name.lower() == "proton_hotfix":
        pats = [r"Proton Hotfix"]
    else:
        m = re.fullmatch(r"proton_(\d+)", name.lower())
        pats = [rf"Proton {m.group(1)}\.\d+.*"] if m else []
    for lib in libs:
        for pat in pats:
            for d in sorted(glob.glob(f"{lib}/steamapps/common/Proton*")):
                if re.fullmatch(pat, os.path.basename(d)) and tool_dir_ok(d):
                    return d
    return None


def proton_for(appid, root, libs, override):
    """(folder, how) for --create-prefix, or (None, reason)."""
    mapping = vdf_load(f"{root}/config/config.vdf")
    for k in ("installconfigstore", "software", "valve", "steam", "compattoolmapping"):
        mapping = mapping.get(k, {}) if isinstance(mapping, dict) else {}
    for key, label in ((str(appid), "game's Steam setting"), ("0", "Steam default setting")):
        ent = mapping.get(key) if isinstance(mapping, dict) else None
        name = ent.get("name", "") if isinstance(ent, dict) else ""
        if name:
            if key == "0" and override:
                break                      # explicit --proton beats the global default
            d = resolve_tool(name, root, libs)
            return (d, f"{label}: {name}") if d else (None, f"{label} is '{name}' but its folder was not found - use --proton DIR")
    if override:
        return (override, "--proton") if tool_dir_ok(override) else (None, f"--proton {override}: no executable 'proton' there")
    return None, "no Proton forced for this game in Steam - check Properties > Compatibility and add --proton DIR"


def ci_path(path):
    """Return path with each missing component replaced by an existing entry that differs only in
    upper/lower case (if exactly one exists). Components that exist as written are kept."""
    if not path.startswith("/"):
        return path
    parts = path.split("/")[1:]
    cur = "/"
    for i, part in enumerate(parts):
        nxt = os.path.join(cur, part)
        if os.path.lexists(nxt):
            cur = nxt
            continue
        try:
            hits = [e for e in os.listdir(cur) if e.casefold() == part.casefold()]
        except OSError:
            hits = []
        if len(hits) == 1:
            cur = os.path.join(cur, hits[0])
            continue
        return os.path.join(cur, *parts[i:])
    return cur


# ---------- Ludusavi side ----------
def load_manifest(path):
    if not path:
        path = next((p for p in MANIFEST_CANDIDATES if os.path.isfile(p)), None)
    if not path:
        path = "/tmp/ludusavi-manifest.yaml"
        if not os.path.isfile(path):
            print("Downloading Ludusavi manifest (~17 MB) ...")
            urllib.request.urlretrieve(MANIFEST_URL, path)
    print(f"Manifest: {path}")
    man = yaml.load(open(path, encoding="utf-8"), Loader=Loader)
    global MANIFEST
    MANIFEST = man
    ids = {}  # name -> [main Steam AppID, other editions' AppIDs...]
    for name, g in man.items():
        g = g or {}
        sid = (g.get("steam") or {}).get("id")
        extra = (g.get("id") or {}).get("steamExtra") or []
        cand = ([int(sid)] if sid else []) + [int(x) for x in extra]
        if cand:
            ids[name] = cand
    return ids


def backup_games(backup_dir):
    for entry in sorted(os.listdir(backup_dir)):
        gdir = os.path.join(backup_dir, entry)
        mp = os.path.join(gdir, "mapping.yaml")
        if os.path.isfile(mp):
            yield gdir, yaml.load(open(mp, encoding="utf-8"), Loader=Loader)


def windows_user(paths):
    for p in paths:
        m = re.match(r"^[A-Za-z]:/Users/([^/]+)/", p)
        if m and m.group(1).lower() not in ("public", "default"):
            return m.group(1)
    return None


# Where each Ludusavi placeholder lives inside a Proton prefix (U = .../drive_c/users/steamuser)
PFX_DIRS = {
    "<home>": "U", "<winDocuments>": "U/Documents", "<winAppData>": "U/AppData/Roaming",
    "<winLocalAppData>": "U/AppData/Local", "<winLocalAppDataLow>": "U/AppData/LocalLow",
    "<winPublic>": "C/users/Public", "<winProgramData>": "C/ProgramData", "<winDir>": "C/windows",
}
# What the Windows path just before the matched part should look like (None = any, e.g. a
# Documents folder the user moved to another drive)
PFX_HINT = {
    "<home>": r"^[A-Za-z]:/Users/[^/]+$", "<winDocuments>": None,
    "<winAppData>": r"/AppData/Roaming$", "<winLocalAppData>": r"/AppData/Local$",
    "<winLocalAppDataLow>": r"/AppData/LocalLow$", "<winPublic>": r"^[A-Za-z]:/Users/Public$",
    "<winProgramData>": r"^[A-Za-z]:/ProgramData$", "<winDir>": r"^[A-Za-z]:/Windows$",
}


def _rest_regex(rest, installdir):
    out = []
    for part in re.split(r"(<[A-Za-z]+>|\*\*|\*|\?)", rest):
        if part in ("<storeUserId>", "<osUserName>"):
            out.append(r"[^/]+")
        elif part == "<storeGameId>":
            out.append(r"\d+")
        elif part == "<game>":
            out.append(re.escape(installdir) if installdir else r"[^/]+")
        elif part == "**":
            out.append(r".*")
        elif part == "*":
            out.append(r"[^/]*")
        elif part == "?":
            out.append(r"[^/]")
        elif part.startswith("<"):
            return None          # placeholder we can't map
        else:
            out.append(re.escape(part))
    return "".join(out)


def manifest_target(name, win_path, prefix, installdir):
    """Use the game's Ludusavi manifest entry to find where a Windows save belongs in the prefix.
    Works even if Documents/AppData were moved to another drive on Windows."""
    if not prefix:
        return None
    best = None
    for pattern, info in ((MANIFEST.get(name) or {}).get("files") or {}).items():
        whens = (info or {}).get("when") or [{}]
        if not any((w or {}).get("os") in (None, "windows") for w in whens):
            continue
        m = re.match(r"^(<[A-Za-z]+>)/(.+)$", pattern)
        if not m or m.group(1) not in PFX_DIRS:
            continue
        ph, rest = m.groups()
        rx = _rest_regex(rest, installdir)
        if rx is None:
            continue
        hit = re.search(rf"/({rx})(/.*)?$", win_path, re.I)
        if not hit:
            continue
        before = win_path[:hit.start()]
        hint = PFX_HINT.get(ph)
        if hint and not re.search(hint, before, re.I):
            continue
        tail = win_path[hit.start() + 1:]
        base = PFX_DIRS[ph].replace("U", f"{prefix}/drive_c/users/steamuser", 1) if PFX_DIRS[ph].startswith("U") \
            else PFX_DIRS[ph].replace("C", f"{prefix}/drive_c", 1)
        cand = (len(hit.group(1)), f"{base}/{tail}", f"manifest {ph}")
        if best is None or cand[0] > best[0]:
            best = cand
    return (best[1], best[2]) if best else None


def target_for(win_path, appid, prefix, game, steam_root_dir, winuser, name=""):
    """Return (linux_path or None, reason)."""
    p = win_path.replace("\\", "/")
    m = re.search(r"/steamapps/common/([^/]+)/(.*)$", p, re.I)
    if m and game:
        if m.group(1).lower() != game["installdir"].lower():
            return None, "install folder name differs"
        return f"{game['lib']}/steamapps/common/{game['installdir']}/{m.group(2)}", "game folder"
    m = re.match(r"^[A-Za-z]:/(?:.*/)?Steam/userdata/(.*)$", p, re.I)
    if m:
        return f"{steam_root_dir}/userdata/{m.group(1)}", "Steam userdata"
    if not prefix:
        return None, "no prefix yet - start the game once in Steam, quit, run again"
    mt = manifest_target(name, p, prefix, game["installdir"] if game else "")
    if mt:
        return mt
    if winuser:
        m = re.match(rf"^[A-Za-z]:/Users/{re.escape(winuser)}/(.*)$", p, re.I)
        if m:
            rest = m.group(1)
            base = f"{prefix}/drive_c/users/steamuser"
            if rest.startswith("Documents/") and not os.path.isdir(f"{base}/Documents") \
                    and os.path.isdir(f"{base}/My Documents"):
                rest = "My Documents/" + rest[len("Documents/"):]
            return f"{base}/{rest}", "prefix user folder"
    m = re.match(r"^[Cc]:/(.*)$", p)
    if m:
        return f"{prefix}/drive_c/{m.group(1)}", "prefix C:"
    return None, "not on C: and not in a Steam game folder"


# Files the manifest tags "config" that actually hold progress. Ren'Py docs: persistent data stores
# unlocks (e.g. an unlockable gallery), not settings.
PROGRESS_FILES = {"persistent"}

# placeholder -> what the Windows path just before the matched part must end with
TAG_HINT = dict(PFX_HINT, **{"<root>": None, "<base>": r"/steamapps/common$"})


def file_tags(name, win_path, installdir):
    """Tags ("save", "config") of the manifest pattern that best matches this backed-up Windows file,
    or None if no Windows pattern of the game matches."""
    p = win_path.replace("\\", "/")
    best = None
    for pattern, info in ((MANIFEST.get(name) or {}).get("files") or {}).items():
        whens = (info or {}).get("when") or [{}]
        if not any((w or {}).get("os") in (None, "windows") for w in whens):
            continue
        m = re.match(r"^(<[A-Za-z]+>)/(.+)$", pattern)
        if not m or m.group(1) not in TAG_HINT:
            continue
        ph, rest = m.groups()
        rx = _rest_regex(rest, installdir)
        if rx is None:
            continue
        if ph == "<base>":
            if not installdir:
                continue
            rx = re.escape(installdir) + "/" + rx
        hit = re.search(rf"/({rx})(/.*)?$", p, re.I)
        if not hit:
            continue
        hint = TAG_HINT.get(ph)
        if hint and not re.search(hint, p[:hit.start()], re.I):
            continue
        cand = (len(hit.group(1)), set((info or {}).get("tags") or []))
        if best is None or cand[0] > best[0]:
            best = cand
    return best[1] if best else None


def manifest_has_saves(name):
    files = (MANIFEST.get(name) or {}).get("files") or {}
    return any("save" in ((info or {}).get("tags") or []) for info in files.values())


def same_file(a, b):
    try:
        return os.path.getsize(a) == os.path.getsize(b) and open(a, "rb").read() == open(b, "rb").read()
    except OSError:
        return False


def main():
    args = sys.argv[1:]
    if not args or args[0].startswith("-") or not os.path.isdir(args[0]):
        sys.exit(__doc__)
    backup_dir = args[0]
    apply = "--apply" in args
    saves_only = "--saves-only" in args
    only = set()
    if "--only" in args:
        for a in args[args.index("--only") + 1:]:
            if a.startswith("--"):
                break
            only.add(a.lower())
    manifest = args[args.index("--manifest") + 1] if "--manifest" in args else None
    create = "--create-prefix" in args
    proton_arg = None
    if "--proton" in args:
        i = args.index("--proton")
        if i + 1 >= len(args) or args[i + 1].startswith("--"):
            sys.exit("--proton needs a folder")
        proton_arg = os.path.abspath(args[i + 1])
    if create and not shutil.which("proton-prefix-create"):
        sys.exit("--create-prefix needs proton-prefix-create in your PATH (~/.local/bin).")

    root = steam_root()
    libs = libraries(root)
    installed = installed_games(libs)
    ids = load_manifest(manifest)
    print(f"Steam libraries: {', '.join(libs)}")
    print("MODE: APPLY (copying)" if apply else "MODE: DRY RUN (nothing is copied; add --apply)")
    if saves_only:
        print("SAVES ONLY: settings files are skipped")
    if create:
        print("CREATE PREFIX: missing prefixes are created first (Steam must be closed)")
    print()

    totals = {"copied": 0, "same": 0, "kept_old": 0, "skipped": 0, "steam_own": 0, "settings": 0}
    regs, todo, seen = [], [], set()
    for gdir, mapping in backup_games(backup_dir):
        name = mapping.get("name", os.path.basename(gdir))
        if only and name.lower() not in only:
            continue
        seen.add(name.lower())
        backups = mapping.get("backups") or []
        if not backups:
            continue
        full = backups[-1]
        if full.get("children"):
            print(f"! {name}: has differential backups; using the full backup only.")
        bname = full.get("name", ".")
        drives = {v: k for k, v in (mapping.get("drives") or {}).items()}  # "C:" -> "drive-C"
        files = list((full.get("files") or {}).keys())
        cand = ids.get(name, [])
        # Use the edition that is installed (e.g. "Fallout 3" backup -> installed GOTY 22370).
        appid = next((a for a in cand if a in installed), cand[0] if cand else None)
        game = installed.get(appid) if appid else None
        prefix = find_prefix(appid, libs) if appid else None
        winuser = windows_user(files)
        state = ("not installed on Linux" if appid and not game else
                 "no Steam AppID in manifest" if not appid else
                 "prefix OK" if prefix else "NO PREFIX YET")
        print(f"== {name}  (appid {appid or '?'}, {len(files)} files, {state})")
        if not appid or not game:
            totals["skipped"] += len(files)
            todo.append(f"{name}: {state}")
            continue
        cant_create = ""
        if not prefix and create:
            pdir, how = proton_for(appid, root, libs, proton_arg)
            if not pdir:
                print(f"   CANNOT CREATE PREFIX: {how}")
                cant_create = how
            elif not apply:
                print(f"   would create the prefix with: {pdir}  ({how})")
                prefix = f"{game['lib']}/steamapps/compatdata/{appid}/pfx"   # where it will be
            else:
                print(f"   creating the prefix with: {pdir}  ({how})")
                rc = subprocess.run(["proton-prefix-create", str(appid), "--proton", pdir]).returncode
                prefix = find_prefix(appid, libs) if rc == 0 else None
                if not prefix:
                    print(f"   PREFIX NOT CREATED (proton-prefix-create exit code {rc}) - nothing copied for this game")
                    totals["skipped"] += len(files)
                    todo.append(f"{name}: prefix creation failed (see output above)")
                    continue
        no_save_tags = saves_only and bool((MANIFEST.get(name) or {}).get("files")) and not manifest_has_saves(name)
        if no_save_tags:
            print("   NOTE: Ludusavi tags no file of this game as a save, so its 'settings' files may hold progress"
                  " - copying them anyway")

        missing_prefix = False
        for wp in files:
            if "/userdata/" in wp.replace("\\", "/").lower() and os.path.basename(wp).lower() in STEAM_OWN_FILES:
                totals["steam_own"] += 1
                print(f"   SKIP {wp}  (Steam's own sync record - left to Steam)")
                continue
            kind = ""
            if saves_only:
                tags = file_tags(name, wp, game["installdir"])
                if tags is not None and "save" not in tags and os.path.basename(wp).lower() in PROGRESS_FILES:
                    tags = None          # tagged config, but holds progress -> always copy
                    kind = "  (Ren'Py unlocks - always copied)"
                elif tags is not None and "save" not in tags and no_save_tags:
                    tags = None
                    kind = "  (tagged settings, but the game has no save-tagged files - copied as possible save)"
                elif tags is not None and "save" not in tags:
                    totals["settings"] += 1
                    print(f"   SKIP {wp}  (settings file - --saves-only)")
                    continue
                if not kind:
                    kind = "  (type unknown - not in the manifest)" if tags is None else ""
            drive = wp[:2] if re.match(r"^[A-Za-z]:", wp) else ""
            folder = drives.get(drive, f"drive-{drive.rstrip(':')}" if drive else "drive-0")
            src = os.path.join(gdir, bname, folder, wp[3:] if drive else wp.lstrip("/"))
            dst, why = target_for(wp, appid, prefix, game, root, winuser, name)
            if dst:
                dst = ci_path(dst)
            if not os.path.isfile(src):
                src = ci_path(src)
            if not dst:
                totals["skipped"] += 1
                print(f"   SKIP {wp}  ({why})")
                missing_prefix |= why.startswith("no prefix")
                continue
            if not os.path.isfile(src):
                totals["skipped"] += 1
                print(f"   MISSING IN BACKUP {src}")
                continue
            if os.path.isfile(dst) and same_file(src, dst):
                totals["same"] += 1
                continue
            action = "copy"
            if os.path.exists(dst):
                action = "copy (old file kept as .before-ludusavi)"
                totals["kept_old"] += 1
            print(f"   {action}: {wp}{kind}\n        -> {dst}   [{why}]")
            if apply:
                os.makedirs(os.path.dirname(dst), exist_ok=True)
                if os.path.exists(dst):
                    keep, n = dst + ".before-ludusavi", 1
                    while os.path.exists(keep):      # never overwrite an earlier kept copy
                        n += 1
                        keep = f"{dst}.before-ludusavi-{n}"
                    os.replace(dst, keep)
                shutil.copy2(src, dst)
            totals["copied"] += 1
        if missing_prefix and cant_create:
            todo.append(f"{name}: prefix not created - {cant_create}")
        elif missing_prefix:
            todo.append(f"{name}: start it once in Steam, quit, then run this again (or use --create-prefix)")
        for regname in ("registry.reg", "registry.yaml"):
            rp = os.path.normpath(os.path.join(gdir, bname, regname))
            if os.path.isfile(rp):
                regs.append((name, appid, rp))

    for o in sorted(only - seen):
        print(f"\n! Not in the backup: '{o}' (use the folder/game name exactly as Ludusavi shows it)")
    word = "copied" if apply else "would copy"
    print(f"\nSummary: {word} {totals['copied']} files, {totals['same']} already identical, "
          f"{totals['kept_old']} older files kept as .before-ludusavi, {totals['skipped']} skipped"
          + (f", {totals['steam_own']} Steam sync records left alone" if totals['steam_own'] else "")
          + (f", {totals['settings']} settings files skipped" if totals['settings'] else "") + ".")
    if todo:
        print("\nTo do:")
        for t in todo:
            print(f"  - {t}")
    if regs:
        print("\nRegistry saves (import by hand, game must have been started once).")
        print("  These can hold PROGRESS, not just settings (Unity games keep progress in the registry):")
        for name, appid, rp in regs:
            if rp.endswith(".yaml"):
                print(f"  - {name}: {rp} is the old YAML format; re-run the backup with Ludusavi 0.31+ to get registry.reg")
            else:
                safe = f"/tmp/ludusavi-reg/{appid}.reg"
                if apply:
                    os.makedirs("/tmp/ludusavi-reg", exist_ok=True)
                    shutil.copy2(rp, safe)
                print(f"  - {name}: protontricks -c 'wine regedit {safe}' {appid}"
                      + ("" if apply else "   (file is put there by --apply)"))


if __name__ == "__main__":
    main()
