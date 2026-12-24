#!/usr/bin/python3 -I
"""Stands in for bwrap in ci/flatpak-test.sh, where the job's container may not mount proc or devpts.

It starts the real bwrap with the same arguments, except that --proc and --dev bind the container's own /proc and /dev, and
that the files made from data (such as /.flatpak-info) are plain files, not read-only binds, which are refused too.
Everything else of a Flatpak sandbox stays as Flatpak asks for it: files, network, D-Bus proxy, system call filter.
"""
import os
import sys

REAL = "/usr/libexec/bwrap-real"
BIND = {"--proc": ("--ro-bind", "/proc"), "--dev": ("--dev-bind", "/dev")}
DATA = ("--ro-bind-data", "--bind-data")


def rewrite(args):
    out = []
    i = 0
    while i < len(args):
        if args[i] == "--args" and i + 1 < len(args):  # more arguments, NUL-terminated, on a file descriptor
            with os.fdopen(int(args[i + 1]), "rb") as f:
                out += rewrite([os.fsdecode(a) for a in f.read().split(b"\0")[:-1]])
            i += 2
        elif args[i] in BIND and i + 1 < len(args):
            out += [*BIND[args[i]], args[i + 1]]
            i += 2
        else:
            out.append("--file" if args[i] in DATA else args[i])
            i += 1
    return out


os.execv(REAL, [REAL, *rewrite(sys.argv[1:])])
