"""Write the winget manifest and the Homebrew formula of a published release.

Both name the archives of the release and their SHA-256 fingerprints, which GitHub computes: this can only be
run once the release exists. It needs gh, the command line of GitHub, and writes:

    DIR/manifests/n/nico579/qtgmc/VERSION/   to be proposed to microsoft/winget-pkgs, one version at a time
    DIR/Formula/qtgmc.rb                     for the repository nico579/homebrew-tap

Usage: python -I tools/packages.py VERSION DIR        (for instance 0.2.0 packages)
"""
import argparse
import json
import pathlib
import subprocess

REPOSITORY = "nico579/qtgmc-rs"
PAGE = f"https://github.com/{REPOSITORY}"

# Trois fichiers, comme winget l'exige : la version, ce qu'on installe, et ce qu'on en dit. La fiche demande
# ffmpeg sous le nom qu'il porte dans winget, et winget l'installe d'abord.
VERSION = """\
# yaml-language-server: $schema=https://aka.ms/winget-manifest.version.1.28.0.schema.json

PackageIdentifier: nico579.qtgmc
PackageVersion: {version}
DefaultLocale: en-US
ManifestType: version
ManifestVersion: 1.28.0
"""

INSTALLER = """\
# yaml-language-server: $schema=https://aka.ms/winget-manifest.installer.1.28.0.schema.json

PackageIdentifier: nico579.qtgmc
PackageVersion: {version}
InstallerType: zip
NestedInstallerType: portable
NestedInstallerFiles:
- RelativeFilePath: qtgmc-windows-x86_64\\qtgmc.exe
  PortableCommandAlias: qtgmc
Dependencies:
  PackageDependencies:
  - PackageIdentifier: Gyan.FFmpeg
ReleaseDate: {date}
Installers:
- Architecture: x64
  InstallerUrl: {url}/qtgmc-windows-x86_64.zip
  InstallerSha256: {windows}
ManifestType: installer
ManifestVersion: 1.28.0
"""

LOCALE = """\
# yaml-language-server: $schema=https://aka.ms/winget-manifest.defaultLocale.1.28.0.schema.json

PackageIdentifier: nico579.qtgmc
PackageVersion: {version}
PackageLocale: en-US
Publisher: nico579
PublisherUrl: https://github.com/nico579
PublisherSupportUrl: {page}/issues
PackageName: qtgmc
PackageUrl: {page}
License: GPL-2.0-only
LicenseUrl: {page}/blob/v{version}/LICENSE
ShortDescription: The QTGMC deinterlacer as a single program, without AviSynth or VapourSynth.
Description: |-
  qtgmc deinterlaces tapes, camcorder videos and DVDs. It is QTGMC, by Didée and -Vit-, rewritten in Rust as a
  command-line program: the same settings, and the same frames as the VapourSynth version, byte for byte.
  ffmpeg opens the video and saves the result with its sound: qtgmc video.mpg video-50p.mp4
Moniker: qtgmc
Tags:
- cli
- deinterlace
- deinterlacer
- deinterlacing
- dvd
- interlaced
- qtgmc
- rust
- vhs
- video
ReleaseNotesUrl: {page}/releases/tag/v{version}
Documentations:
- DocumentLabel: Examples
  DocumentUrl: {page}#examples
- DocumentLabel: Guide
  DocumentUrl: {page}/blob/main/docs/understanding.md
ManifestType: defaultLocale
ManifestVersion: 1.28.0
"""

# La formule prend nos archives telles quelles, sans rien recompiler. Homebrew lit la version dans l'adresse.
FORMULA = """\
class Qtgmc < Formula
  desc "Deinterlace videos the QTGMC way, without AviSynth or VapourSynth"
  homepage "{page}"
  license "GPL-2.0-only"

  livecheck do
    url :stable
    strategy :github_latest
  end

  depends_on "ffmpeg"

  on_macos do
    on_arm do
      url "{url}/qtgmc-macos-arm64.zip"
      sha256 "{mac_arm}"
    end
    on_intel do
      url "{url}/qtgmc-macos-x86_64.zip"
      sha256 "{mac_intel}"
    end
  end

  on_linux do
    on_arm do
      url "{url}/qtgmc-linux-arm64.tar.gz"
      sha256 "{linux_arm}"
    end
    on_intel do
      url "{url}/qtgmc-linux-x86_64.tar.gz"
      sha256 "{linux_intel}"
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
"""


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("version")
    ap.add_argument("dir", type=pathlib.Path)
    a = ap.parse_args()

    command = ["gh", "release", "view", f"v{a.version}", "--repo", REPOSITORY, "--json", "assets,publishedAt"]
    release = json.loads(subprocess.run(command, stdout=subprocess.PIPE, check=True).stdout)
    sha256 = {asset["name"]: asset["digest"].removeprefix("sha256:") for asset in release["assets"]}
    known = dict(
        version=a.version, date=release["publishedAt"][:10], page=PAGE, url=f"{PAGE}/releases/download/v{a.version}",
        windows=sha256["qtgmc-windows-x86_64.zip"].upper(),
        mac_arm=sha256["qtgmc-macos-arm64.zip"], mac_intel=sha256["qtgmc-macos-x86_64.zip"],
        linux_arm=sha256["qtgmc-linux-arm64.tar.gz"], linux_intel=sha256["qtgmc-linux-x86_64.tar.gz"])

    winget = a.dir / "manifests" / "n" / "nico579" / "qtgmc" / a.version
    files = {winget / "nico579.qtgmc.yaml": VERSION, winget / "nico579.qtgmc.installer.yaml": INSTALLER,
             winget / "nico579.qtgmc.locale.en-US.yaml": LOCALE, a.dir / "Formula" / "qtgmc.rb": FORMULA}
    for path, text in files.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text.format(**known), encoding="utf-8", newline="\n")
        print(path)


if __name__ == "__main__":
    main()
