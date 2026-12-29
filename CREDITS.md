# Where this program comes from

This port invents nothing of what makes QTGMC good. The method and the filters are the work of the people
below; the program is a translation, and a derivative work of theirs.

## The method

- **Didée** found it: MCBob in 2006, then TempGaussMC in 2008, published on the doom9 forum.
- **-Vit-** made TempGaussMC into QTGMC for AviSynth, from 2010 on, and documented every setting.
- **HolyWu** carried QTGMC over to VapourSynth in
  [havsfunc](https://github.com/HomeOfVapourSynthEvolution/havsfunc). Its revision 33 is the model this port
  reproduces.

## The code

Each folder or file of `src/` bears the name of the program it was translated from. The originals are in C++,
C or Python; they were rewritten in Rust in 2026, then reorganised for speed. The copyright notices below are
theirs.

| In `src/` | Translated from | Copyright | Licence |
|---|---|---|---|
| `mvtools` | [MVTools](https://github.com/dubhater/vapoursynth-mvtools) v24 for VapourSynth | Manao; A. G. Balakhnin aka Fizick, 2005-2006; SimpleResize by Tom Barry; dubhater and contributors | GPL 2 or later |
| `mvtools/sad`, the SATD | [x264](https://www.videolan.org/developers/x264.html), as found in MVTools | x264 project, 2003-2022: Laurent Aimar, Loren Merritt and others | GPL 2 or later |
| `nnedi3`, `weights/` | [znedi3](https://github.com/sekrit-twc/znedi3) r3.3, after NNEDI3 by tritical, whose trained weights it uses | sekrit-twc; Kevin Stone aka tritical | GPL 2 |
| `eedi3` | [EEDI3m](https://github.com/HomeOfVapourSynthEvolution/VapourSynth-EEDI3) r8 | Kevin Stone, 2010; some part by Laurent de Soras, 2013; HolyWu | GPL 2 or later |
| `dfttest` | [DFTTest](https://github.com/HomeOfVapourSynthEvolution/VapourSynth-DFTTest) r6 | Kevin Stone, 2007-2010; HolyWu | GPL 2 or later |
| `fft3dfilter` | [FFT3DFilter](https://github.com/myrsloik/VapourSynth-FFT3DFilter) R2 | A. G. Balakhnin aka Fizick, 2004-2006; Yusuke Nakamura, 2015; Fredrik Mellbin | **GPL 2 only** |
| `fftw` | [FFTW](https://www.fftw.org) 3.3.10 | Matteo Frigo, 2003, 2007-2014; Massachusetts Institute of Technology, 2003, 2007-2014 | GPL 2 or later |
| `fmtc` | [fmtconv](https://gitlab.com/EleonoreMizo/fmtconv) r30 | Laurent de Soras | WTFPL 2 |
| `zimg` | [zimg](https://github.com/sekrit-twc/zimg) 3.0.6 | sekrit-twc | WTFPL 2 |
| `vs/rgvs` | [RemoveGrainVS](https://github.com/vapoursynth/vs-removegrain) | Laurent de Soras, 2012; Fredrik Mellbin, 2013 | WTFPL 2 |
| `vs`, `text` | [VapourSynth](https://github.com/vapoursynth/vapoursynth) R76 | Fredrik Mellbin, 2012-2026 | LGPL 2.1 or later |
| `qtgmc`, `havs` | [havsfunc](https://github.com/HomeOfVapourSynthEvolution/havsfunc) r33 | HolyWu | Unlicense (the r33 tag itself carries no licence file) |
| `font` | [Terminus Font](https://terminus-font.sourceforge.net), as found in VapourSynth | Dimitar Toshkov Zhekov, 2012, with Reserved Font Name "Terminus Font" | SIL OFL 1.1, in [`src/ter-116n.ofl.txt`](src/ter-116n.ofl.txt) |

The motion search also uses ideas, but no code, from x264 and
[MVUtensils](https://github.com/myrsloik/mvutensils) (GPL 2 or later): judging many vectors at once.

## The doors of the plugin

The plugin talks to its hosts through the C interfaces they publish. The few declarations it needs were
written out in Rust from their headers; nothing else of theirs is in it.

| In `plugin/src/` | Interface | Copyright | Licence |
|---|---|---|---|
| `ofx/api.rs` | [OpenFX](https://github.com/AcademySoftwareFoundation/openfx), begun by Bruno Nicoletti at The Foundry | OpenFX and contributors to the OpenFX project | BSD 3-Clause, in [`THIRD-PARTY-LICENSES.txt`](THIRD-PARTY-LICENSES.txt) |
| `avisynth/api.rs` | `avisynth_c.h`, of [AviSynth+](https://github.com/AviSynth/AviSynthPlus) | Kevin Atkinson, 2003; AviSynth+ project, 2020 | GPL 2 or later, with an exception for independent plugins |
| `vapoursynth/api.rs` | `VapourSynth4.h`, of [VapourSynth](https://github.com/vapoursynth/vapoursynth) | Fredrik Mellbin, 2012-2026 | LGPL 2.1 or later |
| `virtualdub/api.rs` | `vdvideofilt.h` and `vdplugin.h`, of VirtualDub, with what [VirtualDub2](https://github.com/shekh/VirtualDub2) adds to them | Avery Lee, 1998-2007 | GPL 2 or later for the first, zlib for the second |

What the hosts expect of a plugin, we also learnt by reading others, without taking any code from them: the
Deinterlace of [openfx-misc](https://github.com/NatronGitHub/openfx-misc),
[ntsc-rs](https://github.com/ntsc-rs/ntsc-rs), [gyroflow](https://github.com/gyroflow/gyroflow-plugins), and
Bwdif for [VapourSynth](https://github.com/HomeOfVapourSynthEvolution/VapourSynth-Bwdif) and
[AviSynth+](https://github.com/Asd-g/AviSynth-BWDIF).

## The licence that follows

Those licences add up, and the narrowest one decides: FFT3DFilter is under version 2 of the GPL and no other,
so the whole is distributed under the **GNU General Public License, version 2 only** ([`LICENSE`](LICENSE)).

This has a consequence for contributors: nothing under version 3 of the GPL can be brought in. That is the
case of DFTTest from its revision r7 on, and of AddGrain. The port therefore follows the code of DFTTest r6;
the computation is the same, but for one approximate inverse that r7 refines.

## The program it calls

[ffmpeg](https://ffmpeg.org), begun by Fabrice Bellard in 2000, opens the videos and saves the results. It is
not part of this program, and is not distributed with it: `qtgmc` starts the one it finds on the machine.

## Libraries linked into the program

[clap](https://github.com/clap-rs/clap), [rayon](https://github.com/rayon-rs/rayon), with crossbeam and
either, [libm](https://github.com/rust-lang/compiler-builtins) and the Rust standard library, all under the
MIT licence: see [`THIRD-PARTY-LICENSES.txt`](THIRD-PARTY-LICENSES.txt).
