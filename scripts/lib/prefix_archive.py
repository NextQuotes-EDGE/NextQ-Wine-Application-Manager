#!/usr/bin/env python3
"""Create and safely validate/extract parrot-wine32 prefix archives."""

import argparse
import hashlib
import io
import json
import os
import pathlib
import shutil
import stat
import tarfile
import tempfile


FORMAT = "parrot-wine32-prefixes"
SCHEMA = 1
PREFIXES = {"prefix32": "win32", "prefix64": "win64"}
MAX_MEMBERS = 1_000_000
MAX_UNPACKED_BYTES = 100 * 1024**3
METADATA_NAME = "metadata.json"


class ArchiveError(Exception):
    pass


def fail(message):
    raise ArchiveError(message)


def check_owned_directory(path, uid, expected_mode=0o700):
    try:
        info = path.lstat()
    except OSError as error:
        fail(f"cannot inspect directory {path}: {error}")
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != uid:
        fail(f"directory must be a real directory owned by uid {uid}: {path}")
    if stat.S_IMODE(info.st_mode) != expected_mode:
        fail(f"directory must have mode {expected_mode:04o}: {path}")
    if path.resolve(strict=True) != path:
        fail(f"directory is redirected: {path}")


def validate_prefix(prefix, expected_arch, uid, gid):
    check_owned_directory(prefix, uid)
    device = prefix.stat().st_dev
    member_count = 1
    total_size = 0
    registry = prefix / "system.reg"
    try:
        registry_info = registry.lstat()
    except OSError as error:
        fail(f"prefix registry is missing: {registry}: {error}")
    if not stat.S_ISREG(registry_info.st_mode) or registry_info.st_uid != uid:
        fail(f"prefix registry is not a regular user-owned file: {registry}")
    try:
        with registry.open("rb") as stream:
            registry_header = stream.read(16 * 1024 * 1024).decode("utf-8", errors="strict")
    except (OSError, UnicodeError) as error:
        fail(f"cannot read prefix registry {registry}: {error}")
    if f"#arch={expected_arch}" not in registry_header.splitlines():
        fail(f"prefix architecture mismatch in {registry}; expected {expected_arch}")

    def walk_error(error):
        fail(f"cannot walk prefix: {error}")

    for current, directories, files in os.walk(
        prefix, topdown=True, followlinks=False, onerror=walk_error
    ):
        current_path = pathlib.Path(current)
        for name in list(directories):
            path = current_path / name
            try:
                info = path.lstat()
            except OSError as error:
                fail(f"cannot inspect prefix path {path}: {error}")
            if not stat.S_ISDIR(info.st_mode) or info.st_uid != uid or info.st_gid != gid:
                fail(f"prefix contains a link, non-directory, or foreign-owned path: {path}")
            if info.st_dev != device:
                fail(f"prefix contains a mounted filesystem boundary: {path}")
            if stat.S_IMODE(info.st_mode) & (0o7000 | 0o002):
                fail(f"prefix directory has unsafe permission bits: {path}")
            member_count += 1
        for name in files:
            path = current_path / name
            try:
                info = path.lstat()
            except OSError as error:
                fail(f"cannot inspect prefix path {path}: {error}")
            if (
                not stat.S_ISREG(info.st_mode)
                or info.st_uid != uid
                or info.st_gid != gid
                or info.st_nlink != 1
                or stat.S_IMODE(info.st_mode) & (0o7000 | 0o002)
                or info.st_dev != device
            ):
                fail(f"prefix contains a link, special file, or foreign-owned file: {path}")
            member_count += 1
            total_size += info.st_size
            if member_count > MAX_MEMBERS or total_size > MAX_UNPACKED_BYTES:
                fail(f"prefix exceeds the archive safety limits: {prefix}")
        for name in list(directories):
            if (current_path / name).is_symlink():
                fail(f"prefix contains a symlink: {current_path / name}")
    return member_count, total_size


def metadata_for(wine_version, uid, gid):
    return {
        "format": FORMAT,
        "schema": SCHEMA,
        "wine_version": wine_version,
        "uid": uid,
        "gid": gid,
        "architectures": PREFIXES,
    }


def create_archive(root, output, wine_version):
    uid, gid = os.getuid(), os.getgid()
    check_owned_directory(root, uid)
    total_members = 1
    total_size = 0
    for name, arch in PREFIXES.items():
        member_count, prefix_size = validate_prefix(root / name, arch, uid, gid)
        total_members += member_count
        total_size += prefix_size
    if total_members > MAX_MEMBERS or total_size > MAX_UNPACKED_BYTES:
        fail("both prefixes together exceed the archive safety limits")

    parent = output.parent
    check_owned_directory(parent, uid)
    sidecar = pathlib.Path(f"{output}.sha256")
    if output.exists() or output.is_symlink() or sidecar.exists() or sidecar.is_symlink():
        fail(f"refusing to overwrite an existing archive or checksum: {output}")

    archive_fd, archive_temp_name = tempfile.mkstemp(prefix=".prefix-backup-", dir=parent)
    os.close(archive_fd)
    archive_temp = pathlib.Path(archive_temp_name)
    sidecar_temp = None
    created_output = False
    created_sidecar = False
    try:
        metadata = json.dumps(
            metadata_for(wine_version, uid, gid),
            sort_keys=True,
            separators=(",", ":"),
        ).encode("utf-8")
        with tarfile.open(archive_temp, mode="w:gz", format=tarfile.PAX_FORMAT) as archive:
            member = tarfile.TarInfo(METADATA_NAME)
            member.size = len(metadata)
            member.mode = 0o600
            member.uid = uid
            member.gid = gid
            member.uname = ""
            member.gname = ""
            archive.addfile(member, io.BytesIO(metadata))
            for name in PREFIXES:
                archive.add(root / name, arcname=name, recursive=True)
        os.chmod(archive_temp, 0o600)
        digest = hashlib.sha256(archive_temp.read_bytes()).hexdigest()

        sidecar_fd, sidecar_temp_name = tempfile.mkstemp(prefix=".prefix-checksum-", dir=parent)
        sidecar_temp = pathlib.Path(sidecar_temp_name)
        with os.fdopen(sidecar_fd, "w", encoding="ascii") as handle:
            handle.write(f"{digest}\n")
            handle.flush()
            os.fsync(handle.fileno())
        os.chmod(sidecar_temp, 0o600)
        os.link(archive_temp, output)
        created_output = True
        os.link(sidecar_temp, sidecar)
        created_sidecar = True
    except (ArchiveError, OSError, tarfile.TarError):
        if created_output:
            output.unlink(missing_ok=True)
        if created_sidecar:
            sidecar.unlink(missing_ok=True)
        raise
    finally:
        archive_temp.unlink(missing_ok=True)
        if sidecar_temp is not None:
            sidecar_temp.unlink(missing_ok=True)
    print(f"Created private backup: {output}")


def check_archive_path(name):
    path = pathlib.PurePosixPath(name)
    if (
        path.is_absolute()
        or not path.parts
        or len(name) > 4096
        or any(len(part) > 255 for part in path.parts)
        or any(part in ("", ".", "..") for part in path.parts)
        or "\\" in name
        or name != path.as_posix()
    ):
        fail(f"unsafe archive member path: {name!r}")
    if name == METADATA_NAME:
        return
    if path.parts[0] not in PREFIXES:
        fail(f"unexpected archive member: {name!r}")


def read_validated_archive(archive_path, expected_wine_version):
    uid, gid = os.getuid(), os.getgid()
    archive_path = pathlib.Path(os.path.abspath(archive_path))
    if archive_path.parent.resolve(strict=True) != archive_path.parent:
        fail(f"archive parent path is redirected: {archive_path.parent}")
    sidecar = pathlib.Path(f"{archive_path}.sha256")
    for path in (archive_path, sidecar):
        try:
            info = path.lstat()
        except OSError as error:
            fail(f"archive or checksum is unavailable: {path}: {error}")
        if (
            not stat.S_ISREG(info.st_mode)
            or info.st_uid != uid
            or stat.S_IMODE(info.st_mode) != 0o600
        ):
            fail(f"archive and checksum must be regular uid-owned mode-0600 files: {path}")
    if sidecar.stat().st_size > 80:
        fail("archive checksum sidecar is unexpectedly large")
    try:
        checksum_text = sidecar.read_text(encoding="ascii")
    except (OSError, UnicodeError) as error:
        fail(f"cannot read archive checksum: {error}")

    archive_file = archive_path.open("rb")
    digest_state = hashlib.sha256()
    for chunk in iter(lambda: archive_file.read(1024 * 1024), b""):
        digest_state.update(chunk)
    digest = digest_state.hexdigest()
    if checksum_text != f"{digest}\n":
        archive_file.close()
        fail("archive checksum does not match its SHA-256 sidecar")

    archive_file.seek(0)
    try:
        archive = tarfile.open(fileobj=archive_file, mode="r:gz")
    except (tarfile.TarError, OSError) as error:
        archive_file.close()
        fail(f"cannot open archive: {error}")
    try:
        members = []
        for member in archive:
            members.append(member)
            if len(members) > MAX_MEMBERS:
                fail(f"archive exceeds the {MAX_MEMBERS} member limit")
        if not members:
            fail("archive contains no members")
        total_size = 0
        names = set()
        metadata_member = None
        by_name = {}
        for member in members:
            check_archive_path(member.name)
            if member.name in names:
                fail(f"duplicate archive member: {member.name}")
            names.add(member.name)
            if not (member.isdir() or member.isreg()):
                fail(f"archive contains a link or special file: {member.name}")
            if member.uid != uid or member.gid != gid:
                fail(f"archive member has a foreign owner: {member.name}")
            if member.mode & 0o7000 or member.mode & 0o002:
                fail(f"archive member has unsafe permission bits: {member.name}")
            if member.isreg():
                total_size += member.size
                if total_size > MAX_UNPACKED_BYTES:
                    fail("archive expands beyond the 100 GiB safety limit")
            if member.name == METADATA_NAME:
                if not member.isreg() or member.size > 4096:
                    fail("archive metadata must be a small regular file")
                metadata_member = member
            by_name[member.name] = member
        if metadata_member is None:
            fail("archive metadata is missing")

        for member in members:
            parts = pathlib.PurePosixPath(member.name).parts
            for index in range(1, len(parts)):
                parent_name = "/".join(parts[:index])
                parent_member = by_name.get(parent_name)
                if parent_member and not parent_member.isdir():
                    fail(f"archive member is nested beneath a non-directory: {member.name}")

        metadata_stream = archive.extractfile(metadata_member)
        if metadata_stream is None:
            fail("could not read archive metadata")
        try:
            with metadata_stream:
                metadata = json.loads(metadata_stream.read(4097).decode("utf-8"))
        except (UnicodeError, json.JSONDecodeError) as error:
            fail(f"archive metadata is invalid: {error}")
        if metadata != metadata_for(expected_wine_version, uid, gid):
            fail("archive Wine version, ownership, schema, or prefix architectures do not match")

        top_level = {pathlib.PurePosixPath(name).parts[0] for name in names}
        if top_level != {METADATA_NAME, *PREFIXES.keys()}:
            fail("archive must contain both prefixes and only the expected metadata")
        for name, arch in PREFIXES.items():
            registry = by_name.get(f"{name}/system.reg")
            if registry is None or not registry.isreg():
                fail(f"archive is missing {name}/system.reg")
            stream = archive.extractfile(registry)
            if stream is None:
                fail(f"archive prefix architecture does not match {arch}: {name}")
            with stream:
                if f"#arch={arch}".encode() not in stream.read(
                    16 * 1024 * 1024
                ).splitlines():
                    fail(f"archive prefix architecture does not match {arch}: {name}")
        return archive, members, archive_file
    except (
        ArchiveError,
        OSError,
        tarfile.TarError,
        UnicodeError,
        json.JSONDecodeError,
        ValueError,
    ):
        archive.close()
        archive_file.close()
        raise


def verify_archive(archive_path, expected_wine_version):
    archive, _, archive_file = read_validated_archive(archive_path, expected_wine_version)
    try:
        print("Archive checksum, structure, ownership, Wine version, and architectures verified.")
    finally:
        archive.close()
        archive_file.close()


def extract_archive(archive_path, destination, expected_wine_version):
    uid = os.getuid()
    check_owned_directory(destination, uid)
    if any(destination.iterdir()):
        fail(f"extraction destination must be empty: {destination}")
    archive, members, archive_file = read_validated_archive(archive_path, expected_wine_version)
    try:
        directory_members = [
            member for member in members if member.isdir() and member.name != METADATA_NAME
        ]
        for member in sorted(directory_members, key=lambda item: item.name.count("/")):
            target = destination.joinpath(*pathlib.PurePosixPath(member.name).parts)
            target.mkdir(mode=member.mode & 0o755, parents=True, exist_ok=True)
        files = [member for member in members if member.isreg() and member.name != METADATA_NAME]
        for member in files:
            target = destination.joinpath(*pathlib.PurePosixPath(member.name).parts)
            target.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            stream = archive.extractfile(member)
            if stream is None:
                fail(f"could not extract archive member: {member.name}")
            with stream:
                descriptor = os.open(
                    target,
                    os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0),
                    member.mode & 0o755,
                )
                with os.fdopen(descriptor, "wb") as output:
                    shutil.copyfileobj(stream, output)
            os.chmod(target, member.mode & 0o755)
        for member in sorted(directory_members, key=lambda item: item.name.count("/"), reverse=True):
            target = destination.joinpath(*pathlib.PurePosixPath(member.name).parts)
            os.chmod(target, member.mode & 0o755)
        for name, arch in PREFIXES.items():
            validate_prefix(destination / name, arch, uid, os.getgid())
    finally:
        archive.close()
        archive_file.close()
    print(f"Validated and extracted both prefixes to {destination}")


def main():
    parser = argparse.ArgumentParser()
    subparsers = parser.add_subparsers(dest="command", required=True)
    create = subparsers.add_parser("create")
    create.add_argument("--root", type=pathlib.Path, required=True)
    create.add_argument("--output", type=pathlib.Path, required=True)
    create.add_argument("--wine-version", required=True)
    verify = subparsers.add_parser("verify")
    verify.add_argument("--archive", type=pathlib.Path, required=True)
    verify.add_argument("--wine-version", required=True)
    extract = subparsers.add_parser("extract")
    extract.add_argument("--archive", type=pathlib.Path, required=True)
    extract.add_argument("--destination", type=pathlib.Path, required=True)
    extract.add_argument("--wine-version", required=True)
    args = parser.parse_args()
    try:
        if args.command == "create":
            create_archive(args.root, args.output, args.wine_version)
        elif args.command == "verify":
            verify_archive(args.archive, args.wine_version)
        else:
            extract_archive(args.archive, args.destination, args.wine_version)
    except (ArchiveError, OSError, tarfile.TarError, ValueError) as error:
        parser.exit(1, f"prefix archive error: {error}\n")


if __name__ == "__main__":
    main()
