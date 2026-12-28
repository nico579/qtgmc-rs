"""Speed of the port against the QTGMC of havsfunc r33, run by vspipe; on request, vs-jetpack and AviSynth+ too.

The programs read the same frames and throw their output away. The port and havsfunc keep their default
parallelism: as many threads as the processor offers. Every case runs on SHORT then LONG input frames, RUNS
times each, the programs taking turns, and the lead in turn, so that a warming processor weighs on all alike;
medians are kept. The gap between the two lengths gives the steady rate, start-up excluded (loading the
plugins and the script, the weights of NNEDI3), and the start-up follows. The CPU time and the peak working
set of the process are read at LONG.

Before a case is timed, a warm-up run of SHORT frames writes the outputs. Those of the port and of havsfunc
must be identical: the two programs do the same work, and the caches (BestSource's index, the file) are warm.
Those of vs-jetpack, a rewrite, and of AviSynth+, whose script and plugins have a history of their own, come close
without being identical: their PSNR against the port says how close.

It needs VapourSynth, havsfunc r33 and its plugins, BestSource, and the port built with --release. Take the plugins
of the day: MVTools v29 is faster than v24, that of the reference environment, for the same frames. Windows only:
CPU time and memory are read through the Win32 API once the process has ended. VSPIPE must be the real program,
site-packages/vapoursynth/vspipe.exe, not the launcher that pip puts in Scripts: it would be the one measured.

Usage: python -I tools/bench_speed.py INPUT.y4m HAVSFUNC_DIR VSPIPE \\
           target/release/qtgmc.exe target/release/y4mdiff.exe WORK_DIR [CASES]
           [--short 20] [--long 200] [--runs 3] [--jetpack CONVERT_DIR]
           [--avisynth LOADER.avs --ffmpeg FFMPEG --prefetch 6 --edithreads 1]

CASES has the format of tools/cases; without it, the presets are measured.

CONVERT_DIR holds qtgmc_convert.py, with which one of the authors of vs-jetpack translates the settings of QTGMC
into its own (https://github.com/emotion3459/qtgmc-convert).

LOADER.avs is an AviSynth script that loads masktools2, mvtools2, RgTools and nnedi3, then imports
Zs_RF_Shared.avsi and QTGMC.avsi. FFMPEG runs it, and finds AviSynth.dll in its own folder or in System32.
The best values of --prefetch and --edithreads depend on the processor: try a few before measuring.
"""
import argparse
import ctypes
import os
import re
import shlex
import statistics
import subprocess
import time
from ctypes import wintypes

VPY = os.path.join(os.path.dirname(os.path.abspath(__file__)), "qtgmc_bench.vpy")
DEFAULT = ['Preset=Slower', 'Preset=Slow', 'Preset=Medium', 'Preset=Fast', 'Preset=Faster', 'Preset="Very Fast"',
           'Preset="Super Fast"', 'Preset="Ultra Fast" EdiMode=NNEDI3', 'Preset=Draft']


class Counters(ctypes.Structure):
    """PROCESS_MEMORY_COUNTERS de psapi.h."""
    _fields_ = [("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD)] + [
        (name, ctypes.c_size_t) for name in (
            "PeakWorkingSetSize", "WorkingSetSize", "QuotaPeakPagedPoolUsage", "QuotaPagedPoolUsage",
            "QuotaPeakNonPagedPoolUsage", "QuotaNonPagedPoolUsage", "PagefileUsage", "PeakPagefileUsage")]


k32 = ctypes.WinDLL("kernel32", use_last_error=True)
k32.OpenProcess.restype = wintypes.HANDLE
k32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
k32.GetProcessTimes.argtypes = [wintypes.HANDLE] + [ctypes.POINTER(wintypes.FILETIME)] * 4
k32.K32GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
k32.CloseHandle.argtypes = [wintypes.HANDLE]
QUERY = 0x0400 | 0x0010  # PROCESS_QUERY_INFORMATION | PROCESS_VM_READ


def run(cmd, out):
    """Lance cmd jusqu'au bout : (secondes, secondes CPU, Mo de pointe, stderr)."""
    t0 = time.perf_counter()
    p = subprocess.Popen(cmd, stdout=out, stderr=subprocess.PIPE)
    h = k32.OpenProcess(QUERY, False, p.pid)  # garde l'objet processus lisible après sa fin
    err = p.communicate()[1].decode("utf-8", "replace")
    wall = time.perf_counter() - t0
    ft = [wintypes.FILETIME() for _ in range(4)]
    mem = Counters(cb=ctypes.sizeof(Counters))
    ok = h and k32.GetProcessTimes(h, *map(ctypes.byref, ft)) and k32.K32GetProcessMemoryInfo(
        h, ctypes.byref(mem), mem.cb)
    if h:
        k32.CloseHandle(h)
    if p.returncode != 0:
        last = err.strip().splitlines()[-1] if err.strip() else "?"
        raise RuntimeError(f"{os.path.basename(cmd[0])}: exit code {p.returncode}: {last}")
    if not ok:
        raise OSError(ctypes.get_last_error(), "cannot read the time or the memory of the process")
    cpu = sum((t.dwHighDateTime << 32 | t.dwLowDateTime) for t in ft[2:]) / 1e7  # noyau + utilisateur
    return wall, cpu, mem.PeakWorkingSetSize / 2**20, err


def frames_in(path):
    """Nombre d'images d'un y4m (sans paramètres d'image), d'après son en-tête."""
    with open(path, "rb") as f:
        head = f.readline()
    tok = {t[:1]: t[1:] for t in head.decode("ascii").split()[1:]}
    w, h, c = int(tok["W"]), int(tok["H"]), tok.get("C", "420")
    chroma = 0 if c.startswith("mono") else {"420": w * h // 2, "422": w * h, "444": 2 * w * h}[c[:3]]
    depth = 2 if c[3:4] == "p" and c[4:5].isdigit() else 1  # 420p10, 444p16, mais pas 420paldv
    return (os.path.getsize(path) - len(head)) // (len(b"FRAME\n") + (w * h + chroma) * depth)


def psnr(ffmpeg, one, other):
    """Ressemblance de deux y4m, en décibels, sur toutes les images et tous les plans."""
    log = subprocess.run([ffmpeg, "-hide_banner", "-i", one, "-i", other, "-lavfi", "psnr", "-f", "null", "-"],
                         capture_output=True, text=True, errors="replace").stderr
    return re.search(r"PSNR .*average:(\S+)", log)[1]


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    for name in ("source", "havs", "vspipe", "exe", "diff", "tmp"):
        ap.add_argument(name)
    ap.add_argument("cases", nargs="?")
    ap.add_argument("--short", type=int, default=20)
    ap.add_argument("--long", type=int, default=200)
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--jetpack", metavar="CONVERT_DIR")
    ap.add_argument("--avisynth", metavar="LOADER.avs")
    ap.add_argument("--ffmpeg", default="ffmpeg")
    ap.add_argument("--prefetch", type=int, default=6)
    ap.add_argument("--edithreads", type=int, default=1)
    a = ap.parse_args()
    exe, diff, tmp = (os.path.abspath(p) for p in (a.exe, a.diff, a.tmp))  # CreateProcess de Windows
    if a.cases:
        with open(a.cases, encoding="utf-8") as f:
            lines = [ln for ln in f if ln.strip() and not ln.lstrip().startswith("#")]
    else:
        lines = DEFAULT

    def port(args, n, out):
        return [exe, a.source, out, "-y", "TFF=True", *args, "--frames", str(n)]

    def havs(args, n, out, script=f"havs={a.havs}"):
        return [a.vspipe, "-c", "y4m", "-a", f"src={a.source}", "-a", f"n={n}", "-a", script,
                "-a", "args=" + " ".join(shlex.quote(x) for x in args), VPY, out]

    def jetpack(args, n, out):
        return havs(args, n, out, f"jetpack={a.jetpack}")

    avi = os.path.join(tmp, "speed.avi")
    with open(a.source, "rb") as f:
        packed = b" C422" in f.readline()  # une 4:2:2 brute voyage dans un AVI en YUY2

    def avisynth(args, n, out):
        """Écrit le script, qui ne reçoit pas d'arguments, et le fait lire par ffmpeg."""
        def literal(arg):
            name, value = arg.split("=", 1)
            return arg if re.fullmatch(r"-?[\d.]+|true|false", value, re.I) else f'{name}="{value}"'

        settings = ", ".join([*map(literal, args), f"EdiThreads={a.edithreads}"])
        script = [f'Import("{os.path.abspath(a.avisynth)}")', f'AviSource("{avi}", audio=false)', f"Trim(0, -{n})",
                  "AssumeTFF()", *(["ConvertToYV16()"] if packed else []), f"QTGMC({settings})",
                  f"Prefetch({a.prefetch})"]
        path = os.path.join(tmp, "speed.avs")
        with open(path, "w", encoding="utf-8") as f:
            f.write("\n".join(script) + "\n")
        sink = ["-c", "copy", "-f", "null", "-"] if out == "-" else ["-f", "yuv4mpegpipe", "-y", out]
        return [a.ffmpeg, "-v", "error", "-i", path, "-map", "0:v", *sink]

    programs = {"port": port, "havsfunc": havs}
    if a.jetpack:
        programs["vs-jetpack"] = jetpack
    if a.avisynth:
        programs["AviSynth+"] = avisynth
        pixels = ["-pix_fmt", "yuyv422", "-vtag", "YUY2"] if packed else ["-pix_fmt", "yuv420p", "-vtag", "I420"]
        subprocess.run([a.ffmpeg, "-v", "error", "-y", "-i", a.source, "-c:v", "rawvideo", *pixels, avi], check=True)

    names = list(programs)
    print(f"{a.source}: {frames_in(a.source)} frames; runs of {a.short} and {a.long}, "
          f"{a.runs} of each, taking turns; medians", flush=True)
    for line in lines:
        args = shlex.split(line)
        label = " ".join(args)
        # Échauffement : les sorties à la longueur courte, comparées.
        outs = {name: os.path.join(tmp, f"speed_{name.strip('+')}.y4m") for name in programs}
        try:
            for name, command in programs.items():
                run(command(args, a.short, outs[name]), subprocess.DEVNULL)
        except (RuntimeError, OSError) as e:
            print(f"{label}: FAILED: {e}", flush=True)
            continue
        verdict = subprocess.run([diff, outs["havsfunc"], outs["port"]], capture_output=True, text=True).stdout.strip()
        verdict = verdict.splitlines()[-1] if verdict else "?"
        for other in names[2:]:
            verdict += f"; {other} against the port: PSNR {psnr(a.ffmpeg, outs['port'], outs[other])} dB"
        ratio = frames_in(outs["port"]) / a.short  # 2 au double débit, 1 avec FPSDivisor=2
        res = {(name, n): [] for name in names for n in (a.short, a.long)}
        for turn in range(a.runs):
            first = turn % len(names)  # chacun passe à son tour en tête, quand le processeur est le plus frais
            for n in (a.short, a.long):
                for name in names[first:] + names[:first]:
                    res[name, n].append(run(programs[name](args, n, "-"), subprocess.DEVNULL)[:3])
        print(f"{label}: {verdict}", flush=True)
        rates = {}
        for name in names:
            short = statistics.median(r[0] for r in res[name, a.short])
            walls, cpus, peaks = zip(*res[name, a.long])
            wall = statistics.median(walls)
            rates[name] = rate = ratio * (a.long - a.short) / (wall - short)
            print(f"    {name + ':':11} {rate:6.1f} fps (port x{rates['port'] / rate:.2f}); "
                  f"start-up {short - ratio * a.short / rate:.2f} s; "
                  f"{int(ratio * a.long)} frames in {wall:.2f} s (±{(max(walls) - min(walls)) / 2:.2f}); "
                  f"CPU for 100 frames {statistics.median(cpus) / (ratio * a.long) * 100:.1f} s; "
                  f"peak memory {max(peaks):.0f} MB", flush=True)


if __name__ == "__main__":
    main()
