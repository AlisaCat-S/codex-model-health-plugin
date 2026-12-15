"""Pack PyInstaller onedir output into a deterministic .tar.xz archive."""
from __future__ import annotations

import lzma
import stat
import sys
import tarfile
from pathlib import Path


def pack(source_dir: Path, dest_archive: Path) -> None:
    if not source_dir.is_dir():
        raise FileNotFoundError(f"source directory not found: {source_dir}")
    dest_archive.parent.mkdir(parents=True, exist_ok=True)
    entries = sorted(source_dir.rglob("*"), key=lambda p: p.relative_to(source_dir).as_posix())
    with lzma.open(dest_archive, "wb", preset=6) as xz:
        with tarfile.open(fileobj=xz, mode="w") as archive:
            for path in entries:
                rel = path.relative_to(source_dir).as_posix()
                info = tarfile.TarInfo(name=rel)
                st = path.lstat()
                info.uid = 0
                info.gid = 0
                info.uname = ""
                info.gname = ""
                info.mtime = 0
                if path.is_symlink():
                    info.type = tarfile.SYMTYPE
                    info.linkname = path.readlink().as_posix()
                    info.mode = 0o777
                    archive.addfile(info)
                elif path.is_dir():
                    info.type = tarfile.DIRTYPE
                    info.mode = stat.S_IMODE(st.st_mode) or 0o755
                    archive.addfile(info)
                elif path.is_file():
                    info.type = tarfile.REGTYPE
                    info.size = st.st_size
                    info.mode = stat.S_IMODE(st.st_mode) or 0o644
                    with path.open("rb") as handle:
                        archive.addfile(info, handle)


def main() -> int:
    if len(sys.argv) != 3:
        print("Usage: pack_engine.py <source_dir> <dest_tar_xz>", file=sys.stderr)
        return 2
    pack(Path(sys.argv[1]), Path(sys.argv[2]))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
