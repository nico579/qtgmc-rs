***English** | [Français](essais.md)*

# What we have tried in order to do better than QTGMC

This program gives the pictures of QTGMC, to the byte. While writing it, we also tried to do
better, and we did not succeed. Some fifteen ideas were programmed and measured, and the best
of them were watched. Several gave better numbers; none gave a picture that the eye clearly
preferred. So we took them out of the program: a setting that nobody has any reason to use is
paid for at every change, and gives nothing back.

This page keeps their story. A failure that is hushed up will be repeated by someone else; a
failure that is explained saves them the walk. And this one teaches something that Didée, the
author of the method, had understood long before us: to leave intact what the camera read, and
to show a picture that looks right, are not the same thing.

The technical words are those of the [guide](understanding.md), where they are explained one by
one.

## The judges

To whoever came along with a new idea, Didée answered, on
[15 July 2009](https://forum.doom9.org/archive/index.php/t-124676.html): "MAKE IT, and SHOW THE
PROOF." We still have to agree on what a proof is. To mark a deinterlacer, one must know the
picture it ought to have given, and that is precisely what an interlaced video does not tell.
So questions must be made up whose answers are known. We did it in three ways.

The first is a test card that does not move, made of strokes and stripes of one or two pixels
(`tools/mire.py`). The second is a set of scenes drawn at fifty pictures a second, then
interlaced as a camera would do it: a pan, a zoom, objects crossing one another, a hand-held
camera (`tools/scene.py`). The third comes from a capture of a VHS tape. From six passages,
only the top fields are kept; each of them becomes a small whole picture, and these pictures
are interlaced again, two by two. The grain, the outlines and the motion are those of a real
tape, and this time the answer is known.

The lines that were missing are then compared with what they ought to have been. The difference
is counted in **decibels**: one more means an error smaller by about a tenth; six more, an
error half as large.

There remains the last judge, the only one that decides: the eye. It is shown two videos of
twenty seconds whose names have been drawn by lot, and the key is opened only after its
verdict. This judge has its limits, and they must be told: a single viewer, a single tape,
passages chosen because faults show in them. Other eyes, on other pictures, might have judged
otherwise.

## The idea: not to touch the lines that were read

QTGMC retouches everything, even the lines that the camera did see. On the test card, a stroke
of one pixel loses a quarter of its contrast, and stripes of one pixel melt into a plain grey.
One says at once that there must be something better to do. Let us leave those lines in peace,
and fetch from the neighbouring fields only the missing ones, by following the motion. NNEDI3
will then guess only what nobody saw.

The idea has an air of obviousness; that did not make it new. Didée had programmed it himself:
it is [MCBob](http://avisynth.nl/index.php/MCBob), published in October 2006, a year and a half
before TempGaussMC and nearly four years before QTGMC. So we were taking a road that he had
travelled, then left, in the hope that twenty years of reading and faster machines would take
us further.

The first numbers bore us out. On the test card, the stroke recovered all its contrast, and the
stripes nearly all of theirs. On the six passages of the tape, the method beat QTGMC six times
out of six, by 1.12 decibels on average:

| Passage | 1 | 2 | 3 | 4 | 5 | 6 |
|---|---|---|---|---|---|---|
| QTGMC | 33.37 | 31.88 | 33.10 | 30.11 | 27.20 | 32.97 |
| Lines read by the camera, kept | 33.52 | 32.47 | 33.37 | 31.75 | 29.66 | 34.61 |

The eye did not see this progress. Nor did it see anything when we took the grain off the lines
we had kept. What it did see was teeth.

## Where the teeth come from

![The same vector, wrong by one pixel, gives teeth to whoever keeps the lines that were read, and a slight blur to whoever averages everything](img/en/dents.svg)

A vector is never quite right. Suppose that it is wrong by one pixel. QTGMC mixes the badly
placed lines with those that are well placed, and the edge becomes a little blurred; nobody
notices. If the lines that were read are kept, on the contrary, each false line is caught
between two exact ones. Right, wrong, right, wrong: that is a comb, and the eye finds it at
once. Here is the paradox of this method. The more faithful the lines we keep, the better they
give their neighbours away.

Didée had described it on
[8 November 2006](https://forum.doom9.org/archive/index.php/t-117025.html), about MCBob:
"sometimes there are these big jaggies, in cases where motion compensation happened to be
effectively off by one pixel vertically ... difficult to detect at all, because when
differenced from a dumb-bob, the difference looks just like a 'good' case". A year and a half
later, on [8 June 2008](https://forum.doom9.org/archive/index.php/t-133826.html), he drew the
lesson for TempGaussMC. Its strength, he wrote, "comes from the fact that changing the original
data is allowed": whoever refuses to touch the lines that were read must check every vector,
whoever allows it can do with much less checking. "Trying to make any improvements to the basic
methodology", he warned, "will only result in something that we already have, in shape of
MV/MC-Bob." We had to do it again to believe it.

## Against the teeth

One can first make the vectors less wrong. We stopped believing the vertical motion that is
measured between two fields that do not see the same lines; we smoothed the picture we search
in a little less; finally we took each vector again in the picture that was not smoothed, with
MRecalculate. Every time, the teeth drew back, and the error with them. Some always remained,
and the eye always found them.

One can next file them down. A guard held each rebuilt line between its two neighbours, except
where the picture before and the picture after agreed to go beyond them. Three quarters of the
teeth disappeared, and a little of the detail with them; when it was tried, it was QTGMC that
seemed the more detailed.

One can finally give each pixel the trust it deserves, as telephones do when they melt a burst
of photographs into a single one
([Wronski and colleagues, 2019](https://arxiv.org/abs/1905.03277)). The teeth drew back as
much, but five times as many decibels were lost. The reason is instructive. The telephone
starts from a real photograph, which the others only refine; when it doubts them, it keeps the
real one. We started from a guess by NNEDI3; when we doubted the measurement, we fell back on
the guess, which is worth less than a measurement a little out of place.

Didée had struggled in the same net. "In the effort of avoiding artefacts", he noted on 21
November 2006, "also quite some 'good' parts of the compensation get 'repaired'", and the
picture began to shimmer again in places where the plain compensation was "smooth as silk and
free of artefacts".

## Measuring the motion better

Since everything depends on the vectors, let us look for them otherwise.

**Phase correlation** compares two whole fields at a single stroke, through their frequencies,
and tells how far the one has slid over the other, to a twentieth of a pixel. Now the fields of
a tape do slide, sometimes by two pixels. On our drawn scenes, the measurement was nearly
perfect, and where the fields slid, three decibels were gained. On the tape, the teeth doubled
here, and were multiplied by eight there. The reason is that a real scene does not move in one
block: the measurement faithfully follows one of the things that move, and drags all the others
with it. Didée held this method to be "an over-hyped concept". It can show you "yes there IS an
solution", he wrote in October 2008, "but it doesn't GIVE you one"; to get it, one must go back
to the good old search by squares.

We then wanted to compare only lines that had been read. Ordinarily, one searches in pictures
every other line of which is guessed; so we took the true lines of one field alone, and looked
for them in the completed picture of the other. The result was not as good as that of MAnalyse,
the search of MVTools. In the grain of a tape, the square that looks most alike is not always
the right one. MAnalyse knows it, since it goes from place to place and distrusts a vector too
different from its neighbours; and this caution counts for more than the fineness of the
comparison.

Then we searched to a quarter of a pixel, instead of a half. The vectors predicted the missing
lines 3 to 6 % better. But the finer one goes, the more one falls into an old trap: two
neighbouring fields do not see the same lines, a small step astray mixes guessed lines with
true ones, the likeness increases, and one takes for a motion what is only a mixture. The
engineers of television knew this trap, and we tried two of their parries. One proved
capricious on real videos, useful here, harmful there
([Delogne and colleagues, 1994](https://doi.org/10.1109/83.334992)); the other gained 0.14
decibels and removed a good quarter of the teeth, for a third more computation
([Ciuhu and de Haan, 2005](https://doi.org/10.1117/12.584602)).

Finally we changed scales. Instead of adding up the differences between two squares, one can
transform them first, as video coders do: this is the **SATD**. QTGMC can use it (`DCT=5`), and
the first look is flattering, for the picture keeps more detail. But these scales give numbers
nearly twice as large, and the thresholds have not moved: the neighbouring pictures are
rejected more often, less is averaged, and the detail recovered is, in part, grain that is no
longer smoothed. With the thresholds brought to the same scale
(`ThSAD1=1000 ThSAD2=445 ThSCD1=540`, instead of 640, 256 and 300), nothing is left of it:
31.43 decibels against 31.44.

## Giving the picture back to QTGMC

One question remained. What the eye liked in QTGMC, was it its lines, or the care it takes in
finishing, in reviving and in calming? To find out, we gave it our picture in place of
NNEDI3's, which its `EdiExt` setting allows. For the only time in this story, the eye found the
picture sharper than that of QTGMC; but also, in places, more damaged. By reviving everything,
QTGMC revived the teeth, and doubled them. One last guard removed four fifths of them. There
was no fault left to see; nor was there any difference left.

Here are the seven verdicts, in the order in which they fell:

| Facing QTGMC | What the eye said of it |
|---|---|
| the lines that were read, kept | hardly distinguishable |
| the same, vectors taken again (two passages) | teeth, which QTGMC does not have |
| the same, with the guard | QTGMC more detailed, and without teeth |
| the same, finished by QTGMC | a little sharper, sometimes with more faults |
| the same, to a quarter of a pixel | QTGMC a little more precise |
| the same, with the last guard | no difference |

The last version kept a lead of 0.94 decibels that nobody saw, and took more than three times as
long as QTGMC. We stopped there.

## Why a decibel does not show

One might think the eye coarse. It is only attentive to something else. The decibel judges each
picture on its own, and adds up its errors. The eye watches a film, and what it bears least is
an error that changes. On a scene that does not move, QTGMC is more mistaken than we are; but
it is mistaken in the same way from one picture to the next, and an error that does not stir
passes for a feature of the scene. The faithful method is exact on one line and approximate on
the next; at each picture the roles are exchanged, and all its error begins to shimmer.

Others had noticed it before us. In February 2012, the video laboratory of Moscow State
University
[compared deinterlacers](https://compression.ru/video/deinterlacer/deint_comparison.pdf): MCBob
was ahead of QTGMC there in decibels, and yet it is QTGMC that people use. (Not always, it is
true: in [August 2010](https://forum.doom9.org/archive/index.php/t-124676.html), a regular of
doom9 was still getting the best results from MCBob on certain videos.) Didée himself, when he
added to TempGaussMC a mode that gives back the lines that were read, gained 4.8 decibels by it
and was amused, on 1 March 2010: it "makes a good figure when put into some random comparative
table", "even if the naked eye can not see much of a difference".

## And neural networks?

QTGMC dates from 2010, and the question comes by itself: have neural networks not overtaken it?
Let us first note that it contains one. NNEDI3, which guesses the missing lines, is a small
neural network, trained on pictures. So the difference is not that one guesses or does not
guess; it lies in what is done with the guess afterwards. QTGMC mixes it with what the
neighbouring fields saw, and bounds the whole by them.

What has been measured? The same laboratory in Moscow keeps a public
[ranking](https://videoprocessing.ai/benchmarks/deinterlacer.html). On thirty modern, sharp
sequences, interlaced for the occasion, the best networks are ahead of the ordinary methods by
about four decibels, which is a great deal. But QTGMC does not appear in it, and the
[rules of the game](https://videoprocessing.ai/benchmarks/deinterlacer-methodology.html) would
leave it out in its ordinary state, for they require that the lines that were read come out
intact. None of the six papers we read mentions it either. Two of them
([2020](https://arxiv.org/abs/2011.13675), [2021](https://arxiv.org/abs/2109.14151)) deal with
old videos, and had pictures of them marked by fifteen, then by twenty observers; but they
measure themselves only against other networks. The measurement we should need, a recent
network and QTGMC before the same old tape, nobody has published, to our knowledge.

What do people say, for want of a measurement? Those who have tried do not agree. On a VHS
tape, one of them found in January 2022 that QTGMC was still far ahead of Topaz's Dione models;
another, in July and
[in the same thread](https://forum.doom9.org/archive/index.php/t-183124.html), that these
models, once their hidden settings were modified, kept much more detail, even if some ten jumps
in a film had to be taken up again by hand. The author of Hybrid, after first trials of three
published networks, saw in them
[in June 2024](https://forum.selur.net/printthread.php?tid=3749) no real gain over QTGMC,
except small details on certain pictures; a regular of doom9 found one of them,
[in December 2024](https://forum.doom9.org/archive/index.php/t-185956.html), stable, but
smoothed as after a denoising.

So we shall not write that QTGMC is the best of all: nobody has shown it, nor the opposite. But
to stay true to an old tape, it is the one we choose today, and here is why. Nothing we tried
has beaten it to the eye. It stays between the bounds set by the present picture and its
neighbours; a large network completes from what it has seen elsewhere, and when it is mistaken,
nothing gives warning, for its mistakes are plausible. Finally, each of its steps can be read
and explained, and the result can be made again to the byte, without a graphics card, today as
in twenty years.

If you think otherwise, `tools/scene.py refield` makes the proof out of any interlaced video:
it keeps only the top fields, interlaces them again two by two, and saves the answer. We should
read the result with pleasure, whatever it may be.

## What proved useful

All this was not lost, but what proved useful is not what we were looking for. While looking
into why QTGMC hesitated, we saw that the grain of the tape made it take neighbouring pictures
for another scene, one time in five between fields that see the same lines. Two settings cure
it, `ThSCD1=300 ChromaMotion=False`, and the picture no longer goes from sharp to soft without
reason. We also saw that a safeguard of the original script no longer worked in the version
that we reproduce: the option `--scene-cuts` restores it. The
[notebook](pipeline-qtgmc.md#la-détection-de-changement-de-scène), in French, gives the
measurements of both.

The rest of the effort went into speed, and that is where it paid best. Didée wrote it on 30
December 2009: "I hardly see complaints that TGMC isn't good enough - but complaints that TGMC
is too slow, those I see quite often."

## What remains to be tried

Didée left two trails, and we have not followed them to the end.

The first would take a few lines. The picture in which the motion is searched is blurred on
purpose, so that the thresholds work; now this blur takes details away, and the search might
suffer from it. It would be better, he thought, to search in the picture that has been calmed
but is still sharp, then to measure the vectors found in the blurred picture. A quick trial had
disappointed him, without his knowing, on 1 March 2010, whether the fault lay with the idea,
with his script or with the tool. Our measurements accuse the idea instead: on the tape, the
vectors searched in the blurred picture nearly always predicted the truth better than those of
the sharp one. Blur takes away detail, but it also takes away grain, and it wipes out what sets
apart two fields that did not see the same lines.

The second concerns the tool itself, MVTools. Didée would have liked, on 15 July 2009, the
likeness of two squares to be weighed according to what they contain; two neighbouring vectors
to hold together all the better as their squares are alike; the forward motion and the backward
motion to be searched together, so as to keep those that agree. "No point in crying for
gasoline with higher and even higher octane index", he concluded. "A stronger engine is what is
needed."

As for the road we had taken, he had judged it as early as
[23 August 2010](https://forum.doom9.org/archive/index.php/t-124676.html). People were still
talking to him about MCBob. We leave him the last word: "I don't care anymore about this
dinosaur. MCBob contains some nice technical tidbits, but the concept as a whole is flawed."
