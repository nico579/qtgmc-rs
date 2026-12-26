"""Monte le dossier d'essai du Mac : qtgmc, et QTGMC sous VapourSynth avec tout ce qu'il lui faut.

    fabrique_mac.py QTGMC FILM DOSSIER

Rien n'est installé : Python, VapourSynth et ses greffons sont pris tels que leurs auteurs les publient, chacun vérifié
contre son empreinte, et rangés dans une archive. Le Mac la déplie lui-même, ce qui garde aux programmes le droit
d'être lancés, qu'une clé USB leur ferait perdre.
"""
import hashlib
import io
import os
import re
import shutil
import sys
import tarfile
import urllib.request
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
STORE = os.path.join(HERE, "telecharges", "mac")
FILES = [
    ("https://github.com/KhronosGroup/MoltenVK/releases/download/v1.4.2/MoltenVK-macos.tar",
     "f95765a6229cb7b915990a2890ce12ebe36a730b021545d3d52ae69ce4c4024e"),
    ("https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.12.16%2B20261215-aarch64-apple-darwin-install_only_stripped.tar.gz",
     "608715a9847420a9928bdf8d2fb8138b85fdd688880a5f957c25513160597255"),
    ("https://files.pythonhosted.org/packages/04/d7/c87d07e85746747a7ce4669b0d491b9dfea9a9c4f7295f43a4f2c5a5003f/vapoursynth-82-cp312-abi3-macosx_13_0_arm64.whl",
     "e6f0854e7de85b42426cb0889066c712455b6f1afde8d7328addfb2320bc3e80"),
    ("https://files.pythonhosted.org/packages/97/69/5c721e1324927e07d241e98721df2e4a8a12f29b13f86c4a6b0b8a6ab152/vapoursynth_bestsource-23-py3-none-macosx_15_0_arm64.whl",
     "61cb508b523e0da1fe7798c8a0b3dae0dd801739cef1ba2062233d34ae12c102"),
    ("https://files.pythonhosted.org/packages/78/4a/96b5d75b693c0129535246b1626888695e3d335804d8a00e21e285e8ff18/vapoursynth_mvtools-29-py3-none-macosx_15_0_arm64.whl",
     "c081fb4b367ebd44f2b56cf38e43ff146dd5f31ec31dacbf6cd8bf6560aa2478"),
    ("https://files.pythonhosted.org/packages/ed/3e/17752a01d096e8f950099441ebe2c22058c204ae9c40cb2b717fa656b060/vapoursynth_nnedi3vk-1.0-py3-none-macosx_11_0_arm64.whl",
     "deb9b45c539dfaee786d957247c9a6d503f1c03cf4f30b9cc1c84522ff3efbd3"),
    ("https://files.pythonhosted.org/packages/1e/0b/b986c26275e82d1dcb767eb89fc3bd3c6ad1b3f90b65227365fde278d02c/vapoursynth_sneedif-4.3-py3-none-macosx_15_0_arm64.whl",
     "33869d1ef7429433a52f25c4d8f0320e7770c759655f548858da03cca064159d"),
    ("https://files.pythonhosted.org/packages/06/cb/090b6eb10abea0bd0236fe24a4956f217222901b1a55568b4d31eee46c8f/vapoursynth_znedi3-3.3-py3-none-macosx_15_0_arm64.whl",
     "886af071df4b07254df44be91d6b88c4e489a547a9c34b5f6f1de778881f071d"),
    ("https://files.pythonhosted.org/packages/36/e6/5e227a640c4bb86df70132132eadbf65c01b4d05f6078d771821a6c19e1e/vapoursynth_zsmooth-0.20.1-py3-none-macosx_11_0_arm64.whl",
     "e1aa5274041dc0a36959aa7706f1db9334216c6651a9683503e55a6956a9b1f3"),
]
RAW = "https://raw.githubusercontent.com/"
SCRIPTS = {
    "havsfunc.py": (RAW + "HomeOfVapourSynthEvolution/havsfunc/r33/havsfunc.py", "ad353e019a7640d0"),
    "adjust.py": (RAW + "dubhater/vapoursynth-adjust/master/adjust.py", "22b25995ef37e6d0"),
    "mvsfunc/__init__.py": (RAW + "HomeOfVapourSynthEvolution/mvsfunc/master/mvsfunc/__init__.py", "a08e2bc2d1b255ff"),
    "mvsfunc/mvsfunc.py": (RAW + "HomeOfVapourSynthEvolution/mvsfunc/master/mvsfunc/mvsfunc.py", "1adeb385d19bac1f"),
    "mvsfunc/_metadata.py": (RAW + "HomeOfVapourSynthEvolution/mvsfunc/master/mvsfunc/_metadata.py", "654d75ba830a969d"),
}
# Deux arguments de MVTools portent un mot réservé de Python. Le VapourSynth d'aujourd'hui ne les prend plus sous le nom
# que havsfunc leur donne.
RENAMED = {
    "_lambda=Lambda": "**{'lambda': Lambda}",
    "_global=GlobalMotion": "**{'global': GlobalMotion}",
    "_lambda=rLambda": "**{'lambda': rLambda}",
}
SITE = "outils/python/lib/python3.12/site-packages/"
# Ce dont l'essai n'a pas besoin : l'interface graphique, les essais de Python, ses en-têtes.
USELESS = re.compile(
    r"python/(include|share)/|python/lib/(itcl|tcl|tk|thread|libtcl|libtk|pkgconfig)|"
    r"python/lib/python3\.12/(idlelib|tkinter|turtledemo|test|ensurepip|lib2to3|pydoc_data|config-)|/__pycache__/"
)


def get(url):
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "curl/8"}), timeout=600) as r:
        return r.read()


def fetch(url, digest):
    """Un fichier publié, gardé d'une fois sur l'autre, et refusé si son empreinte n'est pas la bonne."""
    name = url.rsplit("/", 1)[1].replace("%2B", "+")
    for folder, _, files in os.walk(STORE):
        if name in files:
            data = open(os.path.join(folder, name), "rb").read()
            break
    else:
        data = get(url)
        os.makedirs(STORE, exist_ok=True)
        open(os.path.join(STORE, name), "wb").write(data)
    if hashlib.sha256(data).hexdigest() != digest:
        sys.exit(f"{name} : ce n'est pas le fichier attendu")
    return name, data


def script(name):
    """Un des scripts dont havsfunc est fait, à la source ou dans la copie qu'on en a déjà."""
    url, digest = SCRIPTS[name]
    mine = os.path.join(HERE, "havs", name)
    data = open(mine, "rb").read() if os.path.exists(mine) else get(url)
    text = data.replace(b"\r\n", b"\n").decode("utf-8")
    if name == "havsfunc.py":
        for old, new in RENAMED.items():
            text = text.replace(old, new)
    data = text.encode("utf-8")
    if hashlib.sha256(data).hexdigest()[:16] != digest:
        sys.exit(f"{name} : ce n'est pas le script attendu")
    return data


def main(qtgmc, film, kit):
    os.makedirs(kit, exist_ok=True)
    with tarfile.open(os.path.join(kit, "outils.tar.gz"), "w:gz", compresslevel=6) as out:

        def add(name, data, mode=0o644):
            m = tarfile.TarInfo(name)
            m.size, m.mode = len(data), mode
            out.addfile(m, io.BytesIO(data))

        for url, digest in FILES:
            name, data = fetch(url, digest)
            if name.startswith("cpython"):
                with tarfile.open(fileobj=io.BytesIO(data)) as t:
                    for m in t:
                        if m.isdir() or USELESS.search(m.name):
                            continue
                        m.name, m.uid, m.gid, m.uname, m.gname = "outils/" + m.name, 0, 0, "", ""
                        out.addfile(m, t.extractfile(m) if m.isreg() else None)
            elif name.startswith("MoltenVK"):
                with tarfile.open(fileobj=io.BytesIO(data)) as t:
                    add("outils/vulkan/libMoltenVK.dylib", t.extractfile("MoltenVK/MoltenVK/dynamic/dylib/macOS/libMoltenVK.dylib").read(), 0o755)
                    add("outils/vulkan/LICENSE", t.extractfile("MoltenVK/LICENSE").read())
            else:
                with zipfile.ZipFile(io.BytesIO(data)) as z:
                    for i in z.infolist():
                        if not i.is_dir():
                            runs = i.filename.endswith((".dylib", ".so", "/vspipe"))
                            add(SITE + i.filename, z.read(i), 0o755 if runs else 0o644)
            print("  ", name, flush=True)
        for name in SCRIPTS:
            add("outils/havs/" + name, script(name))
        for name in ("essai.py", "banc.vpy"):
            add("outils/" + name, open(os.path.join(HERE, name), "rb").read())
        add("outils/qtgmc", open(qtgmc, "rb").read(), 0o755)
    shutil.copyfile(film, os.path.join(kit, "match.y4m"))
    for name in ("lancer.sh", "LISEZMOI.txt"):
        shutil.copyfile(os.path.join(HERE, "mac", name), os.path.join(kit, name))
    for name in sorted(os.listdir(kit)):
        print(f"{name:16s} {os.path.getsize(os.path.join(kit, name)):12,d} octets")


if __name__ == "__main__":
    main(*sys.argv[1:4])
