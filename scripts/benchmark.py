#!/usr/bin/env python3
"""Read-only CPU, RSS, Darwin physical footprint and wakeups. Does not measure joules."""
import argparse
import ctypes
import json
import statistics
import subprocess
import sys
import time

class RUsageV0(ctypes.Structure):
    # sys/resource.h: rusage_info_v0, two distinct classes of wakeups.
    _fields_ = [("uuid", ctypes.c_ubyte * 16)] + [
        (name, ctypes.c_uint64) for name in (
            "user", "system", "package_idle", "interrupt", "pageins", "wired",
            "resident", "footprint", "started", "exited",
        )
    ]


def wakeup_reader():
    if sys.platform != "darwin":
        return None
    try:
        fn = ctypes.CDLL("/usr/lib/libproc.dylib", use_errno=True).proc_pid_rusage
    except (AttributeError, OSError):
        return None
    fn.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.POINTER(RUsageV0)]
    fn.restype = ctypes.c_int
    return fn


def wakeups(fn, pid):
    data = RUsageV0()
    if fn is None or fn(pid, 0, ctypes.byref(data)) != 0:
        return None
    return (data.started, data.package_idle, data.interrupt, data.user + data.system,
            data.resident, data.footprint)


def sample(pid):
    line = subprocess.check_output(["ps", "-p", str(pid), "-o", "time=,rss="], text=True).strip()
    cpu, rss = line.split()
    parts = cpu.replace("-", ":").split(":")
    seconds = sum(float(p) * unit for p, unit in zip(reversed(parts), [1, 60, 3600, 86400]))
    return seconds, int(rss) / 1024


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("pid", type=int)
parser.add_argument("--seconds", type=int, help="20 by default; 28800 with --workday")
parser.add_argument("--workday", action="store_true", help="long read-only Darwin sample: one native read per minute, no per-second subprocess")
parser.add_argument("--window-server", type=int, help="WindowServer PID for a bounded gesture session")
parser.add_argument("--fixture", type=int, action="append", default=[], help="one disposable process PID; repeat if needed")
parser.add_argument("--gestures", type=int, help="completed gestures in this measurement interval, from fixture evidence")
args = parser.parse_args()
if args.seconds is None:
    args.seconds = 28800 if args.workday else 20
maximum = 86400 if args.workday else 300
if not 1 <= args.seconds <= maximum:
    parser.error(f"--seconds must be between 1 and {maximum}")
group = [args.pid]
if args.window_server is not None or args.fixture or args.gestures is not None:
    if not args.window_server or not args.fixture or not args.gestures or args.gestures < 1:
        parser.error("whole-system gesture comparison requires --window-server, --fixture and --gestures")
    group.extend([args.window_server, *args.fixture])
    if len(group) != len(set(group)) or min(group) <= 0:
        parser.error("process roles require distinct, positive PIDs")
native = wakeup_reader()
begin = {pid: wakeups(native, pid) for pid in group}
first = begin[args.pid]
if args.workday and first is None:
    parser.exit(1, "Workday measurement requires Darwin process counters.\n")
if first is not None:
    start_cpu, start_rss = first[3] / 1e9, first[4] / (1024 ** 2)
else:
    start_cpu, start_rss = sample(args.pid)
start = time.monotonic()
rss = [start_rss]
footprint = [first[5] / (1024 ** 2)] if first is not None else []
interval = 60 if args.workday else 1
for offset in range(0, args.seconds, interval):
    deadline = start + min(args.seconds, offset + interval)
    time.sleep(max(0, deadline - time.monotonic()))
    if first is None:
        end_cpu, memory = sample(args.pid)
    else:
        current = wakeups(native, args.pid)
        if current is None or current[0] != first[0]:
            parser.exit(1, "Process exited, changed or became unreadable; discard sample.\n")
        end_cpu, memory = current[3] / 1e9, current[4] / (1024 ** 2)
        footprint.append(current[5] / (1024 ** 2))
    rss.append(memory)
elapsed = time.monotonic() - start
end = {pid: wakeups(native, pid) for pid in group}
last = end[args.pid]
result = {"pid": args.pid, "seconds": round(elapsed, 2),
    "cpu_seconds": round(end_cpu - start_cpu, 3),
    "cpu_percent_one_core": round(100 * (end_cpu - start_cpu) / elapsed, 3),
    "rss_mib_min": round(min(rss), 2), "rss_mib_max": round(max(rss), 2),
    "rss_mib_first": round(rss[0], 2), "rss_mib_last": round(rss[-1], 2),
    "rss_samples": len(rss), "sample_interval_seconds": interval,
    "rss_mib_median": round(statistics.median(rss), 2)}
if first is not None and last is not None:
    if first[0] != last[0] or last[1] < first[1] or last[2] < first[2]:
        parser.exit(1, "PID changed during measurement; discard sample.\n")
    result.update(footprint_mib_first=round(footprint[0], 2),
                  footprint_mib_last=round(footprint[-1], 2),
                  footprint_mib_min=round(min(footprint), 2),
                  footprint_mib_max=round(max(footprint), 2),
                  footprint_mib_median=round(statistics.median(footprint), 2),
                  footprint_mib_change=round(footprint[-1] - footprint[0], 2))
    result.update(package_idle_wakeups_per_s=round((last[1] - first[1]) / elapsed, 3),
                  interrupt_wakeups_per_s=round((last[2] - first[2]) / elapsed, 3))
else:
    result["wakeups"] = "unavailable"
if len(group) > 1:
    total_ns = 0
    for pid in group:
        a, b = begin[pid], end[pid]
        if a is None or b is None or a[0] != b[0] or a[3] > b[3]:
            parser.exit(1, "Process set unavailable or changed; no cost-per-gesture result.\n")
        total_ns += b[3] - a[3]
    result.update(gestures=args.gestures, cpu_seconds_all_processes_per_gesture=total_ns / 1e9 / args.gestures)
print(json.dumps(result, indent=2))
