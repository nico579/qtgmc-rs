"""AviSynth+ from Python, through its C interface (avisynth_c.h): no more of it than check_plugin.py needs.

Nothing has to be installed: the path of an AviSynth.dll is enough. A Python of 32 bits opens the DLL of 32 bits.
"""

import ctypes
from ctypes import POINTER, byref, c_char_p, c_int, c_int64, c_short, c_uint, c_void_p

INTERFACE = 9  # AviSynth+ 3.7.1
PLANES = (1, 2, 4)
ALIGNMENT = 64


class Value(ctypes.Structure):
    """A value of a script: the letter of its type, and what it holds or where that is."""
    _fields_ = [("kind", c_short), ("size", c_short), ("content", c_void_p)]


class Video(ctypes.Structure):
    _fields_ = [("width", c_int), ("height", c_int), ("rate", c_uint), ("scale", c_uint), ("length", c_int),
                ("pixel_type", c_int), ("samples_per_second", c_int), ("sample_type", c_int), ("samples", c_int64),
                ("channels", c_int), ("image_type", c_int)]


class Filter(ctypes.Structure):
    """A filter: the clip behind it, what it announces, and the functions that AviSynth will call."""


GetFrame = ctypes.WINFUNCTYPE(c_void_p, POINTER(Filter), c_int)
Filter._fields_ = [("child", c_void_p), ("video", Video), ("env", c_void_p), ("get_frame", GetFrame),
                   ("get_parity", c_void_p), ("get_audio", c_void_p), ("set_cache_hints", c_void_p),
                   ("free_filter", c_void_p), ("error", c_char_p), ("user_data", c_void_p)]

FUNCTIONS = {
    "create_script_environment": (c_void_p, c_int),
    "delete_script_environment": (None, c_void_p),
    "get_error": (c_char_p, c_void_p),
    "invoke": (Value, c_void_p, c_char_p, Value, c_void_p),
    "set_var": (c_int, c_void_p, c_char_p, Value),
    "release_value": (None, Value),
    "take_clip": (c_void_p, Value, c_void_p),
    "set_to_clip": (None, POINTER(Value), c_void_p),
    "release_clip": (None, c_void_p),
    "clip_get_error": (c_char_p, c_void_p),
    "new_c_filter": (c_void_p, c_void_p, POINTER(POINTER(Filter)), Value, c_int),
    "get_video_info": (POINTER(Video), c_void_p),
    "get_frame": (c_void_p, c_void_p, c_int),
    "new_video_frame_a": (c_void_p, c_void_p, POINTER(Video), c_int),
    "release_video_frame": (None, c_void_p),
    "get_read_ptr_p": (c_void_p, c_void_p, c_int),
    "get_write_ptr_p": (c_void_p, c_void_p, c_int),
    "get_pitch_p": (c_int, c_void_p, c_int),
    "get_row_size_p": (c_int, c_void_p, c_int),
    "get_height_p": (c_int, c_void_p, c_int),
}


class AviSynth:
    """A script environment."""

    def __init__(self, dll):
        self.library = ctypes.WinDLL(str(dll))
        for name, (result, *arguments) in FUNCTIONS.items():
            function = getattr(self.library, "avs_" + name)
            function.restype, function.argtypes = result, arguments
            setattr(self, name, function)
        self.env = self.create_script_environment(INTERFACE)
        if error := self.get_error(self.env):
            raise RuntimeError(error.decode("mbcs"))
        # AviSynth calls it as long as a clip lives, and does not keep it alive.
        self.painters = []

    def close(self):
        self.delete_script_environment(self.env)

    def run(self, script):
        """What a script gives."""
        text = ctypes.create_string_buffer(script.encode("mbcs"))
        value = self.invoke(self.env, b"Eval", Value(ord("s"), 0, ctypes.addressof(text)), None)
        if value.kind == ord("e"):
            raise RuntimeError(ctypes.string_at(value.content).decode("mbcs"))
        return value

    def text(self, script):
        """The text that a script gives. It belongs to the environment, and nobody has to release it."""
        return ctypes.string_at(self.run(script).content).decode("mbcs")

    def show(self, name, film):
        """Gives scripts a variable that holds the film."""
        rate, scale = film.rate
        blank = self.run(f'BlankClip({len(film)}, {film.width}, {film.height}, "YUV{film.chroma}P{film.bits}", '
                         f'fps={rate}, fps_denominator={scale})')
        given = POINTER(Filter)()
        clip = self.new_c_filter(self.env, byref(given), blank, 1)

        @GetFrame
        def paint(given, n):
            frame = self.new_video_frame_a(self.env, byref(given.contents.video), ALIGNMENT)
            film.draw(n, [(self.get_write_ptr_p(frame, i), self.get_pitch_p(frame, i)) for i in PLANES])
            return frame

        self.painters.append(paint)
        given.contents.get_frame = paint
        value = Value()
        self.set_to_clip(byref(value), clip)
        self.set_var(self.env, name.encode(), value)
        for held in (value, blank):
            self.release_value(held)
        self.release_clip(clip)

    def frames(self, script):
        """The frames of the clip that a script gives: the lines of their planes, one after the other."""
        value = self.run(script)
        clip = self.take_clip(value, self.env)
        self.release_value(value)
        for n in range(self.get_video_info(clip).contents.length):
            frame = self.get_frame(clip, n)
            if error := self.clip_get_error(clip):
                raise RuntimeError(f"frame {n}: {error.decode('mbcs')}")
            yield b"".join(self.lines(frame))
            self.release_video_frame(frame)
        self.release_clip(clip)

    def lines(self, frame):
        for plane in PLANES:
            start, pitch = self.get_read_ptr_p(frame, plane), self.get_pitch_p(frame, plane)
            for y in range(self.get_height_p(frame, plane)):
                yield ctypes.string_at(start + y * pitch, self.get_row_size_p(frame, plane))
