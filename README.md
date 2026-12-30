***English** | [Français](README.fr.md)*

# qtgmc

Tapes, camcorders, DVDs: their video is **interlaced**. Every frame holds two moments, on
alternate lines, and on today's screens everything that moves grows teeth. QTGMC takes the two
moments apart and gives each its own full frame, without combing or shimmer. Since 2010 it has
been the tool of people who restore their footage with care.

Didée found the method, -Vit- made it into QTGMC for AviSynth, and HolyWu carried it over to
VapourSynth in havsfunc. Until now you had to install one of these two frameworks, half a dozen
plugins and a script. Here is the same tool as a single program, rewritten in Rust, for Windows,
Linux and macOS: one file to drop beside ffmpeg, and the frames of havsfunc r33, byte for byte. It
is also a plugin, for [video editors, AviSynth+ and
VapourSynth](#in-your-editor-avisynth-or-vapoursynth).

![Combing: every other line shows the object at another moment](docs/img/en/peigne.svg)

**The [guide](docs/understanding.md) starts from scratch and explains everything, with diagrams**:
what a field is, why badly deinterlaced video shimmers, and what each step does about it.

## Why this rather than AviSynth or VapourSynth?

QTGMC is a script: it makes other people's plugins work together. On a new computer, you
therefore begin by building the workshop. For AviSynth, that means AviSynth+, four plugins
(MaskTools2, MVTools2, nnedi3, RgTools), two scripts, and something to open the video; for
VapourSynth, Python, VapourSynth, five plugins, three modules and, again, something to open the
video. Every part has its version, they have to get along, and you still have your own script to
write.

**Here, everything is in one file, and there is nothing to install.** It takes some twenty
megabytes and asks for nothing beside it but ffmpeg, which it calls by itself to open the video
and to save the result, sound included. Drop it in a folder, without being an administrator of the
machine; delete it when you no longer want it. One short command is enough, for one video or for a
hundred. It starts at once, where most of the plugins that open videos first read the whole file to
index it, and it shares the work between the processor's cores by itself.

**Yet these are the same frames:** those of havsfunc to the pixel, and those of the original script,
under AviSynth, to within one level out of 255 on average,
[neither being truer than the other](docs/ecarts.md#loriginal-exécuté). They are also the same 89
settings, under the same names: what has been written about QTGMC since 2010 still applies.

**And they will stay so.** A workshop is alive, and its parts change. havsfunc
[dropped QTGMC](https://github.com/HomeOfVapourSynthEvolution/havsfunc/releases/tag/r34) in
November 2025 in favour of a rewrite, in vs-jetpack, which has settings of its own and gives
another picture. Since [its version R80](https://github.com/vapoursynth/vapoursynth/blob/master/ChangeLog),
of September 2026, VapourSynth no longer loads the plugins made for its old interface. This file
depends on neither, and will give in ten years what it gives today.

**It is faster than either.** Here is how many frames a second each of them makes, with the ordinary
settings, out of a 704 by 576 video. The small laptop is of 2018 (Intel i3-8130U, two cores), the
workstation of 2017 (Xeon E3-1505M v6, four cores):

| | Small laptop | Workstation |
|---|---|---|
| **qtgmc** | **51** | **127** |
| vs-jetpack, under VapourSynth | 36 | 88 |
| havsfunc, under VapourSynth | 29 | 65 |
| QTGMC under AviSynth+ | 30 | 56 |

`Preset=Faster` is three times as fast, and qtgmc stays ahead there, as it does with videos of 10
and 16 bits. This was [measured](docs/verification.md#la-vitesse) on a public clip, and anyone can
do it again.

**It can also share the work with the graphics card**, and the frames are still the same, byte for
byte. Add `opencl=True`: even the modest chip of the small laptop makes it a third faster. That is
without the encoding; for an mp4, [the chip can take care of it too](#an-mp4-twice-as-fast). A
larger card does not bring more: the Quadro P4000 of the workstation gains it only a sixth, because
more than half of the work stays with the processor. Before trusting it with the film, the program
puts the card through an examination: it has to give the pixels of the processor, and quickly enough
to help it. Otherwise the program does without it, and says so. [One page](docs/carte-graphique.md),
in French, tells what the card is given to do, how we know that it does it right, and what holds it
back. We have tried two Intel chips and one NVIDIA card. It takes part in 8-bit video only, which is
what tapes, camcorders and DVDs give.

**It says what it is doing.** An unknown setting, a video it cannot read, a field order nobody
gave: it stops, and one sentence tells you what to change. The [guide](docs/understanding.md)
tells every step to someone who knows nothing about it, and [one page](docs/ecarts.md), in French,
lists everything the port lacks or does differently.

If QTGMC is only one step of a longer restoration, made of other filters you tune while watching the
picture in a preview window, stay in AviSynth or VapourSynth: qtgmc [goes there
too](#in-your-editor-avisynth-or-vapoursynth). Keep the original script if your setup works and you
are happy with it. If you would rather have buttons than commands,
[StaxRip](https://github.com/staxrip/staxrip), on Windows, and
[VapourBox](https://github.com/StuartCameronCode/VapourBox), on Windows, macOS and Linux, run QTGMC
for you. And if you have a powerful graphics card, would like it to do everything, and can do
without QTGMC's exact frames, look at rigaya's encoders, [NVEncC](https://github.com/rigaya/NVEnc)
for Nvidia, [QSVEncC](https://github.com/rigaya/QSVEnc) for Intel and
[VCEEncC](https://github.com/rigaya/VCEEnc) for AMD: they read the video, deinterlace it and encode
it by themselves, and since the spring of 2026 their `--vpp-rtgmc` filter is a QTGMC of their own,
relaxed to suit the card.

## Install

On a Mac with an Apple chip, and on Linux, [Homebrew](https://brew.sh) installs qtgmc and ffmpeg
in one command:

```
brew install nico579/tap/qtgmc
```

Everywhere else, take the archive of your system:

| System | Archive, in the [releases](../../releases) | Once unpacked |
|---|---|---|
| Windows 10 or 11 | `qtgmc-windows-x86_64.zip` | nothing else |
| Linux, PC | `qtgmc-linux-x86_64.tar.gz` | nothing else |
| Linux, ARM | `qtgmc-linux-arm64.tar.gz` | nothing else |
| macOS, Apple chip | `qtgmc-macos-arm64.zip` | `xattr -d com.apple.quarantine qtgmc` |
| macOS, Intel chip | `qtgmc-macos-x86_64.zip` | `xattr -d com.apple.quarantine qtgmc` |

Put `qtgmc` in a folder of your `PATH`, and open a terminal where your videos are.

You also need [ffmpeg](https://ffmpeg.org/download.html). qtgmc does not contain it, but calls it
by itself, to open your videos and to save the result. One command installs it:
`winget install ffmpeg` on Windows, `brew install ffmpeg` on macOS, `sudo apt install ffmpeg` on
Debian and Ubuntu. Or simply put it in the same folder as qtgmc. Any version from 4.4, of 2021,
will do.

On macOS, the system refuses downloaded programs it does not know, and the command in the table
lifts that refusal. On Linux, a distribution from 2019 or later will do.

Inside a video editor, VirtualDub, AviSynth+ or VapourSynth, it is [the
plugin](#in-your-editor-avisynth-or-vapoursynth) you need.

## Examples

### One video, from start to finish

```
qtgmc video.mpg video-50p.mp4
```

ffmpeg opens the video, qtgmc deinterlaces it, and ffmpeg saves the result with the sound of the
original, in H.264 and AAC, which every device can play. The result has twice as many frames, 50 a
second instead of 25, or 59.94 instead of 29.97: each of the two moments has its own, and motion is
fluid again.

If qtgmc stops and asks for `TFF`, the video does not say which of its two fields came first. Add
`TFF=True`; if moving things then jitter back and forth, it was `TFF=False`. And if you do not even
know whether the video is interlaced, ffmpeg counts, in its last lines, the frames of each kind,
`TFF`, `BFF` (that is `TFF=False`) or `Progressive`:

```
ffmpeg -i video.mpg -vf idet -an -f null -
```

Every setting is added the same way, one after the other. They are those of QTGMC, under their
own names: what a script calls `QTGMC(Preset="Slow", EZDenoise=2.0)` is written here
`Preset=Slow EZDenoise=2.0`.

### Depending on the video

**A digitised VHS tape**, to be archived without losing anything:

```
qtgmc vhs.avi vhs-50p.mkv TFF=True ThSCD1=300 ChromaMotion=False --vf "crop=688:560:16:8,setsar=12/11" -- -c:v ffv1 -level 3 -g 1 -slicecrc 1 -c:a copy
```

`ThSCD1=300 ChromaMotion=False` allows for the grain of the tape, which otherwise passes for a
scene change, and the picture starts to alternate between sharp and soft. `--vf` has ffmpeg
prepare the picture before qtgmc sees it: `crop` removes the unstable edges of the tape (the width,
the height, then what is taken off on the left and at the top, always in multiples of 4), and
`setsar` gives the shape of the pixels, which many captures do not tell: 12/11 in Europe, 10/11 in
America.

What follows `--` tells ffmpeg how to save the result, instead of what it does by default, which is
`-c:v libx264 -crf 18 -pix_fmt yuv420p -c:a aac`. Here, FFV1 saves the picture without loss, and
`-c:a copy` takes the sound as it is; you will make copies for watching from it later.

**A DV camcorder or a DVD** needs nothing more than the first command. Only, the film of a DVD is
cut into files of one gigabyte, which ffmpeg puts end to end if you name them like this:

```
qtgmc "concat:VTS_01_1.VOB|VTS_01_2.VOB" dvd-50p.mp4
```

**An HD camcorder** in 1080i, AVCHD or HDV:

```
qtgmc 00001.MTS 00001-50p.mp4 Preset=Faster
```

There are five times as many pixels, hence five times as much to compute; and, as -Vit- said
himself, HD gains little from the slowest presets.

**A video you are going to edit**, in DaVinci Resolve for instance:

```
qtgmc video.mpg video-50p.mov -- -c:v ffv1 -level 3 -g 1 -c:a pcm_s16le
```

Picture and sound are kept intact, and [Resolve can read
FFV1](https://documents.blackmagicdesign.com/SupportNotes/DaVinci_Resolve_21_Supported_Codec_List.pdf).
If your editing program cannot, put `prores_ks -profile:v 3`, that is ProRes, in place of
`ffv1 -level 3 -g 1`: the loss cannot be seen. Allow some fifty gigabytes an hour. The project is
then set to 50 frames a second; if it has to stay at 25, add `FPSDivisor=2` before the two dashes.

**A capture in 10 bits or more**, in ProRes or v210 for instance, goes through with all its shades.
You only have to save it in a format that can hold them, which the mp4 made by default is not:

```
qtgmc capture.mov capture-50p.mkv -- -c:v ffv1 -level 3 -g 1 -c:a copy
```

A video of 10 bits takes half as much time again as one of 8, and a video of 16 bits two thirds
more.

**A video that is already progressive but shimmers**, because it was badly deinterlaced long ago, or
shrunk without care:

```
qtgmc film.mkv film-qtgmc.mkv InputType=1
```

The number of frames does not change. If some teeth remain, try `InputType=2 TFF=True`, then
`InputType=3 TFF=True`. A sound progressive video needs nothing at all.

### Depending on what you want

| To | Add |
|---|---|
| go three times as fast | `Preset=Faster` |
| have the graphics card help, for the same frames | `opencl=True` |
| get a gentler picture, without rims around the edges | `Sharpness=0.4` |
| get a crisper picture | `Sharpness=1.2 SLMode=1` |
| calm a picture that still shimmers | `TR2=3` |
| remove noise | `EZDenoise=2.5` |
| remove it with more care, and much more slowly | `EZDenoise=2.5 NoisePreset=Slow` |
| see what would be removed | `EZDenoise=2.5 ShowNoise=True` |
| keep the grain of the original | `EZKeepGrain=1.0` |
| stay closer to the original | `SourceMatch=1` |
| stay as close to it as possible, two to three times more slowly | `SourceMatch=3 Lossless=2` |
| get slanting lines with fewer steps | `EdiMode=EEDI3+NNEDI3` |
| keep 25 frames a second instead of 50 | `FPSDivisor=2` |
| the same 25, with motion softened by a little blur | `FPSDivisor=2 ShutterBlur=1 ShutterAngleSrc=30 ShutterAngleOut=180` |
| cure a first or last line that flickers | `Border=True` |
| treat an edited video, with many cuts | `--scene-cuts` |
| see all the settings in use, written on the picture | `ShowSettings=True` |

Most of these values are the ones advised by
[-Vit-'s documentation](http://avisynth.nl/index.php/QTGMC), which describes every setting and
remains the reference.

### An mp4 twice as fast

```
qtgmc video.mpg video-50p.mp4 opencl=True -- -c:v h264_qsv -q:v 22 -c:a aac
```

When you write an mp4, x264, the encoder, takes as much work as QTGMC. Graphics chips have one ready
made, which ffmpeg can use. With it and `opencl=True`, the small laptop goes from 27 frames a second
to 62; for the same quality, the file is a fifth larger. `h264_qsv` is the one from Intel, the only
one we have measured. NVIDIA's is called `h264_nvenc`, AMD's `h264_amf`, Apple's
`h264_videotoolbox`, and each sets the quality in its own way: `ffmpeg -h encoder=h264_nvenc`, for
instance, tells which. If `h264_nvenc` asks for driver 610 and your card is a GTX 10 or an older
one, which will never have it, take an ffmpeg from before the summer of 2026.

### Try before you launch

```
qtgmc video.mpg test.mp4 Preset=Draft --ss 60 --t 10
```

This takes ten seconds (`--t`), one minute into the video (`--ss`). `Preset=Draft` is coarse, but
ten times as fast: it is enough to check the field order and the cropping. On a DVD, ffmpeg may
complain about the first scrap of sound, which it finds cut in two: it is of no consequence. To
compare two settings, save the extract with each of them, then watch them side by side:

```
ffmpeg -i a.mp4 -i b.mp4 -filter_complex hstack a-b.mp4
```

If the file to write exists already, qtgmc stops rather than erase it; `-y` tells it to go ahead.

### A whole folder

On Windows, in PowerShell:

```
foreach ($f in dir *.mpg) { qtgmc $f.Name "$($f.BaseName)-50p.mp4" }
```

On Linux and macOS:

```
for f in *.mpg; do qtgmc "$f" "${f%.*}-50p.mp4"; done
```

### In a chain with other programs

A dash instead of a file name stands for raw frames, in the y4m format, received from another
program or sent to it. This shows the extract on the screen at once, without writing anything:

```
qtgmc video.mpg - Preset=Draft --ss 60 --t 10 | ffplay -
```

And this makes qtgmc the last step of a VapourSynth script:

```
vspipe -c y4m film.vpy - | qtgmc - film-50p.mkv TFF=True
```

Frames received that way come without sound, and VapourSynth does not say which field came first:
hence the `TFF`. And on Windows, type these two commands in the Command Prompt (`cmd`): PowerShell 5,
the one Windows usually opens, damages the frames that pass from one program to the next. PowerShell
7.4 and later leave them alone.

## In your editor, AviSynth+ or VapourSynth

qtgmc also comes as a **plugin**, for those who work in another program. It is the same engine
behind other doors, and all in one file again: neither ffmpeg nor any other plugin beside it. In the
[releases](../../releases), take the `qtgmc-plugins` archive of your system: `windows-x86_64`,
`linux-x86_64`, `linux-arm64`, or `macos` for both kinds of Mac. There is also `windows-x86`, for
the programs that have stayed at 32 bits; more on this below.

**In VapourSynth**, load `qtgmc_rs.dll` (`libqtgmc_rs.so` on Linux, `libqtgmc_rs.dylib` on macOS),
or put it in the folder of plugins, which are loaded by themselves:

```
core.std.LoadPlugin("C:/plugins/qtgmc_rs.dll")
clip = core.qtgmc.QTGMC(clip, Preset="Slower", TFF=True)
```

The settings are those of havsfunc. A script written for it only has to change the name it calls: it
gets the same frames, byte for byte, in a little over half the time.

**In AviSynth+**, on Windows, from version 3.7.1 on, put `qtgmc_rs.dll` in `plugins64+`:

```
AviSource("vhs.avi").AssumeTFF()
QTGMC_rs(Preset="Slower")
```

The function is called `QTGMC_rs` so that it can live beside the original script. The sound goes
through untouched, and `Prefetch` is not needed: the work is already shared between the cores.

**In VirtualDub**, on Windows, put `qtgmc.vdf` in the folder `plugins64`, beside the program; create
it if there is none. This goes for VirtualDub2 and for the original VirtualDub, 1.9.11 or 1.10.4.
QTGMC is then in the list of filters (*Video > Filters > Add*). Put it first, before whatever crops
or resizes the picture. It doubles the frame rate by itself; its dialog has the usual settings, and
a line for the others.

**If your VirtualDub or your AviSynth+ is a 32-bit one**, take the archive `windows-x86` instead:
`qtgmc.vdf` then goes in `plugins32`, and `qtgmc_rs.dll` in `plugins+`. It needs Windows 10 or 11,
as the program does. The frames are the same, byte for byte. But if you have the choice, prefer
64 bits. In 32, the processor lends a program only half of its registers, and QTGMC runs at four
fifths of its speed. And everything has to fit in 2 GB: plenty for a tape, and enough for 1080i with
every preset but one, `Placebo` in 4:2:2 beyond 8 bits. When room runs short, the plugin takes more
time; if it still cannot manage, it says so, and your program carries on.

**In a video editor** that takes OpenFX effects, put the folder `QTGMC.ofx.bundle` where the editor
looks for them:

| System | Folder |
|---|---|
| Windows | `C:\Program Files\Common Files\OFX\Plugins` |
| macOS | `/Library/OFX/Plugins`, then `sudo xattr -dr com.apple.quarantine QTGMC.ofx.bundle` there |
| Linux | `/usr/OFX/Plugins` |

QTGMC is then among the effects, in the group Deinterlace. For it to work well:

- set the timeline to **twice the frame rate of the video**, 50 for 25, 59.94 for 29.97. The editor
  then shows each frame twice, and the effect puts in their place the two moments it held. At the
  rate of the video, it can give only one of the two;
- put QTGMC **first**, before whatever resizes, moves or recolours the picture;
- have the editor itself **deinterlace nothing**. DaVinci Resolve does it unasked to any clip it
  knows to be interlaced: declare the clip progressive (*Clip Attributes > Video > Field Dominance:
  Progressive*). In VEGAS Pro, choose *Deinterlace method: None* and *Resample mode: Disable*;
- give the timeline **the size of the video**: Resolve and Baselight bring the clip to that size
  before the effect, and a stretched picture has no fields left to tell apart;
- if the video has 10 bits or more, tick *16 bits* among the settings of the effect. What an editor
  hands over does not show the depth of the file, and the plugin would work on 8 bits;
- if motion jerks back and forth, the fields are taken in the wrong order: choose the other one in
  the menu *Field order*. A DV tape needs *Bottom field first* when the editor says nothing of it.

We have tried it in DaVinci Resolve 20.3 (the free version, on Windows),
[Natron](https://github.com/NatronGitHub/Natron) 2.5 and
[BananaV](https://github.com/acasoq-web/BananaV) 0.4. A reader of doom9 [runs it in
Baselight](https://forum.doom9.org/showthread.php?p=2053928#post2053928), on a Mac. Nobody has told
us about VEGAS Pro yet: if you use it, [let us know](../../issues) how it goes. Kdenlive and Shotcut
cannot take it in, because the engine they share shows an effect one frame at a time, and QTGMC
needs the neighbouring ones. For them, deinterlace the file first.

[One page](docs/greffons.md), in French, tells how the plugin works in each of these programs, how
fast it is, and how we know that its frames are right.

## What it does not do

- **Numbers with a fraction.** It computes on whole ones, of 8 to 16 bits per component. ffmpeg
  converts the other videos for it, and in an editor the plugin sees to it; in AviSynth+ and
  VapourSynth, convert the clip first.
- **Two of the settings for noise**: `Denoiser=knlmeanscl`, a denoiser made for graphics cards, and
  `NoiseDeint=generate`, which draws random noise, so that the original itself never gives the same
  twice.
- **Films.** A film made for the cinema is not interlaced video. On a European DVD, the two fields
  of a frame usually come from the same moment, and there is nothing to deinterlace; on an American
  DVD, they are spread over several frames, and that is a job for ffmpeg's `fieldmatch` and
  `decimate` filters.

[`docs/ecarts.md`](docs/ecarts.md) has the complete list, in French.

## How we know that the frames are the same

Two programs that claim to do the same thing can judge each other. So the port and havsfunc r33
are given the same videos and the same settings, and their outputs are compared byte by byte: 433
chosen cases, in which every setting takes its turn; 354 for the interpolator alone, NNEDI3; 4,200
drawn at random, video and settings alike. Wherever the original has an answer, the port gives the
same one. The tools are in [`tools/`](tools), for anyone who would like to
[repeat the experiment](docs/verification.md). And for those without VapourSynth, `cargo test` draws
four small films, of 8, 10 and 16 bits, deinterlaces them in fifty ways, and checks the fingerprints
of havsfunc's frames. The plugin goes through the same fifty ways inside a real VapourSynth, on each
of the five kinds of machines we publish for, and inside a real AviSynth+, of 64 and of 32 bits.

Above 8 bits, the original itself makes a few mistakes: some of its thresholds do not grow as the
numbers do, and the picture comes out a little too bright, or its noise is hardly removed. There the
port does not follow it. It is compared with a havsfunc put right in the same places, and nowhere
else. [One page](docs/ecarts.md#au-delà-de-8-bits), in French, says where, and how we know that the
correction is the right one.

One qualification: some of the original's plugins round differently from one family of processors
to another. The port follows their AVX2 computation, that of nearly every PC, and keeps to it
everywhere: on a Mac with an M5 Pro chip, 388 outputs out of 388 were those of the PC.

## Build

It takes a recent Rust, which [rustup](https://rustup.rs) installs, and nothing else:

```
cargo test --release
cargo build --release
```

The program is in `target/release`. It finds out by itself what the processor can do: no compilation
option is needed. The plugin is built apart, with `cargo build --release -p qtgmc-plugin`.

## Documents

In English:

- [`docs/understanding.md`](docs/understanding.md): the guide, from what a field is to the last
  settings.
- [`docs/trials.md`](docs/trials.md): what we tried in order to do better than QTGMC, and what is
  left of it.

In French:

- [`docs/ecarts.md`](docs/ecarts.md): what the port lacks, what it does differently, and the seven
  points where havsfunc had already moved away from -Vit-'s script.
- [`docs/verification.md`](docs/verification.md): what was compared, how to do it again, and the
  measurements of speed.
- [`docs/pipeline-qtgmc.md`](docs/pipeline-qtgmc.md): the original chain, operation by operation,
  and how it was made fast.
- [`docs/carte-graphique.md`](docs/carte-graphique.md): what `opencl=True` gives the graphics card to
  do, and why the frames do not change.
- [`docs/greffons.md`](docs/greffons.md): the plugin, how it fits into an editor, AviSynth+ and
  VapourSynth, and how fast it is there.
- [`docs/znedi3-port.md`](docs/znedi3-port.md), [`docs/eedi3-port.md`](docs/eedi3-port.md),
  [`docs/debruiteurs.md`](docs/debruiteurs.md) and [`docs/arm.md`](docs/arm.md): the arithmetic of
  each plugin, and the port to Apple's chips.

## Licence, author and credits

[GPL, version 2 only](LICENSE). The program is translated from programs that their authors gave
away, nearly all of them under this licence: the [credits](CREDITS.md) name them one by one, with
what comes from each. The merit of QTGMC belongs to Didée, to -Vit-, and to those who wrote its
plugins.

Designed and architected by Nicolas Martin ([@nico579](https://github.com/nico579)). Code developed
with the assistance of Claude (Anthropic) as a development tool.
