"""Ce que coûte chaque filtre de havsfunc : temps.py OUTILS IMAGES [mac]. Le programme de l'essai prête son environnement."""
import os
import re
import subprocess
import sys

sys.path.insert(0, sys.argv[1])
import essai as e

e.shutil.rmtree(e.WORK, ignore_errors=True)
os.makedirs(e.WORK)
e.configure()
n = sys.argv[2]
env = e.environment(e.Case("", "", "", None))
print("Vulkan", e.vulkan(), "OpenCL", e.opencl())
for card in ("nnedi3vk", "sneedif"):
    p = subprocess.run([e.VSPIPE, "-c", "y4m", *(x for a in (f"src={e.MATCH}", "n=30", "who=nnedi3", f"card={card}", f"work={e.WORK}") for x in ("-a", a)), os.path.join(e.TOOLS, "banc.vpy"), "--"], env=env, capture_output=True, text=True)
    print(card, "code", p.returncode, p.stderr.strip()[-600:])
for more in (sys.argv[3:] or [""]):
    args = [f"src={e.MATCH}", f"n={n}", f"work={e.WORK}"] + ([more] if more else [])
    p = subprocess.run([e.VSPIPE, "--filter-time", *(x for a in args for x in ("-a", a)), os.path.join(e.TOOLS, "banc.vpy"), "--"], env=env, capture_output=True, text=True)
    rows, total = {}, 0.0
    for l in p.stderr.splitlines():
        m = re.match(r"^(\S+)\s+(\S+)\s+([\d.]+)\s+([\d.]+)\s*$", l)
        if m:
            name = re.sub(r"\d+$", "", m[1])
            rows[name] = rows.get(name, 0) + float(m[4])
            total += float(m[4])
    print("==", more or "tel quel", [l for l in p.stderr.splitlines() if "fps" in l], f"{total:.1f} s de calcul en tout")
    for name, t in sorted(rows.items(), key=lambda x: -x[1])[:16]:
        print(f"   {name:24s} {t:8.2f} s  {100 * t / total:5.1f} %  {500 * t / int(n):7.2f} ms par image rendue")
    if not rows:
        print(p.stderr[-3000:])
e.shutil.rmtree(e.WORK, ignore_errors=True)
