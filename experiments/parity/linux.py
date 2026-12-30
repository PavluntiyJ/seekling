#!/usr/bin/env python3
"""Compares the `sf` for Linux that is written in Blood with its Rust port: python3 linux.py OLD NEW [FOLDER]

Both index a folder that nobody changes meanwhile, search it and serve it. The answers have to be the same, and the index files the
same to the byte. Then it prints how long both take. It goes when `src/linux` goes.
"""
import os, re, subprocess, sys, tempfile, time

old, new = (os.path.abspath(p) for p in sys.argv[1:3])
tree = os.path.realpath(sys.argv[3] if len(sys.argv) > 3 else "/usr/share")
QUERIES = [
    "", "a", "readme", "LICENSE | copying", "*.png", "ext:txt;md", "file: size:>100k", "folder: doc", "path:doc/python", "doc/*",
    "case:README", "ww:zone", "regex:^lib.*[0-9]$", "len:>40", "empty:", "attrib:h", "attrib:l", "dm:>2020 ext:gz", "startwith:zz",
    "infolder:zoneinfo", "dupe: size:>50k", "ext:py content:import", "ext:txt !content:the", "ext:svg utf8content:PATH", "dc:>2020 ext:md",
    "ext:html content:привет", "doc: count:7", "<a | b> !c", "regex:(", "size:x", "runcount:>1", "nothing-has-this-name",
]
failed = 0


def differ(what, a, b):
    global failed
    if a != b:
        failed += 1
        print(f"DIFFERENT: {what}\n  old: {a[:600]!r}\n  new: {b[:600]!r}")


def run(sf, *args):
    p = subprocess.run([sf, *args], capture_output=True, timeout=300)
    # Times differ, and so do the sizes of files that were written at different times.
    return p.returncode, re.sub(rb"\d+\.\d\d ms", b"T", p.stdout), p.stderr


def serve(sf, home):
    """What the server says to the same questions, without the times."""
    p = subprocess.Popen([sf, "serve", os.path.join(home, "index.sfidx")], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    said = []

    def say(*fields):
        p.stdin.write("\t".join(fields).encode() + b"\n")
        p.stdin.flush()

    def hear(*starts):
        while True:
            line = p.stdout.readline()
            if not line:
                raise SystemExit(f"{sf} ended early")
            said.append(re.sub(rb"^(found\t\d+\t\d+\t)\d+", rb"\1T", line))
            if line.startswith(starts):
                return line

    say("roots", tree)
    hear(b"changed")
    say("own", "pics", "ext:png;svg", "big", "size:>1m")
    say("opened", tree + "/doc", tree + "/zoneinfo", tree + "/doc")
    hear(b"changed")
    n = 0
    for q in QUERIES + ["pics: a", "big:", "mine:=ext:txt", "runcount:>0"]:
        for sort, desc in [("name", "0"), ("path", "1"), ("size", "0"), ("date", "1"), ("runs", "1")]:
            n += 1
            say("find", str(n), sort, desc, "!ext:mo", q)
            if hear(b"found\t%d\t" % n, b"bad\t%d\t" % n, b"filter\t%d\t" % n).startswith(b"found"):
                say("rows", str(n), "0", "200")
                hear(b"end\t%d\n" % n)
    p.stdin.close()
    if p.wait(60) != 0:
        said.append(b"exit code %d" % p.returncode)
    return said


def cost(sf, *args):
    """The best time of five runs in milliseconds, and the most memory one took in MB."""
    best, most = float("inf"), 0
    for _ in range(5):
        t = time.perf_counter()
        p = subprocess.Popen([sf, *args], stdout=subprocess.DEVNULL)
        _, status, used = os.wait4(p.pid, 0)
        p.returncode = status
        best, most = min(best, (time.perf_counter() - t) * 1000), max(most, used.ru_maxrss / 1024)
    return f"{best:9.1f} ms {most:7.1f} MB"


with tempfile.TemporaryDirectory() as tmp:
    files = {}
    for name, sf in ("old", old), ("new", new):
        os.mkdir(f"{tmp}/{name}")
        files[name] = f"{tmp}/{name}/a.sfidx"
        print(name, run(sf, "index", tree, files[name])[1].decode().strip().replace("\n", "; "))
    data = [open(f, "rb").read() for f in files.values()]
    if data[0] != data[1]:
        failed += 1
        print(f"DIFFERENT: index files of {len(data[0])} and {len(data[1])} bytes")
    modes = [oct(os.stat(f).st_mode & 0o777) for f in files.values()]
    differ("modes of the index files", *modes)
    differ("volumes", run(old, "volumes"), run(new, "volumes"))
    differ("help", run(old, "help"), run(new, "help"))
    for q in QUERIES:
        # Each reads the index that the other one wrote.
        differ(f"search {q}", run(old, "search", files["new"], q), run(new, "search", files["old"], q))
    a, b = (serve(sf, f"{tmp}/{name}") for name, sf in (("old", old), ("new", new)))
    differ("number of lines served", str(len(a)), str(len(b)))
    for x, y in zip(a, b):
        if x != y:
            differ("line served", x, y)
            break
    for kept in "index.sfidx", "runs.txt":
        if open(f"{tmp}/old/{kept}", "rb").read() != open(f"{tmp}/new/{kept}", "rb").read():
            failed += 1
            print(f"DIFFERENT: {kept} of the server")
    print(f"{len(QUERIES)} searches and {len(a)} lines served were compared: {failed} differences")

    cpu = next((l.split(":")[1].strip() for l in open("/proc/cpuinfo") if l.startswith("model name")), "?")
    print(f"\nBest of five, {cpu}, {os.cpu_count()} threads")
    for args in ["index", tree, f"{tmp}/x"], ["search", files["old"], "a"], ["search", files["old"], "ext:py content:import"], ["bench", "1000000"]:
        name = " ".join(args).replace(tmp + "/", "")
        print(f"{name:42} old {cost(old, *args)}   new {cost(new, *args)}")
    for sf in old, new:
        print(f"\n{sf} bench 1000000\n" + subprocess.run([sf, "bench", "1000000"], capture_output=True, text=True).stdout)
    print(f"size: old {os.path.getsize(old)}, new {os.path.getsize(new)} bytes")
sys.exit(failed != 0)
