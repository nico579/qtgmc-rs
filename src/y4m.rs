//! Le format YUV4MPEG2, dit y4m : des images brutes, que ffmpeg sait écrire et lire par un tube.
//!
//! Une ligne de texte dit d'abord la taille des images, leur cadence et la forme de leur chroma. Vient
//! ensuite, pour chaque image, le mot FRAME sur une ligne, puis ses pixels, un plan après l'autre. On
//! ne connaît ici que les pixels de 8 bits, comme la référence.
//!
//! `Reader` lit un flux du début à la fin ; `open`, un fichier dans l'ordre qu'on veut.

mod file;

pub use file::{is_y4m, open};

use crate::clip::Format;
use crate::plane::Frame;
use std::io::{self, BufRead, ErrorKind, Read, Write};
use std::str::FromStr;

/// Le premier mot d'une vidéo y4m.
const MAGIC: &str = "YUV4MPEG2";

/// La première ligne.
#[derive(Clone, Debug)]
pub struct Header {
    pub format: Format,
    pub fps: (u64, u64),
    /// L'ordre des trames : « t » si celle du haut vient d'abord, « b » si c'est celle du bas, « p » pour
    /// des images progressives, « m » ou « ? » si l'on n'en sait rien.
    pub interlace: char,
    /// La chroma, comme elle est écrite : « 420jpeg », « 422 », « mono »...
    pub colorspace: String,
    /// Les autres mots, tels quels : la forme des pixels (A), les remarques (X).
    pub extra: Vec<String>,
}

fn bad(what: impl Into<String>) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, what.into())
}

impl Header {
    /// Un mot par renseignement, que sa première lettre désigne.
    pub fn parse(line: &str) -> io::Result<Header> {
        let mut words = line.split_ascii_whitespace();
        if words.next() != Some(MAGIC) {
            return Err(bad("not a YUV4MPEG2 stream"));
        }
        let mut header = Header {
            format: Format { w: 0, h: 0, ssx: 1, ssy: 1, planes: 3 },
            fps: (25, 1),
            interlace: '?',
            colorspace: "420jpeg".into(),
            extra: vec![],
        };
        for word in words {
            let mut value = word.chars();
            let (key, value) = (value.next(), value.as_str());
            match key {
                Some('W') => header.format.w = number(word, value)?,
                Some('H') => header.format.h = number(word, value)?,
                Some('F') => {
                    let (num, den) = value.split_once(':').ok_or_else(|| bad(format!("{word}: invalid frame rate")))?;
                    header.fps = (number(word, num)?, number(word, den)?);
                }
                Some('I') => header.interlace = value.chars().next().unwrap_or('?'),
                Some('C') => header.colorspace = value.into(),
                _ => header.extra.push(word.into()),
            }
        }
        header.format = with_chroma(header.format, &header.colorspace)?;
        Ok(header)
    }

    pub fn to_line(&self) -> String {
        let (Format { w, h, .. }, (num, den)) = (self.format, self.fps);
        let mut line = format!("{MAGIC} W{w} H{h} F{num}:{den} I{} C{}", self.interlace, self.colorspace);
        for word in &self.extra {
            line += " ";
            line += word;
        }
        line + "\n"
    }
}

fn number<T: FromStr>(word: &str, value: &str) -> io::Result<T> {
    value.parse().map_err(|_| bad(format!("{word}: invalid number")))
}

/// Complète le format par ce que dit le nom de la chroma, et le contrôle.
fn with_chroma(format: Format, name: &str) -> io::Result<Format> {
    let Format { w, h, .. } = format;
    if w == 0 || h < 4 {
        return Err(bad("frame size missing or too small"));
    }
    if name == "411" {
        let advice = "add -pix_fmt yuv422p to the ffmpeg that feeds the pipe";
        return Err(bad(format!("the 4:1:1 chroma of NTSC DV is not supported: {advice}")));
    }
    // Le début du nom, celui que ffmpeg donne au même format, et ce qu'il veut dire.
    let known = [
        ("420", "yuv420p", (1, 1, 3)),
        ("422", "yuv422p", (1, 0, 3)),
        ("444", "yuv444p", (0, 0, 3)),
        ("mono", "gray", (0, 0, 1)),
    ];
    let unknown = || bad(format!("unsupported chroma format: C{name}"));
    let (rest, in_ffmpeg, (ssx, ssy, planes)) = known
        .into_iter()
        .find_map(|(start, in_ffmpeg, chroma)| Some((name.strip_prefix(start)?, in_ffmpeg, chroma)))
        .ok_or_else(unknown)?;
    // La suite dit où tombent les pixels de chroma (420jpeg, 420mpeg2, 420paldv). Un autre nombre serait
    // celui des bits (420p10, mono16).
    if !matches!(rest, "" | "jpeg" | "mpeg2" | "paldv") {
        let deep = rest.contains(|c: char| c.is_ascii_digit());
        let advice = format!("add --vf format={in_ffmpeg}, or -pix_fmt {in_ffmpeg} to the ffmpeg that feeds the pipe");
        return Err(if deep { bad(format!("only 8-bit video is supported (C{name}): {advice}")) } else { unknown() });
    }
    let (xr, yr) = (1 << ssx, 1 << ssy);
    if !w.is_multiple_of(xr) || !h.is_multiple_of(yr) {
        return Err(bad(format!(
            "{w}x{h} in C{name}: chroma would not have a whole number of pixels; crop to a multiple of {xr}x{yr}"
        )));
    }
    Ok(Format { w, h, ssx, ssy, planes })
}

/// L'en-tête, première ligne de la vidéo. On donne souvent au programme, pour commencer, un fichier d'un
/// autre format : autant dire alors comment le lire. Autre piège, le tube de Windows PowerShell 5, qui
/// prend tout pour du texte et en récrit les fins de ligne : un retour chariot dans l'en-tête le trahit.
fn read_header(input: &mut impl BufRead) -> io::Result<Header> {
    let mut line = Vec::new();
    if input.read_until(b'\n', &mut line)? == 0 {
        return Err(bad("empty: no y4m header"));
    }
    let line = str::from_utf8(&line).ok().filter(|line| line.starts_with(MAGIC));
    let foreign = || bad("not a y4m video; if ffmpeg can read it, name the file instead: qtgmc VIDEO OUTPUT");
    let line = line.ok_or_else(foreign)?;
    if line.ends_with("\r\n") {
        return Err(bad("the pipe altered the video, as in Windows PowerShell 5: \
                        run the command in the Command Prompt (cmd) or in PowerShell 7.4 or later"));
    }
    Header::parse(line)
}

/// La ligne qui annonce une image ; faux au bout du flux.
fn read_marker(input: &mut impl BufRead) -> io::Result<bool> {
    let mut line = Vec::new();
    match input.read_until(b'\n', &mut line)? {
        0 => Ok(false),
        _ if line.starts_with(b"FRAME") => Ok(true),
        _ => Err(bad("FRAME marker expected")),
    }
}

fn read_planes(input: &mut impl Read, format: &Format) -> io::Result<Frame> {
    let mut frame = format.blank(0);
    for plane in &mut frame.planes {
        input.read_exact(plane.data_mut()).map_err(|e| match e.kind() {
            ErrorKind::UnexpectedEof => io::Error::new(e.kind(), "the stream stops in the middle of a frame"),
            _ => e,
        })?;
    }
    Ok(frame)
}

/// Lit un flux, une image après l'autre.
pub struct Reader<R> {
    input: R,
    pub header: Header,
}

impl<R: BufRead> Reader<R> {
    pub fn new(mut input: R) -> io::Result<Self> {
        let header = read_header(&mut input)?;
        Ok(Reader { input, header })
    }

    /// L'image suivante ; rien au bout du flux.
    pub fn read_frame(&mut self) -> io::Result<Option<Frame>> {
        if !read_marker(&mut self.input)? {
            return Ok(None);
        }
        read_planes(&mut self.input, &self.header.format).map(Some)
    }
}

/// Écrit un flux, une image après l'autre.
pub struct Writer<W> {
    output: W,
}

impl<W: Write> Writer<W> {
    pub fn new(mut output: W, header: &Header) -> io::Result<Self> {
        output.write_all(header.to_line().as_bytes())?;
        Ok(Writer { output })
    }

    pub fn write_frame(&mut self, frame: &Frame) -> io::Result<()> {
        self.output.write_all(b"FRAME\n")?;
        frame.planes.iter().try_for_each(|plane| self.output.write_all(&plane.data))
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plane::Plane;

    #[test]
    fn frames_come_back_as_written() {
        let line = "YUV4MPEG2 W8 H6 F30000:1001 It C422 A1:1 XYSCSS=422\n";
        let header = Header::parse(line).unwrap();
        assert_eq!(header.format, Format { w: 8, h: 6, ssx: 1, ssy: 0, planes: 3 });
        assert_eq!((header.fps, header.interlace), ((30000, 1001), 't'));
        assert_eq!(header.to_line(), line);
        let slope = |i| {
            let (w, h) = header.format.plane_dims(i);
            Plane::from_rows(w, h, |y, row| {
                row.iter_mut().enumerate().for_each(|(x, v)| *v = (x * 20 + y + i) as u8);
            })
        };
        let frame = Frame { planes: (0..3).map(slope).collect() };
        let mut stream = Vec::new();
        Writer::new(&mut stream, &header).unwrap().write_frame(&frame).unwrap();
        let mut reader = Reader::new(&stream[..]).unwrap();
        assert_eq!(reader.read_frame().unwrap(), Some(frame));
        assert_eq!(reader.read_frame().unwrap(), None);
        // Un flux coupé au milieu d'une image.
        let mut reader = Reader::new(&stream[..stream.len() - 1]).unwrap();
        assert_eq!(reader.read_frame().unwrap_err().kind(), ErrorKind::UnexpectedEof);
    }

    #[test]
    fn only_whole_chroma_and_8_bits_are_accepted() {
        let accepted = |rest: &str| Header::parse(&format!("YUV4MPEG2 {rest}")).is_ok();
        for good in ["420", "420jpeg", "420mpeg2", "420paldv", "422", "444", "mono"] {
            assert!(accepted(&format!("W8 H6 C{good}")), "C{good}");
        }
        for bad in ["420p10", "mono16", "444alpha", "411", "420é"] {
            assert!(!accepted(&format!("W8 H6 C{bad}")), "C{bad}");
        }
        let sizes = [("W7 H6 C420", false), ("W8 H7 C420", false), ("W7 H6 C422", false), ("W8 H7 C422", true)];
        for (size, whole) in sizes.into_iter().chain([("W7 H7 C444", true), ("W7 H7 Cmono", true)]) {
            assert_eq!(accepted(size), whole, "{size}");
        }
        for bad in ["", "W8", "W8 H2", "W8 Hx", "W8 H6 F25"] {
            assert!(!accepted(bad), "« {bad} »");
        }
        assert!(Header::parse("RIFF W8 H6").is_err());
    }

    /// Les étourderies les plus probables : l'erreur dit quoi faire.
    #[test]
    fn errors_say_what_to_do() {
        let advice = |stream: &[u8], word: &str| {
            let error = Reader::new(stream).map(drop).unwrap_err().to_string();
            assert!(error.contains(word), "{error}");
        };
        advice(b"RIFF\xf0\xffAVI \nLIST", "qtgmc VIDEO"); // un AVI : ce n'est même pas du texte
        advice(b"YUV4MPEG2 W8 H6 C420\r\nFRAME\r\n", "PowerShell");
        advice(b"YUV4MPEG2 W8 H6 C411\n", "-pix_fmt yuv422p");
        advice(b"YUV4MPEG2 W8 H6 C420p10\n", "format=yuv420p,");
        advice(b"YUV4MPEG2 W8 H6 Cmono16\n", "format=gray,");
    }
}
