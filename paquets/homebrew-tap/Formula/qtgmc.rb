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
      url "https://github.com/nico579/qtgmc-rs/releases/download/v0.2.0/qtgmc-macos-arm64.zip"
      sha256 "6564bce0d78de062a55adee747deda08a01e446e25f5425dab6f56131c66aab6"
    end
    on_intel do
      url "https://github.com/nico579/qtgmc-rs/releases/download/v0.2.0/qtgmc-macos-x86_64.zip"
      sha256 "ca0bd387d8e7a940975574621f0e60f71a157ad257c4a5e40e6a6f4040582a9b"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/nico579/qtgmc-rs/releases/download/v0.2.0/qtgmc-linux-arm64.tar.gz"
      sha256 "4a2ab6952a52df95b86a47484cb2bcad8e8cb130fb3961670857d48e1eae2532"
    end
    on_intel do
      url "https://github.com/nico579/qtgmc-rs/releases/download/v0.2.0/qtgmc-linux-x86_64.tar.gz"
      sha256 "37784f6a6d2a8eded4b710a2a31b50454be2e8792ac9505d957399fb0e61e564"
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
