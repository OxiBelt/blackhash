"""Validate private work trees before training tools read or write artifacts.

Parents of the work root must remain trusted and stable for the whole run.
These checks do not defend against an actor who can replace those parents
between validation and an operation. External read-only inputs may live
elsewhere; only their aliases with planned outputs are refused.
"""

from __future__ import annotations

import os
import stat
from collections.abc import Iterable
from pathlib import Path


def _status(path: Path) -> os.stat_result | None:
    try:
        return path.lstat()
    except FileNotFoundError:
        return None


def private_work_directory(path: Path, repository: Path) -> Path:
    """Create a 0700 work root, or reuse one owned by the effective user.

    Inspect each existing component without resolving symlinks, including
    one before ``..``. Existing directories are never chmodded into
    compliance.
    """
    raw = path if path.is_absolute() else Path.cwd() / path
    work = Path(raw.anchor)
    for part in raw.parts[1:]:
        if part == "..":
            work = work.parent
            continue
        work /= part
        info = _status(work)
        if info is not None and not stat.S_ISDIR(info.st_mode):
            raise ValueError(f"work path must contain directories without symlinks: {work}")
    repository = repository.resolve()
    if work == repository or repository in work.parents:
        raise ValueError("--work must be outside the repository")
    missing = []
    parent = work
    while _status(parent) is None:
        missing.append(parent)
        parent = parent.parent
    for directory in reversed(missing):
        directory.mkdir(mode=0o700)
    info = work.lstat()
    if info.st_uid != os.geteuid() or stat.S_IMODE(info.st_mode) != 0o700:
        raise ValueError("--work must be an owned 0700 directory; create a fresh one with mktemp -d")
    return work


def _relative(path: str | Path) -> Path:
    path = Path(path)
    if path.is_absolute() or not path.parts or ".." in path.parts:
        raise ValueError(f"work artifact path must stay below --work: {path}")
    return path


def _directory(path: Path) -> None:
    info = _status(path)
    if info is None:
        return
    if (not stat.S_ISDIR(info.st_mode) or info.st_uid != os.geteuid()
            or stat.S_IMODE(info.st_mode) & 0o022):
        raise ValueError(f"work directory must be owned and not writable by others, without symlinks: {path}")


def check_work_paths(work: Path, files: Iterable[str | Path], *,
                     directories: Iterable[str | Path] = (),
                     inputs: Iterable[Path] = ()) -> None:
    """Check planned artifacts and their parents, leaving unrelated files alone.

    Existing artifact files must be owned regular files without symlinks,
    extra hard links, or group/other write permission. Missing paths are
    allowed. ``inputs`` are external read-only files, which need not share
    the work tree's owner or mode but must not alias an output.
    """
    relative_files = [_relative(path) for path in files]
    if len(set(relative_files)) != len(relative_files):
        raise ValueError("work artifact paths must be distinct")
    parents = {_relative(path) for path in directories}
    for path in relative_files + list(parents):
        parents.update(parent for parent in path.parents if parent.parts)
    for path in sorted(parents, key=lambda path: (len(path.parts), str(path))):
        _directory(work / path)
    protected_paths = {path.resolve() for path in inputs}
    protected_inodes = set()
    for path in protected_paths:
        try:
            info = path.stat()
        except FileNotFoundError:
            continue
        protected_inodes.add((info.st_dev, info.st_ino))
    for relative in relative_files:
        path = work / relative
        if path in protected_paths:
            raise ValueError(f"work artifact aliases a read-only input: {path}")
        info = _status(path)
        if info is None:
            continue
        if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.geteuid()
                or stat.S_IMODE(info.st_mode) & 0o022):
            raise ValueError(f"work artifact must be an owned regular file without shared writes or symlinks: {path}")
        if info.st_nlink != 1 or (info.st_dev, info.st_ino) in protected_inodes:
            raise ValueError(f"work artifact must not have file aliases or hard links: {path}")
