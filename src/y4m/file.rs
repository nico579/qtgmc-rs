//! Un fichier y4m, dont on lit les images dans l'ordre qu'on veut.

use super::{Header, MAGIC, read_header, read_marker, read_planes};
use crate::clip::{Clip, Format};
use std::fs::File;
use std::io::{self, BufReader, ErrorKind, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;

/// Est-ce un fichier y4m ? Son premier mot le dit, quel que soit son nom.
pub fn is_y4m(path: &Path) -> bool {
    let mut start = [0; MAGIC.len()];
    // On ne touche pas à ce qui n'est pas un vrai fichier, un tube nommé par exemple : ce qu'on y lirait
    // serait perdu pour le programme qui le lira.
    path.is_file()
        && File::open(path).and_then(|mut file| file.read_exact(&mut start)).is_ok()
        && start == *MAGIC.as_bytes()
}

/// Ouvre un fichier : son en-tête, et ses images, qui ne sont lues qu'à la demande.
pub fn open(path: &Path) -> io::Result<(Header, Clip)> {
    let mut input = BufReader::new(File::open(path)?);
    let header = read_header(&mut input)?;
    let format = header.format;
    let starts = starts(&mut input, &format)?;
    let (count, file) = (starts.len(), Mutex::new(input.into_inner()));
    let clip = Clip::new(format, header.fps, count, move |n| {
        let mut file = file.lock().unwrap();
        let frame = file.seek(SeekFrom::Start(starts[n])).and_then(|_| read_planes(&mut *file, &format));
        frame.unwrap_or_else(|e| panic!("reading frame {n}: {e}"))
    });
    Ok((header, clip))
}

/// Où commencent les pixels de chaque image. Il faut aller de l'une à l'autre, car le mot FRAME peut
/// être suivi de réglages, qui n'ont pas de longueur fixe.
fn starts(input: &mut BufReader<File>, format: &Format) -> io::Result<Vec<u64>> {
    let size: usize = (0..format.planes).map(|i| format.plane_dims(i)).map(|(w, h)| w * h).sum();
    let (mut starts, mut end) = (Vec::new(), 0);
    while read_marker(input)? {
        let start = input.stream_position()?;
        starts.push(start);
        end = input.seek(SeekFrom::Start(start + size as u64))?;
    }
    if end > input.get_ref().metadata()?.len() {
        let cut = format!("truncated file: frame {} is incomplete", starts.len());
        return Err(io::Error::new(ErrorKind::UnexpectedEof, cut));
    }
    Ok(starts)
}

#[cfg(test)]
mod tests {
    use super::super::Writer;
    use super::*;

    /// Un petit fichier de trois images, lu dans le désordre, puis coupé.
    #[test]
    fn frames_are_found_whatever_their_marker() {
        let path = std::env::temp_dir().join(format!("qtgmc-essai-{}.y4m", std::process::id()));
        let header = Header::parse("YUV4MPEG2 W4 H4 F25:1 It C420").unwrap();
        let mut bytes = Vec::new();
        let mut writer = Writer::new(&mut bytes, &header).unwrap();
        (1..=3).for_each(|v| writer.write_frame(&header.format.blank(v)).unwrap());
        // Le deuxième marqueur porte un réglage.
        let second = header.to_line().len() + 6 + 24;
        bytes.splice(second..second + 5, *b"FRAME Ip");
        std::fs::write(&path, &bytes).unwrap();
        let (read, clip) = open(&path).unwrap();
        assert_eq!((read.format, clip.len()), (header.format, 3));
        for n in [2, 0, 1] {
            assert_eq!(*clip.get(n), header.format.blank(n as u8 + 1), "image {n}");
        }
        drop(clip);
        std::fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
        let error = open(&path).map(drop).unwrap_err();
        std::fs::remove_file(&path).unwrap();
        assert!(error.to_string().contains("frame 3 is incomplete"), "{error}");
    }
}
