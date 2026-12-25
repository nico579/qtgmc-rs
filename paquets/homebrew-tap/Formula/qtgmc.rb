class Qtgmc < Formula
  desc "Deinterlace videos the QTGMC way, without AviSynth or VapourSynth"
  homepage "https://github.com/nico579/qtgmc-rs"
  version "0.1.0"
  license "GPL-2.0-only"

  livecheck do
    url :stable
    strategy :github_latest
  end

  depends_on "ffmpeg"

  on_macos do
    on_arm do
      url "https://github.com/nico579/qtgmc-rs/releases/download/v0.1.0/qtgmc-macos-arm64.zip"
      sha256 "d5793d7b7c37c0a8a80b2b7c7bf63f855d87e5a93822b9584bf2fc4994674ce7"
    end
    on_intel do
      url "https://github.com/nico579/qtgmc-rs/releases/download/v0.1.0/qtgmc-macos-x86_64.zip"
      sha256 "d596b3027e49d7655472f077eb95b66b7945eabd306b505f131a560d806f1916"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/nico579/qtgmc-rs/releases/download/v0.1.0/qtgmc-linux-arm64.tar.gz"
      sha256 "b07748d3479a246901336d2fb94d515008b8956d40ab6e755fffd937671ef58a"
    end
    on_intel do
      url "https://github.com/nico579/qtgmc-rs/releases/download/v0.1.0/qtgmc-linux-x86_64.tar.gz"
      sha256 "9ac7f71adb6f1e521862a23147f8f6879d73965be6daf5a7a217a82b95ba189e"
    end
  end

  def install
    bin.install "qtgmc"
    doc.install "README.md", "README.fr.md", "CREDITS.md", "THIRD-PARTY-LICENSES.txt"
  end

  test do
    system "ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=192x160:r=50:d=1", "-vf", "interlace=scan=tff",
           "interlaced.y4m"
    system bin/"qtgmc", "interlaced.y4m", "deinterlaced.y4m", "Preset=Draft"
    assert_path_exists testpath/"deinterlaced.y4m"
  end
end
