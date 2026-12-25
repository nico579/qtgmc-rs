"""Speed of the port against the QTGMC of havsfunc r33, run by vspipe.

Both programs read the same y4m file and throw their output away, each with its default parallelism: as
many threads as the processor offers. Every case runs on SHORT then LONG input frames, RUNS times each, the
two programs taking turns so that a warming processor weighs on both alike; medians are kept. The gap
between the two lengths gives the steady rate, start-up excluded (VapourSynth and havsfunc on one side, the
weights of NNEDI3 on both), and the start-up follows. The CPU time and the peak working set of the process
are read at LONG.

Before a case is timed, a warm-up run of SHORT frames writes both outputs and checks that they are
identical: the two programs do the same work, and the caches (BestSource's index, the file) are warm.

It needs the reference environment (VapourSynth R76, havsfunc r33 and its plugins, BestSource) and the port
built with --release. Windows only: CPU time and memory are read through the Win32 API once the process has
ended. VSPIPE must be the real program, site-packages/vapoursynth/vspipe.exe, not the launcher that pip puts
in Scripts: it would be the one measured.

Usage: python -I tools/bench_speed.py INPUT.y4m HAVSFUNC_DIR VSPIPE \\
           target/release/qtgmc.exe target/release/y4mdiff.exe WORK_DIR [CASES]
           [--short 20] [--long 200] [--runs 3]

CASES has the format of tools/cases; without it, the presets are measured.
"""
import argparse
import ctypes
import os
import shlex
import statistics
import subprocess
import time
from ctypes import wintypes

VPY = os.path.join(os.path.dirname(os.path.abspath(__file__)), "qtgmc_bench.vpy")
DEFAULT = ['Preset=Slower', 'Preset=Slow', 'Preset=Medium', 'Preset=Fast', 'Preset=Faster', 'Preset="Very Fast"',
           'Preset="Super Fast"', 'Preset="Ultra Fast"', 'Preset=Draft']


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


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    for name in ("source", "havs", "vspipe", "exe", "diff", "tmp"):
        ap.add_argument(name)
    ap.add_argument("cases", nargs="?")
    ap.add_argument("--short", type=int, default=20)
    ap.add_argument("--long", type=int, default=200)
    ap.add_argument("--runs", type=int, default=3)
    a = ap.parse_args()
    exe, diff = os.path.abspath(a.exe), os.path.abspath(a.diff)  # CreateProcess de Windows
    if a.cases:
        with open(a.cases, encoding="utf-8") as f:
            lines = [ln for ln in f if ln.strip() and not ln.lstrip().startswith("#")]
    else:
        lines = DEFAULT

    def port(args, n, out):
        return [exe, a.source, out, "-y", "TFF=True", *args, "--frames", str(n)]

    def havs(args, n, out):
        return [a.vspipe, "-c", "y4m", "-a", f"src={a.source}", "-a", f"n={n}", "-a", f"havs={a.havs}",
                "-a", "args=" + " ".join(shlex.quote(x) for x in args), VPY, out]

    print(f"{a.source}: {frames_in(a.source)} frames; runs of {a.short} and {a.long}, "
          f"{a.runs} of each, taking turns; medians", flush=True)
    for line in lines:
        args = shlex.split(line)
        label = " ".join(args)
        # Échauffement : les deux sorties à la longueur courte, comparées.
        outs = [os.path.join(a.tmp, f"speed_{side}.y4m") for side in ("port", "havs")]
        try:
            run(port(args, a.short, outs[0]), subprocess.DEVNULL)
            run(havs(args, a.short, outs[1]), subprocess.DEVNULL)
        except (RuntimeError, OSError) as e:
            print(f"{label}: FAILED: {e}", flush=True)
            continue
        verdict = subprocess.run([diff, outs[1], outs[0]], capture_output=True, text=True).stdout.strip()
        verdict = verdict.splitlines()[-1] if verdict else "?"
        ratio = frames_in(outs[0]) / a.short  # 2 au double débit, 1 avec FPSDivisor=2
        res = {(side, n): [] for side in ("port", "havs") for n in (a.short, a.long)}
        for _ in range(a.runs):
            for n in (a.short, a.long):
                for side, cmd in (("port", port), ("havs", havs)):
                    res[side, n].append(run(cmd(args, n, "-"), subprocess.DEVNULL)[:3])
        stat = {}
        for side in ("port", "havs"):
            ts = statistics.median(r[0] for r in res[side, a.short])
            tl = statistics.median(r[0] for r in res[side, a.long])
            rate = ratio * (a.long - a.short) / (tl - ts)
            stat[side] = dict(rate=rate, start=ts - ratio * a.short / rate, wall=tl,
                              spread=max(r[0] for r in res[side, a.long]) - min(r[0] for r in res[side, a.long]),
                              cpu=statistics.median(r[1] for r in res[side, a.long]) / (ratio * a.long) * 100,
                              mem=max(r[2] for r in res[side, a.long]))
        p, h = stat["port"], stat["havs"]
        print(f"{label}: {verdict}\n"
              f"    steady rate: port {p['rate']:.1f} fps, havsfunc {h['rate']:.1f}; "
              f"port/havsfunc {p['rate'] / h['rate']:.2f}\n"
              f"    {int(ratio * a.long)} frames: port {p['wall']:.2f} s (±{p['spread'] / 2:.2f}), "
              f"havsfunc {h['wall']:.2f} s (±{h['spread'] / 2:.2f}); "
              f"start-up: port {p['start']:.2f} s, havsfunc {h['start']:.2f} s\n"
              f"    CPU for 100 frames: port {p['cpu']:.1f} s, havsfunc {h['cpu']:.1f} s; "
              f"peak memory: port {p['mem']:.0f} MB, havsfunc {h['mem']:.0f} MB", flush=True)


if __name__ == "__main__":
    main()
