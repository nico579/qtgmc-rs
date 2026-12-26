"""L'essai des QTGMC, avec et sans carte graphique : qtgmc, AviSynth+, VapourSynth.

Lancé par lancer.cmd (Windows) ou lancer.sh (Mac). Chaque programme désentrelace le même match de football, une vidéo
d'essai publique : au processeur d'abord, puis sur chaque carte. On s'assure que chacun rend bien l'image attendue, on
écarte ce qui est trop lent, puis on chronomètre des commandes entières, démarrage compris, en retournant l'ordre à
chaque tour. Chacun reprend le match autant de fois qu'il le faut pour travailler une douzaine de secondes : sur un film
commun, le plus rapide aurait fini avant que sa carte ait passé son examen d'entrée.

    essai.py [SECONDES [TOURS]]

SECONDES est la durée visée de chaque passage, et TOURS leur nombre : de quoi faire une répétition rapide.
"""
import ctypes
import datetime
import hashlib
import importlib.util
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import time

WINDOWS, MAC = os.name == "nt", sys.platform == "darwin"
TOOLS = os.path.dirname(os.path.abspath(__file__))
KIT = os.path.dirname(TOOLS)
WORK = os.path.join(KIT, "travail")
MATCH = os.path.join(KIT, "match.y4m")
REPORT = os.path.join(KIT, "compte-rendu.txt")
QTGMC = os.path.join(TOOLS, "qtgmc.exe" if WINDOWS else "qtgmc")
AVS = os.path.join(TOOLS, "avisynth")
FFMPEG = os.path.join(AVS, "ffmpeg.exe") if WINDOWS else shutil.which("ffmpeg")
VAPOUR = os.path.dirname(importlib.util.find_spec("vapoursynth").origin)
VSPIPE = os.path.join(VAPOUR, "vspipe.exe" if WINDOWS else "vspipe")
START = time.time()
IMAGES = 300  # celles du match, entrelacées ; chacune en donne deux
SECONDS = float(sys.argv[1]) if len(sys.argv) > 1 else 12
os.environ["MVK_CONFIG_LOG_LEVEL"] = "1"  # MoltenVK, sur Mac, ne dit que ses erreurs


# ------------------------------------------------------------------ le compte rendu


def say(text="", screen=True):
    """Écrit à l'écran et dans le compte rendu, sans le nom du dossier ni celui de l'utilisateur."""
    text = text.replace(KIT, "…").replace(KIT.replace("\\", "/"), "…")
    text = re.sub(r"(?i)([a-z]:[\\/]Users[\\/]|/Users/)[^\\/\s\"']+", r"\1…", text)
    with open(REPORT, "a", encoding="utf-8") as f:
        f.write(text + "\n")
    if screen:
        print(text, flush=True)


def stop(text):
    say("\nARRÊT : " + text)
    sys.exit(1)


# ------------------------------------------------------------------ la machine


def processor():
    if WINDOWS:
        import winreg

        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") as k:
            return winreg.QueryValueEx(k, "ProcessorNameString")[0].strip()
    if MAC:
        return subprocess.run(["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True).stdout.strip()
    return platform.processor()


def memory():
    if WINDOWS:

        class Status(ctypes.Structure):
            _fields_ = [("size", ctypes.c_uint32), ("load", ctypes.c_uint32)] + [(f"m{i}", ctypes.c_uint64) for i in range(7)]

        s = Status(size=ctypes.sizeof(Status))
        ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(s))
        return s.m0 / 2**30
    return os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES") / 2**30


def on_mains():
    if WINDOWS:
        s = (ctypes.c_ubyte * 12)()
        ctypes.windll.kernel32.GetSystemPowerStatus(ctypes.byref(s))
        return s[0] != 0
    if MAC:
        return "Battery Power" not in subprocess.run(["pmset", "-g", "batt"], capture_output=True, text=True).stdout
    return True


def gpu_scheduling():
    """La planification matérielle de la carte, dont emcodem dit qu'elle compte beaucoup pour son QTGMC."""
    if not WINDOWS:
        return None
    import winreg

    try:
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers") as k:
            return {1: "éteinte", 2: "active"}.get(winreg.QueryValueEx(k, "HwSchMode")[0], "inconnue")
    except OSError:
        return "non réglée"


def opencl():
    """Toutes les puces qu'OpenCL annonce, dans l'ordre où NNEDI3CL et sneedif les numérotent : (nom, est une carte, pilote)."""
    try:
        cl = ctypes.CDLL("OpenCL.dll" if WINDOWS else "/System/Library/Frameworks/OpenCL.framework/OpenCL" if MAC else "libOpenCL.so.1")
    except OSError:
        return []
    ptr, found = ctypes.c_void_p, []
    platforms, count = (ptr * 16)(), ctypes.c_uint32()
    cl.clGetPlatformIDs(16, platforms, ctypes.byref(count))
    cl.clGetDeviceIDs.argtypes = [ptr, ctypes.c_uint64, ctypes.c_uint32, ptr, ptr]
    cl.clGetDeviceInfo.argtypes = [ptr, ctypes.c_uint32, ctypes.c_size_t, ptr, ptr]
    for p in platforms[: count.value]:
        devices, n = (ptr * 16)(), ctypes.c_uint32()
        if cl.clGetDeviceIDs(p, 0xFFFFFFFF, 16, devices, ctypes.byref(n)):
            continue
        for d in devices[: n.value]:
            text, kind = ctypes.create_string_buffer(256), ctypes.c_uint64()
            info = {}
            for key, code in (("name", 0x102B), ("driver", 0x102D)):
                cl.clGetDeviceInfo(d, code, 256, text, None)
                info[key] = text.value.decode("utf-8", "replace").strip()
            cl.clGetDeviceInfo(d, 0x1000, 8, ctypes.byref(kind), None)
            found.append((info["name"], bool(kind.value & 4), info["driver"]))
    return found


def vulkan():
    """Les cartes que Vulkan annonce, dans l'ordre où nnedi3vk les numérote : (nom, (4 de 1.4…))."""
    names = ["vulkan-1.dll"] if WINDOWS else ["libMoltenVK.dylib", os.path.join(TOOLS, "vulkan", "libMoltenVK.dylib"), "libvulkan.1.dylib"]
    for name in names:
        try:
            vk = ctypes.CDLL(name)
            break
        except OSError:
            continue
    else:
        return []

    class App(ctypes.Structure):
        _fields_ = [("type", ctypes.c_int), ("next", ctypes.c_void_p), ("name", ctypes.c_char_p), ("v", ctypes.c_uint32), ("engine", ctypes.c_char_p), ("ev", ctypes.c_uint32), ("api", ctypes.c_uint32)]

    class Create(ctypes.Structure):
        _fields_ = [("type", ctypes.c_int), ("next", ctypes.c_void_p), ("flags", ctypes.c_uint32), ("app", ctypes.POINTER(App)), ("nl", ctypes.c_uint32), ("l", ctypes.c_void_p), ("ne", ctypes.c_uint32), ("e", ctypes.c_void_p)]

    app = App(type=0, name=b"essai", api=1 << 22 | 4 << 12)  # MoltenVK n'annonce pas mieux que ce qu'on demande
    instance, count = ctypes.c_void_p(), ctypes.c_uint32()
    if vk.vkCreateInstance(ctypes.byref(Create(type=1, app=ctypes.pointer(app))), None, ctypes.byref(instance)):
        return []
    vk.vkEnumeratePhysicalDevices.argtypes = [ctypes.c_void_p] * 3
    vk.vkGetPhysicalDeviceProperties.argtypes = [ctypes.c_void_p] * 2
    vk.vkEnumeratePhysicalDevices(instance, ctypes.byref(count), None)
    devices, found = (ctypes.c_void_p * max(1, count.value))(), []
    vk.vkEnumeratePhysicalDevices(instance, ctypes.byref(count), devices)
    for d in devices[: count.value]:
        props = ctypes.create_string_buffer(4096)
        vk.vkGetPhysicalDeviceProperties(d, props)
        api = int.from_bytes(props.raw[:4], "little")
        found.append((props.raw[20:276].split(b"\0")[0].decode("utf-8", "replace"), (api >> 22 & 127, api >> 12 & 1023)))
    return found


# ------------------------------------------------------------------ les programmes


class Case:
    """Un programme, sur une puce : `make(n, preset, sink)` donne ses commandes, `env` ce qu'il faut dire à son environnement."""

    def __init__(self, family, chip, how, make, env=None):
        self.family, self.chip, self.how, self.make, self.env = family, chip, how, make, env or {}
        self.copies = 1  # combien de fois il reprend le match
        self.name = f"{family}, {chip}" + (f" ({how})" if how else "")


def film(kind="y4m"):
    return os.path.join(WORK, "film." + kind)


def write(name, lines):
    path = os.path.join(WORK, name)
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    return path


def ours(extra=()):
    def make(n, preset, sink):
        base = [QTGMC, film()]
        args = [f"Preset={preset}", *extra, "--frames", str(n)]
        if sink[0] == "mp4":
            return [[*base, sink[1], "-y", *args, "--", *sink[2]]]
        return [[*base, "-", *args]] if sink[0] == "rien" else [[*base, sink[1], "-y", *args]]

    return make


def looped(n):
    """Le match pour AviSynth, qui le reprend au début autant de fois qu'il le faut pour donner n images."""
    return f'AviSource("{film("avi")}", audio=false).Loop({-(-n // IMAGES)}).Trim(0, -{n}).AssumeTFF()'


def from_ffmpeg(script, sink):
    if sink[0] == "rien":
        out = ["-c", "copy", "-f", "null", "-"]
    else:
        out = [*sink[2], sink[1]] if sink[0] == "mp4" else ["-f", "yuv4mpegpipe", sink[1]]
    return [FFMPEG, "-v", "error", "-y", "-i", script, "-map", "0:v", *out]


def avisynth(name, prefetch, card=False):
    """Le QTGMC 3.396s entretenu par real.finder, ses greffons à jour."""

    def make(n, preset, sink):
        plugins = ["masktools2.dll", "mvtools2.dll", "RgTools.dll", "nnedi3-clang.dll"] + (["nnedi3cl/NNEDI3CL.dll"] if card else [])
        lines = [f'LoadPlugin("{AVS}/{p}")' for p in plugins] + [f'Import("{AVS}/{s}")' for s in ("Zs_RF_Shared.avsi", "QTGMC.avsi")]
        lines += [looped(n), f'QTGMC(Preset="{preset}", EdiThreads=1' + (', EdiMode="NNEDI3CL")' if card else ")"), f"Prefetch({prefetch})"]
        return [from_ffmpeg(write(name, lines), sink)]

    return make


def emcodem(name, prefetch):
    """Le QTGMC d'emcodem, tout entier sur la carte."""

    def make(n, preset, sink):
        lines = [f'Import("{TOOLS}/emcodem/QTGMC_gpu_load.avsi")', looped(n), "QTGMC_gpu_on()"]
        lines += [ f'QTGMC(Preset="{preset}")', f"Prefetch({prefetch})"]
        return [from_ffmpeg(write(name, lines), sink)]

    return make


def vapoursynth(**args):
    def make(n, preset, sink):
        given = dict(src=MATCH, n=n, preset=preset, work=WORK, **args)
        requests = given.pop("requests", 0)
        cmd = [VSPIPE, "-c", "y4m", *(["-r", str(requests)] if requests else [])]
        cmd += [x for k, v in given.items() for x in ("-a", f"{k}={v}")] + [os.path.join(TOOLS, "banc.vpy")]
        if sink[0] == "mp4":
            return [[*cmd, "-"], [FFMPEG, "-v", "error", "-y", "-i", "-", *sink[2], sink[1]]]
        return [[*cmd, "-" if sink[0] == "rien" else sink[1]]]

    return make


def environment(case):
    env = {k: v for k, v in os.environ.items() if not k.startswith(("QTGMC", "BOOST_COMPUTE", "MVG_", "MVCUDA", "CUDA"))}
    profile = os.path.join(WORK, "profil")
    os.makedirs(profile, exist_ok=True)
    # Ce que les autres programmes voudraient garder dans le profil de l'utilisateur reste dans le dossier de l'essai.
    if WINDOWS:
        env.update(APPDATA=profile, LOCALAPPDATA=profile, PATH=AVS + os.pathsep + env.get("PATH", ""))
    else:
        env.update(HOME=profile, XDG_CONFIG_HOME=profile, XDG_CACHE_HOME=profile, DYLD_LIBRARY_PATH=os.path.join(TOOLS, "vulkan"))
    env.update(case.env)
    return env


def configure():
    """Dit à VapourSynth où est son Python. Sous Windows, il le trouve seul.

    Sa propre commande s'y tromperait : elle montrerait le programme python3.12, qui contient tout l'interpréteur,
    mais qu'un Mac refuse de charger comme une bibliothèque. Il faut libpython, à côté.
    """
    if WINDOWS:
        return
    version = f"{sys.version_info.major}.{sys.version_info.minor}"
    library = os.path.join(sys.base_prefix, "lib", f"libpython{version}." + ("dylib" if MAC else "so"))
    folder = os.path.join(WORK, "profil", "vapoursynth")
    os.makedirs(folder)
    with open(os.path.join(folder, "vapoursynth.toml"), "w", encoding="utf-8") as f:
        for place in dict.fromkeys((VAPOUR, os.path.realpath(VAPOUR))):
            values = [sys.executable, library, str(int(os.stat(sys.executable).st_mtime))]
            f.write(json.dumps(os.path.join(place, "libvsscript." + ("dylib" if MAC else "so"))) + " = " + json.dumps(values) + "\n")


class Failed(Exception):
    pass


def run(case, n, preset="Slower", sink=("rien",), limit=600, wait=False):
    """Lance la commande entière et rend les secondes qu'elle a prises.

    `wait` : notre programme attend sa carte dès la première image. Sans cela, un film de trente images serait fini
    avant qu'elle n'ait passé son examen d'entrée.
    """
    env, log = environment(case), os.path.join(WORK, "dit.txt")
    if wait:
        env["QTGMC_GPU_WAIT"] = "1"
    commands = case.make(n, preset, sink)
    with open(log, "wb") as err:
        t, feed, all_ = time.perf_counter(), subprocess.DEVNULL, []
        for i, cmd in enumerate(commands):
            last = i == len(commands) - 1
            p = subprocess.Popen(cmd, env=env, stdin=feed, stdout=subprocess.DEVNULL if last else subprocess.PIPE, stderr=err)
            if feed is not subprocess.DEVNULL:
                feed.close()
            feed = p.stdout
            all_.append(p)
        try:
            for p in reversed(all_):
                p.wait(timeout=max(1, limit - (time.perf_counter() - t)))
        except subprocess.TimeoutExpired:
            for p in all_:
                p.kill()
            raise Failed(f"plus de {limit} s : abandonné") from None
        seconds = time.perf_counter() - t
    with open(log, encoding="utf-8", errors="replace") as f:
        said = f.read()
    said = " ".join(re.sub(r"\[\S+ @ [0-9a-f]+\]", "", said).split())
    if any(p.returncode for p in all_):
        codes = " ".join(f"{p.returncode & 0xFFFFFFFF:#x}" for p in all_)
        raise Failed((said if len(said) < 500 else said[:240] + " … " + said[-240:]) or f"arrêt sans un mot, code {codes}")
    if case.family == "qtgmc" and case.chip != "processeur" and "runs on" not in said:
        raise Failed("la carte n'a pas servi : " + said[-300:])
    return seconds


# ------------------------------------------------------------------ l'examen


def difference(path, reference):
    """Écart moyen de luminance entre deux films, en niveaux sur 255, et nombre d'images ; None si ce n'est pas la même forme."""
    script = "import sys, vapoursynth as vs\nc = vs.core\na, b = (c.bs.VideoSource(p, cachemode=0) for p in sys.argv[1:3])\n" \
             "a = a if a.format.id == b.format.id else a.resize.Point(format=b.format.id)\n" \
             "s = [f.props['PlaneStatsDiff'] for f in c.std.PlaneStats(a, b).frames(close=True)]\nprint(len(a), 255 * sum(s) / len(s))"
    p = subprocess.run([sys.executable, "-I", "-X", "utf8", "-c", script, path, reference], capture_output=True, text=True, env=environment(Case("", "", "", None)))
    if p.returncode:
        raise Failed("image illisible : " + p.stderr.strip()[-300:])
    n, level = p.stdout.split()[-2:]
    return int(n), float(level)


def digest(path):
    """L'empreinte des images, sans la ligne d'en-tête, que chacun écrit à sa façon."""
    with open(path, "rb") as f:
        f.readline()
        return hashlib.file_digest(f, "sha256").hexdigest()


def ready(case, reference):
    """Ce que dure l'examen d'entrée de la carte : trente images rendues en l'attendant, moins les mêmes sans elle."""
    return run(case, 30, wait=True) - run(reference, 30)


def everywhere(case, reference):
    """Avec la carte et sans elle, nos octets doivent être les mêmes pour tous les préréglages."""
    out, wrong = os.path.join(WORK, "prereglage.y4m"), []
    for preset in PRESETS:
        seen = []
        for who in (reference, case):
            run(who, 30, preset, ("y4m", out), wait=True)
            seen.append(digest(out))
        if seen[0] != seen[1]:
            wrong.append(preset)
    os.remove(out)
    return "pour " + ", ".join(PRESETS) if not wrong else "SAUF pour " + ", ".join(wrong)


def exam(cases, reference):
    """Fait rendre trente images à chacun, et les compare aux nôtres : on ne chronomètre que ce qui marche."""
    good, ref = [], os.path.join(WORK, "reference.y4m")
    run(reference, 30, sink=("y4m", ref))
    original = digest(ref)
    for case in cases:
        out = os.path.join(WORK, "examen.y4m")
        try:
            run(case, 30, sink=("y4m", out), limit=240, wait=True)
            if digest(out) == original:
                more = ""
                if case.family == "qtgmc" and case is not reference:
                    more = f" {everywhere(case, reference)} ; carte prête en {ready(case, reference):.1f} s environ"
                say(f"   {case.name} : mêmes octets que qtgmc au processeur{more}")
            else:
                n, level = difference(out, ref)
                say(f"   {case.name} : {n} images, à {level:.2f} niveau de qtgmc en moyenne")
                if n != 60 or level > 3:
                    raise Failed("ce n'est pas l'image attendue")
            good.append(case)
        except (Failed, OSError) as e:
            say(f"   {case.name} : ÉCARTÉ, {e}")
        finally:
            if os.path.exists(out):
                os.remove(out)
    return good


# ------------------------------------------------------------------ les mesures


def speed(case, preset, encoder, limit=600):
    """Images rendues par seconde, la commande entière chronométrée ; rien si elle échoue."""
    n = IMAGES * case.copies
    sink = ("mp4", os.path.join(WORK, "sortie.mp4"), encoder) if encoder else ("rien",)
    try:
        return 2 * n / run(case, n, preset, sink, limit)
    except Failed as e:
        say(f"   {case.name} : échec, {e}")
        return None


def trial(cases, preset="Slower", encoder=None):
    """La vitesse de chacun sur le match seul. Qui le manque deux fois ne va pas plus loin."""
    seen = {}
    for case in cases:
        case.copies = 1
        v = speed(case, preset, encoder, 240) or speed(case, preset, encoder, 240)
        if v:
            seen[case] = v
    return seen


def rounds(known, turns, preset="Slower", encoder=None):
    """La vitesse de chacun à chaque tour, l'ordre retourné d'un tour à l'autre. `known`, celle du match seul, dit combien
    de fois il faut le reprendre pour travailler SECONDS secondes. Qui échoue deux fois n'est plus appelé."""
    room = most()
    for case, v in known.items():
        case.copies = max(1, min(room, round(SECONDS * v / (2 * IMAGES))))
    prepare(max((c.copies for c in known if c.family == "qtgmc"), default=1))
    seen = {c: [] for c in known}
    for turn in range(turns):
        for case in list(known)[:: 1 if turn % 2 == 0 else -1]:
            if seen[case].count(None) < 2:
                seen[case].append(speed(case, preset, encoder))
        print(f"   tour {turn + 1} sur {turns}", flush=True)
    seen = {c: [v for v in vs if v] for c, vs in seen.items()}
    return {c: vs for c, vs in seen.items() if vs}


def table(title, result):
    say(f"\n{title}")
    speed = {c: statistics.median(v) for c, v in result.items()}
    best = {}
    for c, s in speed.items():
        if c.family == "qtgmc":
            best[c.chip == "processeur"] = max(best.get(c.chip == "processeur", 0), s)
    for c, s in sorted(speed.items(), key=lambda x: -x[1]):
        ratio = f"   qtgmc sur la même sorte de puce va {best[c.chip == 'processeur'] / s:.2f} fois sa vitesse" if c.family != "qtgmc" and best.get(c.chip == "processeur") else ""
        say(f"   {s:7.1f}  {c.name}{ratio}")
    say("   détail : " + " ; ".join(f"{c.name} " + "/".join(f"{x:.1f}" for x in v) + f" (match × {c.copies})" for c, v in result.items()), screen=False)
    RAW[title] = {c.name: v for c, v in result.items()}


RAW = {}
PRESETS = ("Very Slow", "Slower", "Slow", "Medium", "Fast", "Faster")
ENCODERS = [
    ("h264_nvenc", ["-c:v", "h264_nvenc", "-rc", "vbr", "-cq", "22", "-b:v", "0", "-pix_fmt", "yuv420p"]),
    ("h264_qsv", ["-c:v", "h264_qsv", "-q:v", "22", "-pix_fmt", "nv12"]),
    ("h264_videotoolbox", ["-c:v", "h264_videotoolbox", "-q:v", "65", "-pix_fmt", "yuv420p"]),
]


def load():
    """Ce que la machine fait déjà, sans nous : la part du processeur occupée pendant cinq secondes."""
    if MAC:
        said = subprocess.run(["top", "-l", "2", "-n", "0", "-s", "5"], capture_output=True, text=True).stdout
        return 100 - float(re.findall(r"([\d.]+)% idle", said)[-1])
    if not WINDOWS:
        return 100 * min(1, os.getloadavg()[0] / os.cpu_count())
    seen = []
    for pause in (5, 0):
        a = [ctypes.c_uint64() for _ in range(3)]
        ctypes.windll.kernel32.GetSystemTimes(*map(ctypes.byref, a))
        seen.append([x.value for x in a])
        time.sleep(pause)
    idle, kernel, user = (b - a for a, b in zip(*seen))
    return 100 * (kernel + user - idle) / (kernel + user)


def calm():
    """Attend que la machine se repose, cinq minutes au plus : sinon, la mesure n'aurait pas de sens."""
    for attempt in range(30):
        busy = load()
        if busy < 8:
            break
        if attempt == 0:
            print(f"   L'ordinateur travaille déjà ({busy:.0f} %). J'attends qu'il se calme : ferme les autres programmes.", flush=True)
        time.sleep(5)
    say(f"charge avant de commencer : {busy:.0f} % du processeur")


def prepare(copies=1):
    """Le film que lit qtgmc : le match, mis bout à bout. Les autres savent le reprendre eux-mêmes au début."""
    with open(MATCH, "rb") as f, open(film(), "ab") as out:
        head = f.readline()
        if not out.tell():
            out.write(head)
        body = os.path.getsize(MATCH) - len(head)
        for _ in range((out.tell() - len(head)) // body, copies):
            f.seek(len(head))
            shutil.copyfileobj(f, out, 1 << 24)
    if WINDOWS and not os.path.exists(film("avi")):  # AviSynth ne lit pas l'y4m
        subprocess.run([FFMPEG, "-v", "error", "-y", "-i", MATCH, "-c:v", "rawvideo", "-pix_fmt", "yuv420p", "-vtag", "I420", film("avi")], check=True)


def most():
    """Combien de fois mettre le match bout à bout, au plus : vingt-quatre, si le disque garde deux gigaoctets libres."""
    return min(24, (shutil.disk_usage(WORK).free + os.path.getsize(film()) - 2 * 10**9) // os.path.getsize(MATCH))


def pick(known, family, on_card):
    """Le plus rapide d'une famille, au processeur ou sur une carte."""
    them = [c for c in known if c.family == family and (c.chip != "processeur") == on_card]
    return max(them, key=known.get, default=None)


def main():
    shutil.rmtree(WORK, ignore_errors=True)  # les restes d'un essai interrompu
    os.makedirs(WORK)
    configure()
    if os.path.exists(REPORT):
        os.replace(REPORT, REPORT.replace(".txt", "-ancien.txt"))
    if not KIT.isascii():
        stop("mets ce dossier dans un chemin sans accent, C:\\essai par exemple : AviSynth ne sait pas lire les autres.")
    say(f"Essai des QTGMC avec et sans carte graphique, {datetime.date.today()}")
    system = f"Windows {sys.getwindowsversion().build}" if WINDOWS else f"macOS {platform.mac_ver()[0]}" if MAC else platform.platform()
    say(f"{processor()}, {os.cpu_count()} fils, {memory():.0f} Go, {system}")
    if not on_mains():
        stop("l'ordinateur est sur batterie. Branche-le, puis recommence.")
    cl, vk = opencl(), vulkan()
    for i, (name, card, driver) in enumerate(cl):
        say(f"OpenCL {i} : {name}, pilote {driver}" + ("" if card else " (pas une carte)"))
    for i, (name, version) in enumerate(vk):
        say(f"Vulkan {i} : {name}, Vulkan {version[0]}.{version[1]}")
    # Un pilote inscrit deux fois montre deux fois sa carte : on garde la première.
    names = [name for name, _ in vk]
    vk = [(i, name, version) for i, (name, version) in enumerate(vk) if name not in names[:i]]
    if WINDOWS:
        say(f"planification matérielle de la carte par Windows : {gpu_scheduling()}")
    calm()

    threads = os.cpu_count()
    cards = [(i, name) for i, (name, card, _) in enumerate(cl) if card]
    cpu = Case("qtgmc", "processeur", "", ours())
    cases = [cpu] + [Case("qtgmc", name, "", ours(("opencl=True", f"device={k}"))) for k, (_, name) in enumerate(cards)]
    if WINDOWS:
        more = [threads, threads * 3 // 2]
        cases += [Case("AviSynth+", "processeur", f"Prefetch {p}", avisynth(f"avs{p}.avs", p)) for p in more]
        for k, (_, name) in enumerate(cards):
            pin = dict(BOOST_COMPUTE_DEFAULT_DEVICE=name, BOOST_COMPUTE_DEFAULT_ENFORCE="1")
            cases += [Case("AviSynth+", name, f"NNEDI3CL, Prefetch {p}", avisynth(f"cl{k}-{p}.avs", p, True), pin) for p in more + [threads * 2]]
        for k, name, version in vk:
            if version >= (1, 3):
                pin = dict(MVG_VK_DEVICE=name if names.count(name) == 1 else str(k))
                cases += [Case("emcodem", name, f"Prefetch {p}", emcodem(f"em{p}.avs", p), pin) for p in more]
    cases += [Case("havsfunc", "processeur", "", vapoursynth())]
    recent = [(k, name) for k, name, version in vk if version >= (1, 4)]
    cases += [Case("havsfunc", name, f"nnedi3vk, {s} flux", vapoursynth(card="nnedi3vk", device=k, streams=s)) for k, name in recent for s in (2, 4)]
    cases += [Case("havsfunc", name, "sneedif", vapoursynth(card="sneedif", device=i)) for i, name in cards]
    if os.path.isdir(os.path.join(os.path.dirname(VAPOUR), "vsdeinterlace")):
        cases += [Case("vs-jetpack", "processeur", "", vapoursynth(who="jetpack"))]
        cases += [Case("vs-jetpack", name, "nnedi3vk", vapoursynth(who="jetpack", card="nnedi3vk", device=k)) for k, name in recent]
        cases += [Case("vs-jetpack", name, "sneedif", vapoursynth(who="jetpack", card="sneedif", device=i)) for i, name in cards]

    say("\n1. Chacun rend-il l'image attendue ? (trente images entrelacées)")
    prepare()
    cases = exam(cases, cpu)
    if cpu not in cases:
        stop("qtgmc lui-même ne marche pas ici.")

    say("\n2. Premier passage, pour écarter les plus lents (images rendues par seconde)")
    first = trial(cases)
    table("Le match seul, réglage ordinaire (Slower)", {c: [v] for c, v in first.items()})
    kept = [pick(first, f, card) for f in ("qtgmc", "AviSynth+", "emcodem", "havsfunc", "vs-jetpack") for card in (False, True)]
    kept = [c for c in kept if c]
    print("\n   Je garde : " + " ; ".join(c.name for c in kept))

    def turns(usual):
        return int(sys.argv[2]) if len(sys.argv) > 2 else usual

    say(f"\n3. La mesure, sortie jetée ; images par seconde, médiane des tours ; chaque passage dure {SECONDS:g} secondes au moins")
    table("Réglage ordinaire (Slower)", rounds({c: first[c] for c in kept}, turns(3)))
    table("Réglage rapide (Faster)", rounds(trial(kept, "Faster"), turns(2), "Faster"))
    if FFMPEG:
        x264 = ["-c:v", "libx264", "-crf", "18", "-pix_fmt", "yuv420p"]
        table("Vers un mp4, par x264 au processeur", rounds(trial(kept, encoder=x264), turns(2), encoder=x264))
        for encoder, options in ENCODERS:
            probe = [FFMPEG, "-v", "error", "-f", "lavfi", "-i", "testsrc=s=704x576:d=1", *options, "-f", "null", "-"]
            p = subprocess.run(probe, capture_output=True, stdin=subprocess.DEVNULL)
            if p.returncode == 0:
                table(f"Vers un mp4, encodé par la carte ({encoder})", rounds(trial(kept, encoder=options), turns(2), encoder=options))
                break
            said = " ".join(p.stderr.decode("utf-8", "replace").split())[:250]
            say(f"\n{encoder} : pas ici ({said})")
    say(f"\nFini, en {(time.time() - START) / 60:.0f} minutes.")
    say("\nLes chiffres bruts : " + json.dumps(RAW, ensure_ascii=False), screen=False)
    print("\nRapporte le fichier compte-rendu.txt, puis efface ce dossier.")


if __name__ == "__main__":
    try:
        main()
    except SystemExit:
        raise
    except BaseException as e:
        say(f"\nARRÊT imprévu : {type(e).__name__}, {e}")
        raise
    finally:
        shutil.rmtree(WORK, ignore_errors=True)
