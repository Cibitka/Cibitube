"""Stage the GUI and its Windows helpers for both Actions and local ZIP builds."""
import argparse
import hashlib
from pathlib import Path
import shutil
import struct
import subprocess
import zipfile

ROOT = Path(__file__).resolve().parents[1]
# Pin archives and notices together. Never run downloaded programs when packaging.
MPV = "https://raw.githubusercontent.com/mpv-player/mpv/afd386480c/"
YTDLP = "https://raw.githubusercontent.com/yt-dlp/yt-dlp/2026.12.12/"
DOWNLOADS = {
    "mpv.7z": (
        "https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/20261210/mpv-x86_64-20261210-git-afd386480c.7z",
        "f91b579ecbbf620c7dcd4de100e5a79589fb5ea224e9d2e95c78c792d5eea63a",
    ),
    "yt-dlp.exe": (
        "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp.exe",
        "4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6",
    ),
    "ffmpeg.zip": (
        "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip",
        "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd",
    ),
    "node.zip": (
        "https://nodejs.org/dist/v22.24.0/node-v22.24.0-win-x64.zip",
        "4263b6f719b291ceec663d4416100e745429f3981e76eb97d362409e635e3366",
    ),
    "Copyright": (MPV + "Copyright", "bfe9ee4cceabcb8ecbfadf208d04156f73d801e6a57369a5606bb8341e204a23"),
    "LICENSE.GPL": (MPV + "LICENSE.GPL", "edaef632cbb643e4e7a221717a6c441a4c1a7c918e6e4d56debc3d8739b233f6"),
    "LICENSE": (YTDLP + "LICENSE", "7e12e5df4bae12cb21581ba157ced20e1986a0508dd10d0e8a4ab9a4cf94e85c"),
    "THIRD_PARTY_LICENSES.txt": (YTDLP + "THIRD_PARTY_LICENSES.txt", "510233b06ab5222b087d3384ac82ee3f369fde9991fb71e08175d88b72383584"),
}


def verify_gui(exe):
    with exe.open("rb") as f:
        f.seek(60)
        offset, = struct.unpack("<I", f.read(4))
        f.seek(offset)
        pe = f.read(94)
    if pe[:6] != b"PE\0\0\x64\x86" or pe[92:94] != b"\x02\x00":
        raise ValueError(f"{exe}: expected a Windows x64 GUI executable")


def fetch(cache):
    cache.mkdir(parents=True, exist_ok=True)
    for name, (url, digest) in DOWNLOADS.items():
        path = cache / name
        if not path.exists():
            subprocess.run(["curl", "--fail", "--location", "--retry", "3",
                            "--max-time", "300", "--output", str(path), url], check=True)
        with path.open("rb") as f:
            if hashlib.file_digest(f, "sha256").hexdigest() != digest:
                raise ValueError(f"SHA-256 mismatch: {path}")


def unpack(path, names):
    with zipfile.ZipFile(path) as archive:
        for name, target in names.items():
            with archive.open(name) as source, target.open("wb") as dest:
                shutil.copyfileobj(source, dest)


def package(exe, out, cache):
    verify_gui(exe)
    fetch(cache)
    # A fresh directory prevents accidental inclusion of local files in an upload.
    out.mkdir(parents=True, exist_ok=False)
    tools = out / "tools"
    notices = out / "licenses"
    tools.mkdir()
    notices.mkdir()
    shutil.copyfile(exe, out / "cibitube.exe")
    # A batch launcher makes cmd/PowerShell wait for the windowless executable.
    (out / "cibitube-lyrics.cmd").write_bytes(b'@"%~dp0cibitube.exe" --lyrics %*\r\n')
    for name in ("WINDOWS.txt", "LICENSE"):
        shutil.copyfile(ROOT / name, out / name)
    subprocess.run(["7z", "e", "-y", f"-o{tools}", str(cache / "mpv.7z"), "mpv.exe"], check=True)
    if not (tools / "mpv.exe").is_file():
        raise ValueError("Missing mpv.exe")
    shutil.copyfile(cache / "yt-dlp.exe", tools / "yt-dlp.exe")
    unpack(cache / "ffmpeg.zip", {
        "ffmpeg-9.1-essentials_build/bin/ffmpeg.exe": tools / "ffmpeg.exe",
        "ffmpeg-9.1-essentials_build/bin/ffprobe.exe": tools / "ffprobe.exe",
        "ffmpeg-9.1-essentials_build/LICENSE": notices / "FFmpeg.txt",
    })
    unpack(cache / "node.zip", {
        "node-v22.24.0-win-x64/node.exe": tools / "node.exe",
        "node-v22.24.0-win-x64/LICENSE": notices / "Node.txt",
    })
    for name, target in [("Copyright", "mpv-Copyright.txt"), ("LICENSE.GPL", "mpv-GPL.txt"),
                         ("LICENSE", "yt-dlp.txt"), ("THIRD_PARTY_LICENSES.txt", "yt-dlp-third-party.txt")]:
        shutil.copyfile(cache / name, notices / target)
    sources = """Component sources and build scripts
mpv: https://github.com/mpv-player/mpv/tree/afd386480c
mpv Windows build: https://github.com/shinchiro/mpv-winbuild-cmake/releases/tag/20261210
FFmpeg: https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz
Windows build: https://github.com/GyanD/codexffmpeg/releases/tag/9.1
Node.js: https://nodejs.org/dist/v22.24.0/node-v22.24.0.tar.gz
yt-dlp: https://github.com/yt-dlp/yt-dlp/tree/2026.12.12

Distribution files and SHA-256
"""
    sources += "".join(f"{digest}  {url}\n" for url, digest in DOWNLOADS.values())
    (notices / "SOURCES.txt").write_text(sources, encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--cache", type=Path, default=ROOT / "target/windows-portable")
    args = parser.parse_args()
    package(args.exe, args.out, args.cache)
