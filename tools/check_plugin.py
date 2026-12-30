"""The compiled plugin, tried in a real host.

    python tools/check_plugin.py LIBRARY [PROGRAM FILM.y4m [FILM.y4m ...]]
    python tools/check_plugin.py --avisynth AviSynth.dll LIBRARY PROGRAM FILM.y4m [FILM.y4m ...]

LIBRARY is the plugin, under any of its names: qtgmc_rs.dll, libqtgmc_rs.so, libqtgmc_rs.dylib and QTGMC.ofx are the
same file. Every case of tools/cases/images.txt is asked of it inside VapourSynth, which `pip install vapoursynth`
brings on every system, and of PROGRAM, the command line tool: the frames must be the same, byte for byte. The films
are those that `cargo test --test images` leaves in target/tmp. With LIBRARY alone, we only see that hosts can open it.

On Windows, --avisynth does the same inside AviSynth+ (3.7.1 or later), which need not be installed. If that DLL is of
32 bits, so must be LIBRARY and Python.

At the door of the editors, we only ring: the file must introduce its plugin the way an OpenFX host expects. What lies
behind is tried by `cargo test -p qtgmc-plugin`, which plays the editor.
"""

import argparse
import ctypes
import itertools
import json
import shlex
import subprocess
import sys
from pathlib import Path

CASES = Path(__file__).with_name("cases") / "images.txt"
CHROMA = {"420": (1, 1), "422": (1, 0), "444": (0, 0)}
FIELDS = "pbt"  # progressive, bottom field first, top field first: 0, 1 and 2 for VapourSynth


class OfxPlugin(ctypes.Structure):
    """What a file says of a plugin, in ofxCore.h."""
    _fields_ = [("api", ctypes.c_char_p), ("api_version", ctypes.c_int), ("identifier", ctypes.c_char_p),
                ("major", ctypes.c_uint), ("minor", ctypes.c_uint), ("set_host", ctypes.c_void_p),
                ("main_entry", ctypes.c_void_p)]


def ring(library):
    """The plugin that the file introduces to editors."""
    file = ctypes.CDLL(str(library))
    file.OfxGetPlugin.restype = ctypes.POINTER(OfxPlugin)
    assert file.OfxGetNumberOfPlugins() == 1
    plugin = file.OfxGetPlugin(0).contents
    assert (plugin.api, plugin.api_version) == (b"OfxImageEffectPluginAPI", 1)
    return plugin.identifier.decode()


class Film:
    """A y4m film, in memory."""

    def __init__(self, path):
        self.name = Path(path).name
        header, _, self.body = Path(path).read_bytes().partition(b"\n")
        self.tags = tags = {tag[:1]: tag[1:] for tag in header.decode().split()[1:]}
        self.width, self.height = int(tags["W"]), int(tags["H"])
        self.rate = tuple(map(int, tags["F"].split(":")))
        self.chroma, depth = tags["C"][:3], tags["C"][4:] if tags["C"][3:4] == "p" else ""
        self.bits = int(depth) if depth.isdigit() else 8  # 422p10, but also 420paldv
        # In bytes, and in lines.
        (ssx, ssy), sample = CHROMA[self.chroma], 1 if self.bits == 8 else 2
        luma, chroma = (self.width * sample, self.height), ((self.width >> ssx) * sample, self.height >> ssy)
        self.sizes = [luma, chroma, chroma]
        self.step = len(b"FRAME\n") + sum(width * height for width, height in self.sizes)

    def __len__(self):
        return len(self.body) // self.step

    def y4m(self):
        """The film as it was read, but for the tags that changed since."""
        return " ".join(["YUV4MPEG2", *map("".join, self.tags.items())]).encode() + b"\n" + self.body

    def draw(self, n, planes):
        """Copies frame n to a host, which gives of each plane the address, and the way from a line to the next."""
        at = n * self.step + len(b"FRAME\n")
        for (width, height), (to, stride) in zip(self.sizes, planes):
            for y in range(height):
                ctypes.memmove(to + y * stride, self.body[at:at + width], width)
                at += width


class InVapourSynth:
    def __init__(self, library):
        # Not at the top: there is no VapourSynth of 32 bits.
        import vapoursynth
        self.vs, self.core = vapoursynth, vapoursynth.core
        self.core.std.LoadPlugin(library)
        print("VapourSynth", self.core.core_version.release_major, "sees", self.core.qtgmc.name)

    def open(self, film):
        rate, scale = film.rate
        form = self.core.query_video_format(self.vs.YUV, self.vs.INTEGER, film.bits, *CHROMA[film.chroma])
        blank = self.core.std.BlankClip(width=film.width, height=film.height, format=form.id, length=len(film),
                                        fpsnum=rate, fpsden=scale)

        def paint(n, f):
            frame = f.copy()
            film.draw(n, [(ctypes.cast(frame.get_write_ptr(i), ctypes.c_void_p).value, frame.get_stride(i))
                          for i in range(3)])
            return frame

        clip = blank.std.ModifyFrame(blank, paint)
        self.clip = clip.std.SetFieldBased(FIELDS.index(film.tags["I"])) if "I" in film.tags else clip

    def frames(self, settings):
        for frame in self.core.qtgmc.QTGMC(self.clip, **settings).frames(close=True):
            yield b"".join(bytes(plane) for plane in frame)

    def close(self):
        pass


class InAviSynth:
    def __init__(self, library, dll):
        from avisynth import AviSynth
        self.host = AviSynth(dll)
        self.host.run(f'LoadPlugin("{library}")')
        print(self.host.text("VersionString()"), "sees QTGMC_rs")
        # One script out of two asks for several frames at a time.
        self.ends = itertools.cycle(["", ".Prefetch(4)"])

    def open(self, film):
        # AviSynth knows which field of a clip comes first, but not whether there are fields at all. The plugin takes
        # them for granted; let the film say the same to the program.
        film.tags.setdefault("I", "t")
        self.host.show("film", film)

    def frames(self, settings):
        # Numbers, texts and booleans: a script writes them the way JSON does.
        written = ", ".join(f"{name}={json.dumps(value)}" for name, value in settings.items())
        return self.host.frames(f"film.QTGMC_rs({written})" + next(self.ends))

    def close(self):
        self.host.close()


def value(text):
    """A setting, as a script would write it."""
    if text in ("True", "False"):
        return text == "True"
    for number in (int, float):
        try:
            return number(text)
        except ValueError:
            pass
    return text


def from_plugin(host, words):
    settings = {"TFF": True} | {key: value(text) for key, text in (word.split("=", 1) for word in words)}
    return b"".join(b"FRAME\n" + frame for frame in host.frames(settings))


def from_program(program, film, words):
    run = subprocess.run([program, "-", "-", "TFF=True", *words], input=film.y4m(), capture_output=True)
    if run.returncode:
        sys.exit(f"{' '.join(words)}: {run.stderr.decode()}")
    return run.stdout.partition(b"\n")[2]


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--avisynth", metavar="AviSynth.dll")
    parser.add_argument("library")
    parser.add_argument("program", nargs="?")
    parser.add_argument("films", metavar="FILM.y4m", nargs="*")
    given = parser.parse_args()
    library = str(Path(given.library).resolve())
    print("editors see", ring(library))
    host = InAviSynth(library, Path(given.avisynth).resolve()) if given.avisynth else InVapourSynth(library)
    if not given.program:
        return
    program = str(Path(given.program).resolve())
    cases = [shlex.split(line.partition("#")[0]) for line in CASES.read_text(encoding="utf-8").splitlines()]
    wrong = tried = 0
    for film in map(Film, given.films):
        host.open(film)
        for words in filter(None, cases):
            tried += 1
            if from_plugin(host, words) != from_program(program, film, words):
                wrong += 1
                print("DIFFERENT", film.name, *words)
    host.close()
    print(f"{tried} outputs, {wrong} different from the program's")
    sys.exit(wrong > 0 or not tried)


if __name__ == "__main__":
    main()
