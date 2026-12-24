#!/usr/bin/python3 -I
"""Stands in for bwrap in ci/flatpak-test.sh, where the job's container refuses some mounts.

It starts the real bwrap with the same arguments, with four changes:
- --proc and --dev bind the container's own /proc and /dev;
- a file made from data (such as /.flatpak-info) is written to a temporary file, which is bound read-only;
- the user namespace is not bound to /run/.userns, which only `flatpak enter` and nested sandboxes use;
- --disable-userns is left out: it writes to /proc/sys, which is read-only here.
Everything else of a Flatpak sandbox stays as Flatpak asks for it: files, network, D-Bus proxy, system call filter.
"""
import os
import sys
import tempfile

REAL = "/usr/libexec/bwrap-real"
BIND = {"--proc": ("--ro-bind", "/proc"), "--dev": ("--dev-bind", "/dev")}


def read(fd):
    with os.fdopen(int(fd), "rb") as f:
        return f.read()


def rewrite(args):
    out = []
    while args:
        if args[0] == "--args":  # more arguments, NUL-terminated, on a file descriptor
            out += rewrite([os.fsdecode(a) for a in read(args[1]).split(b"\0")[:-1]])
            args = args[2:]
        elif args[0] in BIND:
            out += [*BIND[args[0]], args[1]]
            args = args[2:]
        elif args[0] in ("--ro-bind-data", "--bind-data"):
            if out[-2:-1] == ["--perms"]:
                del out[-2:]
            fd, path = tempfile.mkstemp(prefix="bwrap-data-", dir=os.environ.get("XDG_RUNTIME_DIR"))
            with os.fdopen(fd, "wb") as f:
                f.write(read(args[1]))
            out += ["--ro-bind", path, args[2]]
            args = args[3:]
        elif args[1:2] == ["/proc/self/ns/user"]:
            args = args[3:]
        elif args[0] in ("--disable-userns", "--assert-userns-disabled"):
            args = args[1:]
        else:
            out.append(args[0])
            args = args[1:]
    return out


os.execv(REAL, [REAL, *rewrite(sys.argv[1:])])
