"""Compile a per-user Windows installer from the verified portable staging folder."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib

from package_windows import ROOT, verify_gui

ASSETS = ROOT / "packaging/windows"
FILES = (
    "cibitube.exe", "cibitube-lyrics.cmd", "WINDOWS.txt", "LICENSE",
    "tools/mpv.exe", "tools/yt-dlp.exe", "tools/ffmpeg.exe",
    "tools/ffprobe.exe", "tools/node.exe",
    "licenses/FFmpeg.txt", "licenses/Node.txt", "licenses/mpv-Copyright.txt",
    "licenses/mpv-GPL.txt", "licenses/yt-dlp.txt",
    "licenses/yt-dlp-third-party.txt", "licenses/SOURCES.txt",
)


def build(stage, output):
    verify_gui(stage / "cibitube.exe")
    for name in FILES:
        if not (stage / name).is_file():
            raise FileNotFoundError(stage / name)
    compiler = shutil.which("makensis")
    if not compiler and os.name == "nt":
        candidate = Path(os.environ["ProgramFiles(x86)"]) / "NSIS/makensis.exe"
        if candidate.is_file():
            compiler = str(candidate)
    if not compiler:
        raise SystemExit("Install NSIS 3 and add makensis to PATH")
    with (ROOT / "Cargo.toml").open("rb") as f:
        version = tomllib.load(f)["package"]["version"]
    output.parent.mkdir(exist_ok=True, parents=True)
    opt = "/" if os.name == "nt" else "-"
    with tempfile.TemporaryDirectory() as tmp:
        # Keep installation and removal in lockstep. Do not copy any other files.
        manifest = Path(tmp) / "payload.nsh"
        lines = ["!macro InstallPayload"]
        directory = None
        for name in FILES:
            folder = name.rpartition("/")[0]
            if directory != folder:
                suffix = "\\" + folder if folder else ""
                lines.append(f'SetOutPath "$INSTDIR{suffix}"')
                directory = folder
            lines.append(f'File "${{STAGE}}/{name}"')
        lines.extend(["!macroend", "!macro RemovePayload"])
        for name in FILES:
            path = name.replace("/", "\\")
            lines.append(f'Delete "$INSTDIR\\{path}"')
        lines.append("!macroend")
        manifest.write_text("\n".join(lines) + "\n", encoding="ascii")
        subprocess.run([
            compiler, opt + "V2", opt + "WX", opt + "INPUTCHARSET", "UTF8",
            f"{opt}DVERSION={version}", f"{opt}DSTAGE={stage.resolve()}",
            f"{opt}DOUTPUT={output.resolve()}", f"{opt}DPAYLOAD={manifest}",
            str(ASSETS / "installer.nsi"),
        ], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("stage", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    build(args.stage, args.output)
