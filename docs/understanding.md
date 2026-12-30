***English** | [Français](comprendre.md)*

# Understanding qtgmc

This document is for someone who has never opened a book on image processing. It starts from
what one sees on the screen and goes down, step by step, to the bytes. Every technical word is
explained where it first appears, and again in the glossary at the end. You can stop after any
part: what you have read is already a whole, and what follows only makes it more precise. If
you only want to use the program, the [README](../README.md) is enough.

1. [The problem and the idea](#1-the-problem-and-the-idea)
2. [The chain, step by step](#2-the-chain-step-by-step)
3. [The notions we rely on](#3-the-notions-we-rely-on)
4. [Each step up close](#4-each-step-up-close)
5. [The settings](#5-the-settings)
6. [How the program is built](#6-how-the-program-is-built)
7. [Where to find each notion](#7-where-to-find-each-notion)
8. [Those to whom we owe all this](#8-those-to-whom-we-owe-all-this)
9. [Glossary](#9-glossary)

## 1. The problem and the idea

### A picture taken in two goes

Take an old tape and look at it frame by frame. Someone is crossing the room. Pause: the wall
in the background is sharp, but the person bristles with horizontal fringes, as if a comb had
been drawn across the picture.

![Combing: every other line shows the object at another moment](img/en/peigne.svg)

Where do these fringes come from? The camera did not take the picture all at once. It first
read every other line, the first, the third, the fifth; then, a fiftieth of a second later, the
others. Meanwhile the person moved on a little. The paused picture therefore holds two moments:
one line shows the person here, and the next a little further along. The wall has not moved;
its two halves agree, and nothing shows.

Each of these halves is called a **field**, and the process, **interlacing**. It was no
carelessness; it was a stroke of ingenuity. Around 1930, only a small number of lines could be
sent every second. Send twenty-five whole pictures, and the screen flickered; send fifty, and
you had to make do with half as many lines. Fritz Schröter, at Telefunken, then Randall
Ballard, at RCA, proposed to send every other line: fifty strokes of the brush a second and
yet, on whatever does not move, all the lines. The tube drew each field in its own time, and
the eye did the rest. Nobody saw any comb, for the good reason that nobody ever saw two fields
together.

Our screens light all their lines at once. They must therefore be given whole pictures, and the
lines that each field lacks must be made up. This is what is called **deinterlacing**.

### Two wrong answers

Two solutions come to mind at once. Both are bad, but their faults are so exactly opposite that
they point to the good one.

The first is to put the two fields together as they are. On the wall, the result is perfect,
since nothing moved there; on the person, it is the comb.

The second is to forget the other field, and to invent the missing lines from their neighbours
above and below. The comb disappears. But consider a very fine detail, the edge of a table,
that takes up a single line. That line belongs to one field and not to the other. The picture
made from the first therefore shows the edge of the table; the one drawn from the second has
never heard of it, and shows the wall instead. The edge of the table comes and goes,
twenty-five times a second.

![A stroke one line high flickers when each field is completed without looking at the other](img/en/scintillement.svg)

So the first method fails on what moves, and the second on what does not. One might say: let us
take this one here and that one there. Many deinterlacers do so, and the result then hangs
entirely on one decision, "is this moving?", which the slightest grain in the picture is enough
to upset. QTGMC asks another question.

### The idea of QTGMC

What do we know about a line that is missing at this moment? That the camera read it a fiftieth
of a second earlier, and will read it again a fiftieth of a second later. If the object has not
moved, we need only take it back. If it has moved, we still need only take it back, but from
where it was. The question is therefore not whether an object has moved; it is **where it
was**.

![The line missing here was seen a moment earlier, in another place](img/en/idee.svg)

To answer that question is to **estimate the motion**: for every small square of the picture,
look in the neighbouring picture for the square that resembles it most. To go and fetch that
square from its old place and lay it in the new one is to **compensate for the motion**. Once
the motion is compensated, everything happens as if nothing had moved, and the hard case is
brought back to the easy one.

It remains to use this help. One could copy the missing lines; the slightest mistake about the
motion would show. QTGMC is more careful. It starts from the second of the wrong answers, the
one that flickers, and averages each picture with its neighbours, once every thing has been put
back in its place. The edge of the table, present one time out of two, becomes a steady stroke
of middling strength. It no longer flickers. It is a little pale: it remains to give it back
its sharpness, without going beyond what the camera saw.

![Averaging in time turns a flicker into a steady stroke, which then has to be strengthened](img/en/moyenne.svg)

The whole method lies in these three verbs: **complete** each field, **average** along the
motion, **revive** what the average has paled. The rest is only precautions; but the
precautions are many, and we shall see that each one answers a fault that somebody, one day,
saw on a screen.

### What the letters say

The idea is Didée's, a regular of the doom9 forum. He published it there on 16 May 2008, for
someone whose stripes, once deinterlaced, stubbornly shimmered. He named his script
TempGaussMC, usually shortened to TGMC: *temporal*, *Gauss*, *motion compensated*. Four
letters, four ideas, each of which answers a difficulty the one before had left whole. We have
just met three of them without naming them; let us put them in their place.

![Time, motion, compensation, and the bell of Gauss](img/en/quatre-lettres.svg)

**T, time.** Whom shall we ask for the missing line? The pixels beside it show something else.
The pictures before and after show the same thing, at another moment; so it is to them that we
turn, and between them that the average will be made.

**M, motion.** But the same thing is not necessarily in the same place there, since it may have
moved in between. We have to know where it was, and we look for it, one small square after
another.

**C, compensation.** Knowing where a thing was is of no use unless we go and fetch it. So each
square is brought back to the place it holds now. "TGMC doesn't care for static sections",
Didée wrote. "It assumes everything is moving. (Or: everything is static, due to MVTools.)" And
so it never asks itself what is still; and as it does not guess, it runs no risk of guessing
wrong.

**G, Gauss.** Here are five pictures, now in agreement. It remains to mix them, and we come up
against a last question: how much should each one count? The present picture has six votes, its
two neighbours have four each, the next two a single one. Laid side by side, these shares draw
a **bell**, the one to which Carl Friedrich Gauss left his name. It is the least obvious of the
four letters. One might take it for a geometer's fancy, and suppose that equal shares would do
just as well; yet equal shares would leave the edge of the table flickering. We shall see
[where this bell comes from](#the-bell-of-gauss), then
[how it silences the flicker](#an-average-that-silences-the-flicker).

The name does not follow the order of the work, where the weighing comes last. Nor does it say
everything: of our three verbs, complete, average, revive, it keeps only the second. The heart
of the method lies there.

As for the Q, it stands for *quick*. In 2010 another regular, -Vit-, took up the script to make
it faster and easier to set, and it is under this name of QTGMC that it is known. These scripts
put together tools written by a dozen other people, who will be named at the end. The program
in this repository does their work again in one piece, and gives the same pictures, to the
byte.

## 2. The chain, step by step

Let us now look at the whole machine, from far enough away to see only its wheels. The numbers
given here are those of the ordinary setting, called *Slower*.

![The two lanes of the chain: one looks for the motion, the other makes the picture](img/en/chaine.svg)

It has two lanes. The upper one serves only to find the motion, and its pictures will never
leave the program; they can therefore be blurred and ill-treated, as long as the search gains
by it. The lower one makes the picture we shall see, and there every retouch has its price.
This separation is perhaps the most fruitful idea of the method, and Didée saw in it the key to
all the rest: **we are not obliged to search in the picture we shall show**.

**First, double the lines.** Each field is completed by a quick computation, from the lines
above and below. Out of twenty-five interlaced pictures we draw fifty whole ones, which
flicker. This operation is called the **bob**, after the little hop it gives the picture.

**Prepare a picture to search in.** To look for motion in pictures that flicker would be like
asking the way from someone who changes their mind every fiftieth of a second. The worst of it
is that we would get an answer. A detail that jumps from one line to the next seems to move;
the search would then follow the flicker, and the neighbouring pictures, brought back according
to it, would resemble ours down to its faults. Their average would no longer change anything.
So we begin by averaging five successive pictures, weighed by the bell, without troubling about
the motion, which we do not know yet: this is the T and the G, without the M or the C. The
flicker dies out, but everything that moves leaves a trail. A **repair** then looks at where
the average has changed the picture: if it is over a few lines at most, it was flicker, and the
change is kept; if it is over a taller region, it was motion, and the original picture is given
back. A slight blur finally softens the outlines, for a reason
[we shall see](#a-picture-made-for-searching).

**Look for the motion.** The picture is cut into squares sixteen pixels wide, which overlap by
half; for a tape, that makes nearly six thousand of them. We ask each one where it was in the
picture before, in the one after, and in the two pictures two steps away. The answer, so many
pixels to the right, so many down, is called a **vector**. This is one of the longest tasks in
the chain, and everything else rests on it.

**Make the picture again, with care.** We go back to the original field, and complete it a
second time, without haste. A small neural network, NNEDI3, guesses each missing pixel from the
ninety-six pixels around it. The picture gains clean outlines, without staircases. But it still
flickers, since it knows nothing of the other fields.

**Average along the motion.** Each square is then mixed with those the vectors point to in the
four neighbouring pictures. The current picture counts for six shares, its two neighbours for
four each, the next two for one: here the four letters are at work together. A square that was
not found properly, and does not look the way it should, counts for less, or not at all. The
flicker dies out, and the noise with it: it is never the same twice from one picture to the
next, so that the average cuts it in half.

**Revive.** The average has paled the fine details. So the picture is compared with a
deliberately blurred version of itself: what has vanished from the blurred version is precisely
the detail. One and a half times this difference is added to the picture.

**Hold the reins.** Sharpening left to itself makes bright and dark rims around things. Each
pixel is therefore held between two bounds: the smallest and the largest value that this same
point takes in NNEDI3's picture and in its two neighbours, brought back to their place by the
vectors. Sharpness is given back, never more of it than the camera saw.

**Calm it down one last time.** A second average along the motion, shorter and more suspicious,
carries off the remaining grain and whatever the sharpening may have woken; a second repair
makes sure that it has trailed nothing behind it. The picture is finished.

We see that every step forward has its safeguard. The average is useful, but it trails: we
repair. Sharpening is useful, but it overshoots: we bound it. Motion is useful, but it makes
mistakes: we weigh each square by its likeness. A method that had only the steps forward would
be simpler, and unbearable to watch.

## 3. The notions we rely on

There are few of them, and none is difficult. Whoever knows them already may go on to the
[next part](#4-each-step-up-close).

### A picture is a table of numbers

Come close enough to a screen to see nothing but small plain squares: these are the **pixels**.
To each one corresponds a number that tells how bright it is, from 0 for black to 255 for
white. The whole picture is nothing but this table. All that the program does, it does with
additions, multiplications and comparisons between these numbers; it has never "seen" a wall or
a face.

![A piece of a picture, and the numbers it is made of](img/en/pixels-nombres.svg)

Why stop at 255? Because a number from 0 to 255 fits in one **byte**, the smallest box a
machine ordinarily handles. A picture from a tape has about four hundred thousand pixels; there
are fifty pictures a second. One understands why we are fond of small boxes.

Yet they are sometimes too small. An evening sky darkens so slowly that it may have only a few of
these numbers to itself, and one sees steps in it. A byte is made of eight **bits**, eight digits
that are worth 0 or 1. With ten bits instead of eight, as good equipment gives, there are 1,024
degrees of brightness from black to white; with sixteen, 65,536. The steps are no longer to be seen,
and each pixel takes two bytes. The program treats these videos like the others, in more time, and
here we shall keep to the scale from 0 to 255.

### Brightness and colour, kept apart

Colour asks for two more numbers. One might think that red, green and blue are then stored;
television does otherwise. It puts brightness on one side, under the name of **luma**, and on
the other two numbers that tell how far the colour departs from grey, the **chroma**. The idea
is that of the French engineer Georges Valensi, in 1938: a black and white set would only have
to ignore the last two.

It had a consequence that he may not have foreseen. Our eye tells brightnesses apart finely,
and colours coarsely. So we can keep a single colour for two pixels, or for four, without
anybody noticing.

![One colour for one, two or four pixels](img/en/couleur.svg)

These arrangements have code names, 4:4:4, 4:2:2, 4:2:0. A digitised tape is usually 4:2:2. The
program treats the luma and each of the two chromas as three pictures, one after the other; in
what follows, we shall speak almost only of the first.

### The average, and what it does to noise

Replace each pixel by the average of itself and its neighbours: the picture becomes blurred.
Most often the neighbours are **weighed**: the pixel in the middle gets more votes, and those
further away get fewer. The number of votes of each one is called its **weight**.

![A blur is a weighted average](img/en/flou.svg)

An average has two effects, and all the difficulty of the trade comes from their being
inseparable. It spreads the details: that is the fault. It wipes out **noise**, that grain
which swarms in old pictures: that is the virtue. Noise is indeed a mistake that each pixel
makes on its own account, now too much, now too little; when we add, the mistakes thwart one
another, while the picture, which says the same thing everywhere, adds up. With the weights 1,
4, 6, 4, 1, those of QTGMC, about half of it is left.

There is, however, a way to keep the virtue without the fault: to average no longer between
neighbouring pixels, but between successive pictures. A pixel of the wall shows the same point
of the wall in every picture; the average does not spread it, it only cleans it. On one
condition: that nothing has moved, or that every thing has been put back in its place. Here the
T of TGMC returns by another road, and we understand why the M and the C keep it company.

### The bell of Gauss

Where do these weights come from, 1, 4, 6, 4, 1? From the simplest of averages, repeated. Mix
each picture with the next, in equal shares: 1 and 1. Do it again on the pictures obtained; the
middle one has been used twice, and the shares are 1, 2, 1. Once more, and we have 1, 3, 3, 1;
once more again, and here are 1, 4, 6, 4, 1. Each number is the sum of the two above it: this
is Pascal's triangle.

![Averages of two, repeated, gradually draw a bell](img/en/cloche.svg)

The more we repeat, the better the bars settle under one and the same curve, shaped like a
bell. Abraham de Moivre noticed it in 1733, while studying the game of heads or tails. Gauss
met it in 1809 by quite another road. He was computing the course of the heavenly bodies from
observations none of which was quite right, and wondered how the errors must be distributed for
the average of the measurements to be the best that can be made of them. He found the same
bell: many small errors, few large ones, as many on one side as on the other. It has kept his
name.

This is no chance encounter. An error of measurement is ordinarily the sum of a host of small
causes, each of which pushes one way or the other, as in heads or tails; and Laplace showed in
1810 that such sums end up drawing the bell. Each of these causes is a whim; their crowd is a
law. The grain of an old picture is roughly of this kind. One should not believe in it too
firmly, though, and Henri Poincaré made fun of it: "Everybody believes in it, however, M.
Lippmann told me one day, for the experimenters fancy that it is a theorem of mathematics, and
the mathematicians that it is an experimental fact."

What do we gain by weighing the pictures so? Two things. The first is common sense: a near
picture resembles ours more than a distant one does, and if the search for motion has gone
wrong somewhere, it is better that the mistake should have few votes. The second is peculiar to
our business, and it is the one that decided Didée; we shall find it
[in the next part](#an-average-that-silences-the-flicker).

### The smallest and the largest

Instead of the average of three neighbours, take the smallest of the three; then, in the
picture obtained, the largest of the three. One would expect to be back where we started. Let
us look:

![The minimum, then the maximum, wipe out what is narrow](img/en/minimum-maximum.svg)

The plateau has come back, but the peak has not. It was so narrow that the first pass had wiped
it out entirely; the second found nothing left to rebuild it from. Here, then, is an operation
that sorts things by their width, without caring about their strength, which no average can do.
Georges Matheron and Jean Serra made a whole theory of it at the École des Mines from 1964 on,
to study ores; it is called **mathematical morphology**. QTGMC uses it to tell a flicker, one
or two lines high, from a trail, which covers many more.

### Guessing between two numbers

A line is missing between two others. The simplest thing is to take their middle. But if the
lines climb faster and faster, the middle is too high; if they slow down, it is too low. We do
better by looking one line further on each side, and by drawing a smooth curve through the four
points.

![A smooth curve through four points gives the value in the middle](img/en/interpolation.svg)

This is what is called **interpolating**. The curve used here is that of Edwin Catmull and
Raphael Rom, from 1974, designed for drawing by computer. Notice the negative weights of the
outer lines: they are what gives the curve its swing. An ordinary average has none, and softens
the outlines.

## 4. Each step up close

Let us take up the chain again in order, this time with the numbers.

### Doubling the lines

The field has read every other line. Those we copy. For each of the others, we draw a curve
through its four known neighbours, as we have just seen. A few additions per pixel are enough.

Let us see what becomes of the edge of the table, that stroke one line high of which we spoke
at the beginning. In the field that read it, it is there with all its strength; say 100. In the
other, the four neighbours show nothing but wall, and the curve gives wall: 0. From one picture
to the next we read 100, 0, 100, 0, and so on.

### An average that silences the flicker

How do we put out an alternation? One thinks first of the simplest average, three pictures in
equal shares. Let us try it on the edge of the table. Around a picture where it is present, its
two neighbours do not have it: a third of it is left. Around a picture where it is missing, the
two neighbours have it: that makes two thirds. The edge still flickers, but out of step. We
wanted to put out the flicker; we have merely turned it over.

![In equal shares, the flicker is inverted; with the weights 1, 2, 1, it dies out](img/en/contretemps.svg)

The cure can be read on the figure. The picture in the middle must weigh as much as its two
neighbours together: 1, 2, 1. Those that saw the edge then have half of the votes, those that
did not see it have the other half, whichever picture we start from. We find 50, always 50. It
is by this example that Didée explained his G. He did not choose it for the beauty of the
curve, but because it is, he wrote, "the [only] mathematically correct weighting to cancel-out
the bob strobing": among three pictures, if before and after are treated alike, no other way of
weighing puts out the alternation.

QTGMC looks one step further: five pictures, and the weights 1, 4, 6, 4 and 1. The first, the
third and the fifth come from the same kind of field; together they have 1 + 6 + 1 = 8 votes.
The second and the fourth come from the other kind; they have 4 + 4 = 8 as well. The
alternation is not diminished, it is abolished.

It would be wrong to see an accident here. These weights were born of an average of two,
repeated; now, to mix one picture with the next is already to mix the two kinds of fields in
equal shares, and the alternation disappears at the first stroke. All the rows of the triangle
therefore have the same virtue. Why, then, not stop at two pictures? Because their average
would fall between two moments, and would suit neither. That the same numbers should draw the
bell and silence the flicker, -Vit- called a "convenient mathematical fate".

But so far we have only the T and the G. This average has not troubled about motion, and a
person walking leaves five pale silhouettes in it, one behind the other.

### Repairing

So we should keep the effect of the average on the edge of the table, and cancel it on the
person. How do we tell one from the other? Take the difference between the picture before the
average and the picture after it. On the edge of the table it is strong, but only one line
high. On the person it is strong too, and ten lines high, or twenty, or a hundred. It is the
height that sets them apart, and we happen to have an operation that sorts things by their
size.

![The narrow difference vanishes, the tall one comes back](img/en/reparation.svg)

The smallest of five neighbouring lines, then the largest of five: the narrow difference has
gone, the tall one is still there. Wherever some of it remains, the earlier picture is given
back. The rule fits in few words: **a change at most four lines high is a flicker that has been
cured; a taller change is damage**. It is sometimes wrong. At least its mistakes do not show
here, on a picture that will not be seen.

### Measuring likeness

To look for motion is to compare pieces of pictures. How do we decide that two squares are
alike? We lay one on the other, take the difference pixel by pixel, forget the signs, and add
up.

![Two squares, and the sum of their differences](img/en/ressemblance.svg)

This total is called the **SAD**, for *sum of absolute differences*. One could have squared the
differences, as physicists like to do; but a plain sum is faster, and processors even have an
instruction made for it.

This number will serve twice. It serves first to choose, among several squares, the one that
looks most like ours. It serves next to know whether this best one is any good, for the best
can be very bad: if the object we are looking for was hidden, there is nothing good to be
found.

### A picture made for searching

This second use hides a trap, and Didée saw it. A well-marked detail, a stroke, an outline,
gives a large SAD for a small thing: let the stroke slip by a quarter of a pixel, or let the
bob guess it badly, and the differences add up along its whole length. We should then refuse
the help of the neighbouring pictures all along the outlines, that is to say where the flicker
shows most. Being less severe everywhere would be no better, for we would let real mistakes
through.

Unable to make the judge more subtle, Didée puts the case differently: he keeps the severity,
and softens the picture instead. So the picture we search in is blurred, once more by a bell of
Gauss, spread this time between neighbouring pixels. The details lose their points, and their
differences become reasonable again. -Vit- had first written that this blur served to remove
the grain; Didée took him up on it, since the average of five pictures had already seen to
that. Too much blur, it is true, would wipe out the details by which one finds one's way; so
the blurred picture is given back a little of the other, in small doses.

Finally the brightnesses are stretched. A video ordinarily uses only the values from 16 to 235;
spread from 0 to 255, they show the differences better. This last gesture is neither Didée's
nor -Vit-'s: HolyWu added it when the script had to be transcribed. It has its drawback, for it
magnifies again the differences that the blur had just reduced
([the detail is elsewhere, in French](ecarts.md)).

### Searching from place to place

It remains to know where to look. Trying every displacement up to sixteen pixels, in every
direction, would make 1,089 trials per square; with nearly six thousand squares and four
neighbouring pictures, twenty-five million comparisons, for a single picture. So we go about it
like a walker looking for the bottom of a valley in the fog: feel the ground all around, take a
few steps on the side where it goes down, and begin again.

![The search starts from a good idea and walks towards the best](img/en/recherche.svg)

This walk by six points in a hexagon was proposed by Ce Zhu, Xiao Lin and Lap-Pui Chau in 2002.
It is fast, but it has the fault of all walkers in the fog: it may stop in a hollow that is not
the bottom. Three precautions guard it from that.

The first is to start well. Objects are generally larger than our squares, and a square seldom
moves quite otherwise than those around it. So we first try the motion of its neighbours, that
of the whole picture, and no motion at all; and we start from the best.

The second is to search first in a small picture.

![The same scene, halved and halved again](img/en/pyramide.svg)

Halve the picture, then again, then again. A displacement of forty pixels is now only five.
There, one can hardly get lost. The answer, doubled, serves as a starting point in the picture
above, which corrects it a little; and so on from floor to floor, up to the whole picture. A
tape takes six of them.

The third is to discourage fancies. On a plain wall, all the squares are worth the same, and
the grain is enough to make any of them win; the vectors would go off in every direction. So a
fine is added to the SAD, all the heavier as the proposed motion departs from that of the
neighbours. A square may stand apart, but it needs a good reason.

### Between two pixels

Nothing obliges an object to move by a whole number of pixels. So the picture is also computed
at the points in between, and the search ends among them.

![The value between two pixels, from the six around it](img/en/demi-pixel.svg)

It is the curve of the third part, with two more points. On the example, a crest two pixels
wide, we see what it brings: the average of the two pixels in the middle would say 90, and
would plane the crest down; the formula guesses that, between the two, it rises higher.

### NNEDI3, or guessing from experience

Let us return to the picture we shall show. Interpolation by a curve looks straight up and
straight down. On the slanting edge of a roof, it is mistaken: above the missing pixel it is
still sky, below it is already roof, and it answers with a colour that is neither. The edge
becomes a staircase. Anyone who draws would see at once where the line goes, from having also
looked to the left and to the right, and from having seen roofs.

NNEDI3 does roughly that. Kevin Stone, known as tritical, wrote it in 2010.

![Thirty-two opinions, each one weighed, give the pixel](img/en/reseau.svg)

The word **neuron** is ambitious for a very simple thing. It is a list of 96 coefficients. Each
pixel of the window is multiplied by its own, and everything is added up. The sum is large when
the window resembles the pattern drawn by the coefficients, and small when it does not. A
neuron is therefore a question put to the picture: "do we see here an edge that rises to the
right?" Each of the thirty-two asks two of them. By the first, it says whether the case
concerns it; by the second, what it proposes. The answer of the network is the average of the
proposals, each one weighed by the first answer of its author.

Who chose these coefficients? Nobody, and that is the most curious part. Pictures were taken of
which all the lines were known, every other one was hidden, the network was asked to find them
again, and its coefficients were corrected a little in the direction that made the error
smaller; then it was all done again, until there was nothing more to gain. This is called
**training**. Kevin Stone did it once and for all. The coefficients fill a file of thirteen and
a half megabytes, and the program has only to use them.

Two more precautions. Before the neurons are questioned, the window is brought to an agreed
brightness and contrast, which are restored afterwards: a roof remains a roof, in the shade as
in the sun. And the network is not questioned for every pixel. Another network, a tiny one,
goes before it and recognises the easy places, a wall, a sky, where an ordinary formula answers
just as well.

### Averaging along the motion

We have on one side a picture that is sharp but flickers, on the other a set of vectors. We go
and fetch in each neighbouring picture the square the vector points to, bring it here, and take
again the average we met earlier, with the same weights 1, 4, 6, 4 and 1.

![With the motion, three ghosts become one, and a sharp one](img/en/compensation.svg)

Everything lies in this change: we no longer average the same points of the screen, we average
the same points of the scene. The four letters are together at last.

We must nevertheless be wary. The vector may be wrong; the object may have turned, or hidden.
The SAD tells us so. Each neighbouring square is therefore given a weight that falls as its
difference grows.

![The weight of a square falls as its difference grows](img/en/confiance.svg)

This threshold of 640 is meant for a square of eight pixels by eight, that is sixty-four of
them. So it stands for ten levels of difference per pixel, on average, out of the 255 possible.
Beyond that, the neighbour has no say any more, and the picture makes do with itself. It may
flicker a little there; better that than a ghost.

It remains to join the squares together again. Two neighbouring squares that have not received
the same help do not have quite the same brightness, and the eye is merciless with chessboards.
So they are made to overlap by half, each one gently giving way to the other.

![The weights of two neighbouring squares, whose sum is always one](img/en/recouvrement.svg)

The same goes from top to bottom, so that each pixel belongs to four squares.

One last case. The film changes shot: nothing resembles anything any more, and it would be
absurd to average a living room with a garden. When more than a third of the squares have found
no decent likeness, the program concludes that there is a **scene change**, and does not look
beyond it.

There is, finally, a case where all this trouble is wasted. Let an object move down by exactly
one line from one field to the next. The new field reads the lines that the first had skipped;
but the object has shifted by as much, and it reads the same points on it. The neighbouring
pictures then lack exactly what we lack, and nothing can be borrowed from someone who is short
of the same thing as oneself. Didée called this the black hole of deinterlacing. All that is
left is to rely on NNEDI3, which guesses. No deinterlacer escapes it, for the gap is not in the
method; it is in the film.

### Reviving

The edge of the table now has the same strength in all the pictures, but it is half of its own:
50, where the truth is 100. Photographers know the remedy under the name of **unsharp mask**. A
blurred version of the picture is made and subtracted from the picture: what is left is
precisely what the blur had lost, the detail. It is then added to the picture, one and a half
times.

![The softened outline, revived, then bounded](img/en/raviver.svg)

The edge of the table thus climbs back from 50 to 79. Then whatever is too widespread is taken
out of the correction: if a whole region has grown brighter, that was not detail. It comes down
to 75.

### Bounding

Sharpening does not know when to stop. By strengthening the dark stroke, it has brightened the
wall that touches it: from 205, here it is at 228, a light rim that nobody ever filmed. Where
shall we set the limit? The camera saw this point in the present picture; it saw it, in another
place, in the one before and in the one after. We keep the smallest and the largest of these
three values, and forbid the pixel to go beyond them. For the wall, it was 205 every time; it
goes back to it, and the rim has disappeared. The limit is therefore not a constant that
somebody chose: it is the picture itself that sets it, point by point.

We see from this that the average was the road, and not the goal. The goal, in Didée's words,
is "to end up with pixel values that exist discretely in the current, previous or next
frame/field".

### Calming

A little grain is left, and the sharpening may have woken some. A second average along the
motion carries it off, shorter, over three pictures, and more suspicious: its threshold is 256,
or four levels per pixel. The shares are equal here, and this time without harm; the
alternation is already out, and all that remains is to clean. Then we repair a second time, as
we did above, by comparison with NNEDI3's picture. The edge of the table keeps three quarters
of its strength, and it keeps them in every picture. That is less than the truth; it is the
price of a stroke that no longer flickers.

### The heart of it, in seven lines

In January 2011, when -Vit-'s script had passed a thousand lines, Didée amused himself by
writing down what made the heart of it. It took him seven.

    i  = last
    b  = i.bob(.0,.5)
    t  = b.temporalsoften(1,255,255,25,2).merge(b,0.25)
    s1 = t.blur(1.4).blur(1.4).merge(t,0.25).msuper()
    s2 = b.msuper(levels=1)
    b.mdegrain1(s2,s1.manalyse(isb=true),s1.manalyse(isb=false)).merge(b,0.25)
    sharpen(.2,.8).repair(b,1)

You may know nothing of the language of AviSynth, and still recognise this whole chapter here.
The second line completes the fields: it is the `bob`. The third averages them in time;
`temporalsoften` gives equal shares to three pictures, `merge` adds a quarter of the middle
one, and that makes 1, 2, 1: here are the T and the G. The fourth softens that average, and it
is in the picture so prepared that `manalyse`, two lines below, looks for the motion, backwards
then forwards: here is the M. On the same line, `mdegrain1` takes the two neighbours along this
motion and mixes them with the original picture: here is the C, to which the same `merge` gives
back its weights. The last line revives, then bounds. Nothing is missing but the precautions;
it is true that they take up the thousand other lines.

## 5. The settings

QTGMC has eighty-nine settings. The number is frightening, and it should not be: nearly all of
them serve only those who have understood a fault and want to correct it. One ordinarily
touches three or four.

### Those one touches

**`Preset`** chooses all the others at one stroke. There are eleven of them, from *Placebo*,
the most scrupulous, to *Draft*, the most hurried. As we go down, the search for motion is cut
short, NNEDI3's network shrinks, the averages bear on fewer pictures. *Slower* is the ordinary
choice. *Draft* is more than ten times faster, and serves to check that a command is right
before launching it in earnest.

**`TFF`** tells which of the two fields was filmed first: `True` if it is the upper one (*top
field first*). The program cannot guess it, but the eye does not hesitate. If you got it wrong,
the fields go by out of order, and everything that moves trembles, going forward and back by
turns. So you try the other value.

**`Sharpness`** sets the strength of the sharpening. At 1, its ordinary value, what the average
has paled is given back. Didée had chosen the dose for still detail, which loses the most; on
what moves, it is sometimes a little strong, and one then goes down towards 0.5. At 0, nothing
is revived.

**`ThSCD1`** is the difference beyond which a square is held to have changed, and it is what
decides on scene changes. The noise of an old tape is sometimes enough to exceed it: the
program then believes it sees a new shot, and stops averaging. The picture starts to alternate
between sharp and soft. The threshold is then raised from 180 to 300.

### Noise, and waves

The average along the motion removes some noise. When that is not enough, `EZDenoise` removes
the noise before everything else. How it does so is worth a pause, for it resembles nothing we
have seen so far.

Joseph Fourier, while studying heat, maintained that every curve is a sum of regular waves,
some slow, others fast, each with its own strength. It took geometers some time to say to which
curves this applies; but a piece of a picture, which has only a finite number of pixels, obeys
the rule without exception. Now the picture and the noise do not obey it in the same way. The
picture is held almost entirely in a few waves, which are strong. Noise, which has no order,
spreads over all of them, and makes none of them very strong.

![A noisy signal, the waves it is made of, and what is left without the weakest](img/en/ondes.svg)

So we go from the piece of picture to its waves, take away from each one what the noise must
have given it, and return to the picture. The process bears the name of Norbert Wiener. As for
the passage itself, it would cost a great deal if it were done the way it is explained; we owe
it to a way of ordering the additions that Gauss, him again, had found in 1805, without
publishing it, and that James Cooley and John Tukey rediscovered in 1965. It is the **fast
Fourier transform**. It is at work today in our telephones, in medical imaging and in online
music, and hardly anybody knows its name.

`EZKeepGrain` does the opposite. It sets the grain aside before the averages and gives it back
at the end, for those who find that a picture without grain no longer looks like film.

### Following the outlines

NNEDI3 guesses from experience. Another program by Kevin Stone, EEDI3, reasons. Between the
line above and the line below, it looks for the pixels that answer each other along a slant,
and it interpolates along this correspondence.

![Straight from top to bottom, the outline becomes blurred; on the slant, it stays sharp](img/en/contour.svg)

So that the links do not get tangled, it chooses them all together, from one end of the line to
the other: a correspondence that disagrees with the one beside it is expensive, and it is the
total that is made as small as possible. It is used through `EdiMode=EEDI3`, or together with
NNEDI3 through `EdiMode=EEDI3+NNEDI3`. It is slower, and is worth it only if slanting outlines
are still a nuisance.

### Staying true to the lines that were read

The camera read every other line, and QTGMC averages them with the others. So they are no
longer quite those of the tape. Didée wanted it that way, and saw in it the strength of his
method: whoever refuses to touch these lines must be sure of every vector, whoever allows it
may be less learned. But one may regret it. `SourceMatch` brings them nearer. It compares the
result with the original fields, measures the error, adds it to the source with the opposite
sign, and begins again. So does an archer who, seeing the arrows land too far to the right,
aims a little to the left. `Lossless` goes further, and puts the original lines back just as
they were.

One would like to go further still: never to touch these lines, and to make up only the missing
ones. Didée had tried it before TempGaussMC, in a script called MCBob, then gave it up. We
tried it after him. The numbers get better, the picture does not, for one line badly placed
between two exact ones shows much more than a slight blur. That story, the story of our other
attempts, and what can be said about neural networks, are told separately, in
[What we have tried](trials.md).

### And if the video is not interlaced?

A video is called **progressive** when each of its pictures was taken all at once, all its
lines together, as in the cinema. There is nothing to deinterlace in it, and the wisest course
is to leave it alone: treated like an interlaced video, it would lose half of its lines in
every picture, and they would have to be invented again. So the program refuses to start when
the file does not declare itself interlaced and no `TFF` was given.

It does happen, though, that a progressive video shimmers, because it was badly deinterlaced
long ago, or reduced without care. QTGMC can calm it, and that is the role of `InputType`. At
1, it keeps all the lines; it only averages, revives and bounds, and the shimmer grows weaker.
It does not die out altogether, for there are no longer two kinds of fields whose errors thwart
one another. At 2, it is also wary of every other line, and asks NNEDI3 for it again wherever
the picture agrees badly with its neighbour; at 3, it does the same, being wary of the other
lines. In all three cases, the number of pictures does not change.

There remains a case that is not within its province. A film made for the cinema, once
broadcast on television, is sometimes stored askew: the first half of a picture travels there
with the second half of its neighbour. One sees combs in it, and yet nothing is lost; the
halves need only be married again. A deinterlacer would invent lines that we already have. This
is a job for another tool, ffmpeg's `fieldmatch` filter. And when you do not know what you have
before you, ffmpeg counts the pictures of each kind:

    ffmpeg -i film.avi -vf idet -an -f null -

### The others

`FPSDivisor=2` keeps only one picture out of two, for a film at twenty-five pictures a second;
`ShutterBlur` then adds a little blur along the motion, as a slower camera would have done. One
option belongs to this program alone: `--scene-cuts`, for edited videos. It keeps the average
of five pictures, the one that prepares the search, from mixing two shots. A shaky camera
deceives it, for a strong jolt looks like a cut.

## 6. How the program is built

So far we have spoken of what has to be computed. It remains to say how it is computed without
spending the night on it, and how we make sure that we are not mistaken.

### In the middle of a pipe

The program can neither read a digitised tape nor record a film. ffmpeg, begun by Fabrice
Bellard in 2000, does it very well. When we ask for `qtgmc tape.avi tape-50p.mp4`, our program
therefore starts two of them: one reads the video and sends the pictures, the other receives
them deinterlaced and records them. The three work at the same time, connected end to end, like
plumbing.

![ffmpeg reads, qtgmc deinterlaces, ffmpeg records](img/en/tube.svg)

These **pipes** were imagined by Doug McIlroy and written by Ken Thompson for Unix, in 1973.
Nothing flows in them but naked pictures: a few words of heading to tell the width, the height
and the rate, then the pixels, one after the other. This is the **y4m** format. The sound, which
has no business with us, takes another road: the second ffmpeg goes and fetches it itself in the
original video. And nothing prevents us from laying the pipes with our own hands, to put another
program in the place of one of the two.

As nothing is written on the way, there is no enormous file to store; but there is no going
back. So the program keeps in memory a window of pictures around the one it is computing, and
forgets the oldest as it moves on. A film two hours long asks no more memory of it than a film
of two minutes.

### Computing only what is asked for

One could run the whole film through the first step, then the whole film through the second.
The entire film would have to be kept each time. We do the opposite: we start from the end.

![The request goes up the chain, the picture comes down it](img/en/paresse.svg)

To give picture 7, the last step needs pictures 6, 7 and 8 of the step before; it asks for
them. That one in turn asks the one before it, and so the request climbs back to the source.
Each step keeps for a while what it has made, for it will be asked for it again: picture 8 will
need almost the same ones. Programmers call this **lazy** evaluation, and it is a compliment.
AviSynth, by Ben Rudiak-Gould, already worked in this way, and VapourSynth, by Fredrik Mellbin,
inherited it.

### Several workers

A processor of today holds several calculators, called **cores**. So several pictures are given
out at a time, one to each. When one of them needs a picture that another is busy computing, it
waits for it; that is better than making it again.

One would think that four workers go four times as fast as one. They go less fast than that,
and the reason is instructive. The pixels live in **memory**, which is far from the processor;
they make the journey there, then back, and the workers share a single road. An addition takes
less time than the trip of the number to be added.

That is why a good part of the care given to this program consists not in computing faster, but
in travelling less. One does in a single pass what used to take three. The picture is treated
in strips small enough to fit whole in the store that the processor keeps beside it, the
**cache**. A picture that nobody alters is shared, rather than copied for each one.

### Thirty-two pixels at a stroke

Processors can do the same operation on thirty-two bytes at once, provided that it is the same
for all.

![Thirty-two instructions, or a single one](img/en/vectoriel.svg)

These computations are called **vector** computations, not to be confused with motion vectors.
They suit pictures wonderfully, since the same thing is done everywhere. But they require us to
give up our "ifs": when one pixel wants an addition and its neighbour a subtraction, both must
be done for all, and then one chooses.

Not all processors have the same instructions. When it starts, the program looks at the machine
it is on, and takes the road that suits it. The same file thus works with a processor twenty
years old and with a new one; it is only slower with the former.

Recent Macs, like telephones, have a processor of another family, **ARM**, which does not speak
the language of Intel's. This is no obstacle. A program is written once, in a language made for
humans, then a machine translates it into the instructions of the processor: it is said to
**compile** it. So the same text is compiled for the one and for the other. Only the vector
computations are written separately for each, for their instructions do not correspond one to
one; it is a small matter, and the pictures are the same to the byte. The story of that work is
in [`arm.md`](arm.md), in French.

### The graphics card

Nearly every computer holds a second calculator, the **graphics chip**, designed to draw games. It is
nothing like the first. The processor is a small group of craftsmen, who can be given work in which
every gesture depends on the one before. The graphics chip is a crowd: hundreds of slow workers, all
making the same gesture at the same moment. Give them a hundred thousand pixels that owe each other
nothing, and the crowd wins. Ask them to follow a path in which every step depends on the last, and
nearly all of them will stand waiting.

Our chain holds both kinds of work. NNEDI3 guesses each pixel by itself, asking nothing of the others:
that is a matter for the crowd. The search from place to place goes from one square to the next, and
each starts from what the last one found: that is one for the craftsman. With the setting
`opencl=True`, the program shares the work in just that way, and the two go on at the same time. It
does so for videos of eight bits only; with the others, the craftsman keeps everything.
[OpenCL](https://www.khronos.org/opencl/) is the language that all these chips have in common; Apple
proposed it in 2008.

It remains to be seen whether the crowd rounds as the craftsman does, and the next section will tell
why it matters. It has been made to. And as a promise is not a proof, the program puts it through an
examination before trusting it with the film: let it be wrong by a single pixel, and the processor
keeps all the work to itself. The rest of the story is in
[`carte-graphique.md`](carte-graphique.md), in French.

### The same result, to the byte

This program promises to give the same pictures as the original scripts. Not similar pictures:
the same numbers, in every box of every picture. It is a promise harder to keep than it seems.

A computer keeps only the first digits of a number with decimals, and it rounds after each
operation. Suppose that it keeps only three of them, and has to add 1.00, then 0.004, then
0.004 again. The first sum makes 1.004, which it rounds to 1.00; the second likewise; it
answers 1.00. Begin instead with the two small ones: 0.008, then 1.008, which it rounds to
1.01. The same numbers, added in another order, do not make the same sum.

The difference is minute. But let it push one pixel from 100 to 101, and a square prefers
another, the vector changes, and a whole piece of the picture differs. So the operations of the
original programs had to be done again in the same order, with the same roundings, and
sometimes with the same blunders. It even happens that the processor itself answers with an
approximation that belongs to its maker; on another machine, the program works out by
calculation what the first one would have answered.

### How do we know that it is right?

We do not know it by reasoning, we check it. The same videos are given to the original scripts
and to this program, in more than four hundred trials that vary the settings, and the files are
compared byte by byte. A single difference, and the trial has failed.

The trials must also be good ones. A judge who acquits everybody is never wrong about the
innocent. So thirty mistakes were put into the program on purpose, one after another, to make
sure that each of them was seen. And as we do not have the computers of twenty years ago at
hand, we have them imitated by a program of Intel's, which stops at the first instruction they
would not have understood.

There remain the questions that nobody thought of asking. All the trials were made on a video
688 pixels wide. Now the program was mistaken about a few squares, at the right edge of videos
718 pixels wide; nobody had seen it, since nobody had thought of it. So the trials are also
entrusted to chance. A little program draws lots for a video and for settings, good or bad,
gives them to both, and compares. Chance has no preconceived ideas: in a few minutes it found
half a dozen faults that the chosen trials had all missed. They were corrected, and it finds no
more in several thousand trials. What the program cannot do, and what it does differently on
purpose, is written in [`ecarts.md`](ecarts.md), in French.

Lastly, everyone had to be able to make sure of it at home, without installing the original
scripts. So the repository knows how to draw four little films, always the same, and keeps the
fingerprint of the pictures they must give in fifty ways: eight characters computed from all
their bytes, which change altogether if a single pixel differs. One command is enough,
`cargo test`, and GitHub runs it again on five kinds of machines at every change of the program.

## 7. Where to find each notion

Whoever wants to read the program should begin with `chain`, in `src/qtgmc.rs`: it is the chain
of the second part, in order, one step after another. Each step has its own file in the folder
`src/qtgmc`, which tells what it does and why. The computations themselves, which one will open
only out of curiosity, are in the other files. The comments of the program are in French.

| What it is | In the code | The setting that deals with it |
|---|---|---|
| Doubling the lines | `rough` in `src/qtgmc/interpolate.rs`, then `src/fmtc/bob.rs` | |
| The averages 1, 4, 6, 4, 1: the T and the G | `binomial` in `src/qtgmc/smooth.rs`; `binomial0` and `binomial1` in `src/fused.rs` | `TR0`, `TR1` |
| The repair | `mend` in `src/qtgmc/smooth.rs`; `src/vs/kobsf.rs` | `Rep0`, `Rep1`, `Rep2` |
| The picture made for searching | `search_clip` in `src/qtgmc/motion.rs` | `SrchClipPP` |
| The likeness of two squares | `src/mvtools/sad.rs` | `DCT` |
| The search for motion: the M | `src/mvtools/analyse.rs`, `src/mvtools/search.rs` and the folder `search` | `Search`, `BlockSize`, `Overlap`, `ChromaMotion` |
| The pyramid, the half pixels | `src/mvtools/pyramid.rs`, `src/mvtools/subpel.rs` | `SubPel`, `SubPelInterp` |
| Making the picture again with care | `interpolate` in `src/qtgmc/interpolate.rs` | `EdiMode`, `ChromaEdi` |
| NNEDI3 | `src/nnedi3.rs`, then `screen.rs` and `predict.rs` in its folder | `NNSize`, `NNeurons`, `EdiQual` |
| EEDI3 | `src/eedi3.rs`, then `path.rs` and `check.rs` in its folder | `EdiMaxD` |
| The average along the motion: the C | `src/mvtools/degrain.rs`, `src/mvtools/overlap.rs`, `src/mvtools/strips.rs` | `TR1`, `TR2`, `ThSAD1`, `ThSAD2` |
| Scene changes | `usable` in `src/mvtools/vectors.rs` | `ThSCD1`, `ThSCD2` |
| Reviving | `revive` in `src/qtgmc/sharpen.rs`; `resharp` in `src/fused.rs` | `Sharpness`, `SMode`, `Sbb` |
| Bounding | `Limit` in `src/qtgmc/sharpen.rs`; `temporal_clamp` in `src/fused.rs` | `SLMode`, `SLRad`, `SOvs` |
| Measuring the noise, removing it, giving some back | `src/qtgmc/noise.rs` | `NoiseProcess`, `EZDenoise`, `NoiseRestore` |
| Taking the noise out of the waves | `src/fft3dfilter.rs`, then `blocks.rs` and `wiener.rs` in its folder; `src/dfttest.rs` | `Denoiser`, `Sigma` |
| Fourier's waves | `src/fftw.rs`, then `dft.rs` and `dct.rs` in its folder | |
| Progressive videos | `keep_progressive` in `src/qtgmc/interpolate.rs` | `InputType`, `ProgSADMask` |
| Coming nearer to the original fields | `src/qtgmc/source_match.rs` | `SourceMatch`, `Lossless` |
| What the settings are worth when they are not given | the tables of `src/qtgmc/settings.rs` | `Preset` |
| Each setting, in one sentence | `src/qtgmc/params.rs` | all |
| Computing only what is asked for | `src/clip.rs`, then `node.rs` and `render.rs` in its folder | |
| The pipes and their window | `src/ffmpeg.rs`, `src/stream.rs`, `src/y4m.rs` | |
| Thirty-two pixels at a stroke | `src/simd.rs`, the files `avx2.rs`, `lanes.rs`, `x86.rs` and `neon.rs` | |
| The graphics card | `src/nnedi3/gpu.rs` and `src/nnedi3/kernels.cl`, then `src/opencl.rs` | `opencl`, `device` |

The detail of each operation, with the measurements and the failed attempts, is written in
French: the chain in [`pipeline-qtgmc.md`](pipeline-qtgmc.md), the arithmetic of NNEDI3 in
[`znedi3-port.md`](znedi3-port.md), that of EEDI3 in [`eedi3-port.md`](eedi3-port.md), and what
had to be discovered about the two denoisers in [`debruiteurs.md`](debruiteurs.md).

## 8. Those to whom we owe all this

Hardly anything was born here. This program rewrites the work of people who gave it away, often
under a mere pseudonym.

**The method** is Didée's, in TempGaussMC, published on doom9 on 16 May 2008, after a first
manner, MCBob, in October 2006. -Vit- drew QTGMC from it, published in the same place on 5
August 2010. HolyWu carried it over to Python for VapourSynth, in havsfunc, which is the model
followed here.

**The search for motion** comes from MVTools, begun by Manao, led for a long time by A. G.
Balakhnin, known as Fizick, enriched by the authors of SVP, and brought to VapourSynth by
dubhater. The walk in a hexagon is by Zhu, Lin and Chau. Part of its speed, in this program,
owes its ideas to x264, begun by Laurent Aimar and led by Loren Merritt.

**The interpolations** are by Kevin Stone, known as tritical: NNEDI3, EEDI3, and also dfttest,
one of the two denoisers. znedi3, by sekrit-twc, is the fast version of the first, whose
arithmetic is followed here. The other denoiser, FFT3DFilter, is by Fizick, taken up by Yusuke
Nakamura and Fredrik Mellbin. Both rest on FFTW, by Matteo Frigo and Steven Johnson.

**The small tools**, which are always forgotten: RemoveGrain and Repair come from Rainer
Wittmann, known as Kassandro, and the version followed here is by Laurent de Soras, like
fmtconv; zimg is by sekrit-twc. Laurent de Soras also had a hand in EEDI3.

**The workshops** where all this is put together: AviSynth, by Ben Rudiak-Gould and his
successors, and VapourSynth, by Fredrik Mellbin.

And further back: Fritz Schröter and Randall Ballard for interlacing, Georges Valensi for luma
and chroma, Abraham de Moivre, Gauss and Laplace for the bell, Georges Matheron and Jean Serra
for morphology, Edwin Catmull and Raphael Rom for the curve, Joseph Fourier, Gauss again, James
Cooley and John Tukey for the waves, Norbert Wiener for the way to take the noise out of them,
David Elliott for one of the functions of NNEDI3, Doug McIlroy and Ken Thompson for the pipes,
Fabrice Bellard and those who followed him for ffmpeg.

The licences of all these programs are recalled in the [credits](../CREDITS.md). The authors
are those named by the programs themselves; the other names and the dates can be checked here:

- interlacing, in [Definition Magazine](https://definitionmagazine.com/?p=874);
- luma and chroma, in Wikipedia's article on
  [Georges Valensi](https://en.wikipedia.org/wiki/Georges_Valensi);
- the bell, in Wikipedia's article on the
  [normal distribution](https://en.wikipedia.org/wiki/Normal_distribution#History); and
  Lippmann's remark, in Poincaré's *Calcul des probabilités* (1912, page 171), quoted by
  [Wikiquote](https://en.wikiquote.org/wiki/Henri_Poincar%C3%A9);
- morphology, told by
  [Matheron and Serra](https://people.cmm.minesparis.psl.eu/users/serra/pdf/birth_of_mm.pdf);
- the [Catmull-Rom](https://mathworld.wolfram.com/Catmull-RomSpline.html) curve, in MathWorld;
- the hexagon search, in the
  [dblp bibliography](https://dblp.dagstuhl.de/rec/journals/tcsv/ZhuLC02.html);
- the [fast Fourier transform](https://en.wikipedia.org/wiki/Fast_Fourier_transform), in
  Wikipedia;
- [David Elliott](https://drum.lib.umd.edu/items/edc27f35-f07d-484a-806b-95424def5b85)'s
  function, a report of the University of Maryland, 1993;
- pipes, in
  [the history of Unix](https://cseweb.ucsd.edu/~ricko/CSE80/Evolution_Unix_hist.html);
- [ffmpeg](https://en.wikipedia.org/wiki/FFmpeg#Project_history), in Wikipedia;
- what Didée said about his method, in
  [the doom9 thread where it was born](https://forum.doom9.org/archive/index.php/t-133826.html),
  in 2008: why a separate picture to search in, why soften it, the black hole, the goal of the
  bounding;
- the first announcement of QTGMC, and what Didée answered, in
  [a second thread](https://forum.doom9.org/archive/index.php/t-156028.html): the weights and
  the blur, on 3 November 2010, the dose of sharpening, on the 14th, the seven lines, on 25
  January 2011;
- the Q, which orchid found spelled out in -Vit-'s first announcement, in
  [a third one](https://forum.doom9.org/archive/index.php/t-187077.html), on 25 August 2026.

## 9. Glossary

- **ARM**: the family of processors of recent Macs and of telephones, which has its own
  language.
- **Bit**: a digit that is worth 0 or 1. Eight bits make a byte.
- **Bob**: doubling the lines of each field to make a whole picture of it. One goes from
  twenty-five pictures a second to fifty.
- **Byte**: a box of memory, holding a number from 0 to 255.
- **Cache**: the small store of memory that the processor keeps beside it.
- **Chroma**: the two numbers that tell the colour of a pixel, without its brightness.
- **Combing**: the horizontal fringes one sees when two fields taken at different moments are
  put together.
- **Compensate for the motion**: go and fetch a piece of a picture from its old place and lay
  it in the new one.
- **Compile**: translate a program, written for humans, into the instructions of a processor.
- **Deinterlace**: give a whole picture for each field.
- **Field**: half of a picture, every other line, read at one moment.
- **Filter**: any operation that takes a picture and gives another.
- **Gauss, bell of**: the curve that is high in the middle and low at both ends, by which QTGMC
  weighs the pictures it mixes. It is also the curve of errors of measurement.
- **Graphics chip**: the second calculator of a computer, a crowd of small processors that all make
  the same gesture. When it has a memory of its own, one rather speaks of a card.
- **Interlacing**: the custom of reading and displaying every other line.
- **Interpolate**: guess a value between two known values.
- **Luma**: the number that tells how bright a pixel is.
- **Neural network**: a set of questions put to a piece of a picture, whose coefficients were
  adjusted on examples.
- **Noise**, grain: the mistake that each pixel makes on its own account, different from one
  picture to the next.
- **Pipe**: the link by which a program sends what it produces to another.
- **Pixel**: a small plain square of the picture.
- **Progressive**: said of a video each picture of which was taken all at once.
- **SAD**: the sum of the differences between two squares, without their sign. When it is
  small, the squares are alike.
- **Scene change**: the moment when the film goes from one shot to another, and when the
  neighbouring pictures are of no help any more.
- **Sharpen**, revive: strengthen the fine details.
- **Shimmer**: the usual name, on the forums, for the flicker of fine details from one picture
  to the next.
- **TGMC**: *temporal*, *Gauss*, *motion compensated*, Didée's method: an average in time,
  weighed by a bell, once the motion has been compensated. The Q added by -Vit- is that of
  *quick*.
- **Threshold**: the value beyond which one behaves differently.
- **Vector**: the displacement of a square, so many pixels to the right, so many down.
- **Vector computation**: one made on several numbers at once.
- **Weight**: the number of votes given to each one in an average.
- **y4m**: a video format without compression, made to go from one program to another.
