class Qtgmc < Formula
  desc "Deinterlace videos the QTGMC way, without AviSynth or VapourSynth"
  homepage "https://github.com/nico579/qtgmc-rs"
  license "GPL-2.0-only"

  livecheck do
    url :stable
    strategy :github_latest
  end

  depends_on "ffmpeg"

  on_macos do
    on_arm do
      url "https://github.com/nico579/qtgmc-rs/releases/download/v0.3.0/qtgmc-macos-arm64.zip"
      sha256 "4e1b68eef5614eb22f3ccac7f1d1e1e5ce38f6f7a4ab0ddb5192aa22c2deaafc"
    end
    on_intel do
      url "https://github.com/nico579/qtgmc-rs/releases/download/v0.3.0/qtgmc-macos-x86_64.zip"
      sha256 "28b75974f45c25fb4d64bdb9b20e66d937c660e5fad4a23074a2dceeaeada04c"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/nico579/qtgmc-rs/releases/download/v0.3.0/qtgmc-linux-arm64.tar.gz"
      sha256 "cf16427e489dd6b2b5ace9208b448b6c69b2d012fa1ca12be13d4ed193fcfe1b"
    end
    on_intel do
      url "https://github.com/nico579/qtgmc-rs/releases/download/v0.3.0/qtgmc-linux-x86_64.tar.gz"
      sha256 "79fc6dc3fb383ce03814ceb1782a6f34f76df3a360a7428ba0b0d28fadaed60d"
    end
  end

  def install
    bin.install "qtgmc"
    doc.install "README.md", "README.fr.md", "CREDITS.md", "THIRD-PARTY-LICENSES.txt"
  end

  test do
    system "ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=192x160:r=50:d=1", "-vf", "interlace=scan=tff",
           "-c:v", "ffv1", "interlaced.mkv"
    system bin/"qtgmc", "interlaced.mkv", "deinterlaced.mp4", "Preset=Draft"
    assert_path_exists testpath/"deinterlaced.mp4"
  end
end
